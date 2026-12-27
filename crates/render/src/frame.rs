//! Renderer settings and output buffers.

use crate::rush::Cut;
use em_base::hash::combine;
use em_base::{par, Xf, V3};
use em_scene::Camera;
use std::array::from_fn;

#[derive(Clone, Debug)]
pub struct Settings {
    pub w: usize,
    pub h: usize,
    /// Paths per square on average; noisy places get more of them. Every pixel
    /// is looked at, so that what is there is seen in full.
    pub spp: u32,
    /// Pixels along a side of such a square, 1 or 2.
    pub side: usize,
    /// Longest path, counted in surface interactions.
    pub bounces: u32,
    /// Changes every random decision; use the frame number for animation.
    pub seed: u32,
    /// Leave out shortcuts that only vanish with many samples per pixel, for
    /// references averaged from many renders.
    pub exact: bool,
    /// Density of the light followed through glass and off mirrors relative
    /// to what the picture resolves; 0 leaves caustics to chance, and lamps
    /// seen by way of such things too.
    pub caustics: f32,
    /// Leave out the sun itself where the lens looks into it: for a picture
    /// of the surroundings, beside which it goes on shining.
    pub sun_aside: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { w: 960, h: 540, spp: 16, side: 1, bounces: 12, seed: 0, exact: false, caustics: 1.0, sun_aside: false }
    }
}

impl Settings {
    /// The same with so many paths per pixel on average, as `can_have` has it.
    /// Less than one is shared by a square of four.
    pub fn with_paths(self, per_pixel: f32) -> Settings {
        let (each, side) = if per_pixel < 1.0 { (4.0 * per_pixel, 2) } else { (per_pixel, 1) };
        Settings { spp: each.round().max(1.0) as u32, side, ..self }
    }

    /// Can a picture have so many paths per pixel? Whole ones, or quarters of
    /// one.
    pub fn can_have(per_pixel: f32) -> bool {
        let each = if per_pixel < 1.0 { 4.0 * per_pixel } else { per_pixel };
        each >= 1.0 && each.fract() == 0.0
    }

    /// How many of the first `n` paths of a square go through its pixel at
    /// `x`, `y`. They take turns, from corner to corner across the middle, and
    /// every frame begins with another corner.
    pub(crate) fn share(&self, n: u32, x: usize, y: usize) -> u32 {
        if self.side == 1 {
            return n;
        }
        let frame = combine((x / 2) as u32, (y / 2) as u32).wrapping_add(self.seed) as usize % 4;
        let turn = [0, 2, 3, 1][(y % 2 * 2 + x % 2) ^ [0, 1, 3, 2][frame]];
        (n + 3 - turn) / 4
    }

    /// How many paths the whole picture gets.
    pub fn paths(&self) -> usize {
        self.squares().len() * self.spp as usize
    }

    /// The squares whose pixels share their paths.
    pub fn squares(&self) -> Squares {
        Squares::new(self.w, self.h, self.side)
    }
}

/// A picture cut into squares of pixels.
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct Squares {
    /// How many there are across and down.
    pub w: usize,
    pub h: usize,
    /// Pixels along the side of one: 1 or 2, as `Settings::share` knows no
    /// others.
    pub side: usize,
    /// Pixels across the picture and down.
    pub size: [usize; 2],
}

impl Squares {
    pub fn new(w: usize, h: usize, side: usize) -> Squares {
        assert!(side == 1 || side == 2, "squares of {side} pixels");
        Squares { w: w.div_ceil(side), h: h.div_ceil(side), side, size: [w, h] }
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.w * self.h
    }

    /// The one that a pixel lies in.
    #[inline(always)]
    pub fn of(&self, pixel: usize) -> usize {
        let [w, _] = self.size;
        pixel / w / self.side * self.w + pixel % w / self.side
    }

    /// The pixels of one.
    pub fn pixels(&self, square: usize) -> impl Iterator<Item = usize> + Clone + use<> {
        let (side, [w, h]) = (self.side, self.size);
        let near = move |k: usize, n: usize| k * side..((k + 1) * side).min(n);
        let (across, down) = (near(square % self.w, w), near(square / self.w, h));
        down.flat_map(move |y| across.clone().map(move |x| y * w + x))
    }
}

/// The kinds of light a picture is made of. They are kept apart because each
/// is smooth in a different way. A path starts in `Air` and changes over when
/// it leaves the first rough surface it meets.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Part {
    /// Seen without a rough surface in between, also through glass and in
    /// mirrors: lamps, sky, haze, steam.
    Air,
    /// Out of the diffuse body of the first rough surface.
    Body,
    /// Off the interface of the first rough surface: highlights, reflections.
    Gloss,
    /// The sun in smooth surfaces, the first rough one included: every sample
    /// can tell how much there is of it.
    Shine,
}
pub const PARTS: usize = 4;

impl Part {
    pub const ALL: [Part; PARTS] = [Part::Air, Part::Body, Part::Gloss, Part::Shine];
    /// Those that come from a rough surface: they are as patterned as its body
    /// and its gloss are.
    pub const LIT: [Part; 2] = [Part::Body, Part::Gloss];
}

/// Light of one kind.
#[derive(Clone, Default)]
pub struct Light {
    /// Samples of a pixel, and their mean radiance: nothing where there are
    /// none.
    pub count: Vec<u32>,
    pub mean: Vec<V3>,
    /// What the two brightest samples contributed to it, to find outliers.
    pub peak: [Vec<V3>; 2],
}

impl Light {
    pub(crate) fn new(n: usize) -> Light {
        let v = || vec![V3::ZERO; n];
        Light { count: vec![0; n], mean: v(), peak: [v(), v()] }
    }

    /// Let `peak` hold the two brightest samples of a pixel, this one too.
    pub(crate) fn keep_brightest(&mut self, px: usize, mut c: V3) {
        for p in &mut self.peak {
            if c.strength() > p[px].strength() {
                std::mem::swap(&mut c, &mut p[px]);
            }
        }
    }

    /// Mean radiance of all samples of some pixels.
    fn of(&self, pixels: impl Iterator<Item = usize>) -> V3 {
        let add = |(s, n): (V3, u32), i: usize| (s + self.mean[i] * self.count[i] as f32, n + self.count[i]);
        let (sum, n) = pixels.fold((V3::ZERO, 0), add);
        sum * (1.0 / n.max(1) as f32)
    }
}

/// Light of a kind that all samples of a pixel find, those that merely have a
/// look too. So there are enough of them to know how far they go apart.
#[derive(Clone, Default)]
pub struct Seen {
    pub light: Light,
    /// Variance of the mean, summed over channels.
    pub var: Vec<f32>,
}

impl Seen {
    pub(crate) fn new(n: usize) -> Seen {
        Seen { light: Light::new(n), var: vec![0.0; n] }
    }

    /// One of the samples of a pixel turns out to have brought this much more to
    /// its mean.
    pub(crate) fn add(&mut self, px: usize, light: V3) {
        self.light.mean[px] += light;
        self.light.keep_brightest(px, light);
        self.var[px] += light.len2();
    }

    /// The same for a share of what some samples have found around it; `squares`
    /// adds up theirs.
    pub(crate) fn add_spread(&mut self, px: usize, light: V3, squares: f32) {
        self.light.mean[px] += light;
        self.var[px] += squares;
    }

    /// The same for all that have been added to the pixel `k` of `more`.
    pub(crate) fn add_all(&mut self, px: usize, more: &Seen, k: usize) {
        self.light.mean[px] += more.light.mean[k];
        more.light.peak.iter().for_each(|p| self.light.keep_brightest(px, p[k]));
        self.var[px] += more.var[k];
    }
}

/// Light of one kind from the first rough surfaces, and what it has met there.
/// Only paths bring such light, and there may be none in a pixel. All other
/// samples merely have a look.
#[derive(Clone, Default)]
pub struct Lit {
    pub light: Light,
    /// Mean reflectance that these samples have met.
    pub met: Vec<V3>,
}

impl Lit {
    pub(crate) fn new(n: usize) -> Lit {
        Lit { light: Light::new(n), met: vec![V3::ZERO; n] }
    }
}

/// What the light left at the first rough surface, seen through glass and
/// mirrors. Averaged over the samples of a pixel, so edges that are out of
/// focus or moving come out as soft as they are in the picture.
#[derive(Clone, Default)]
pub struct Guides {
    /// Albedo of the diffuse body: `Body` light divided by it is smooth.
    pub body: Vec<V3>,
    /// Reflectance of the interface, for `Gloss` light.
    pub gloss: Vec<V3>,
    /// World normal.
    pub normal: Vec<V3>,
    /// Log2 of the distance travelled, in cm.
    pub depth: Vec<f32>,
    /// Variance of the four means above, summed over channels.
    pub var: [Vec<f32>; 4],
    /// Radius of the smallest blur disc of all that is seen, in pixels; none
    /// where that is not known.
    pub blur: Vec<f32>,
}

impl Guides {
    pub(crate) fn new(n: usize) -> Guides {
        let v = || vec![V3::ZERO; n];
        let f = || vec![0.0; n];
        Guides { body: v(), gloss: v(), normal: v(), depth: f(), var: [f(), f(), f(), f()], blur: f() }
    }
}

/// One rendered picture before filtering.
#[derive(Clone, Default)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// Those whose pixels have shared their paths.
    pub squares: Squares,
    /// `Air` light, and `Shine`.
    pub air: Seen,
    pub shine: Seen,
    /// The other kinds, in the order of `Part::LIT`.
    pub lit: [Lit; Part::LIT.len()],
    pub guides: Guides,
    /// First surface hit: index into `items` and position in the item's own
    /// space. For the sky `u32::MAX` and a far point in the world.
    pub item: Vec<u32>,
    pub pos: Vec<V3>,
    /// Identity and mid-shutter transform of every item, for motion.
    pub items: Vec<(u64, Xf)>,
    pub camera: Camera,
    /// Things that rush by. They are not in the picture itself, and lie over
    /// it.
    pub rush: Vec<Cut>,
    /// To be laid over the light once it is filtered.
    pub overlay: Vec<Overlay>,
}

/// What lies over a pixel: blur discs of lamps and of other small things
/// (`Bokeh`), and what rushes by (`Rush`).
#[derive(Copy, Clone, PartialEq, Debug)]
pub struct Overlay {
    pub light: V3,
    /// Share of what lies behind that is still to be seen.
    pub left: f32,
}

impl Overlay {
    pub const NOTHING: Overlay = Overlay { light: V3::ZERO, left: 1.0 };

    /// The pixel, if paths have found `below` there.
    #[inline(always)]
    pub fn over(&self, below: V3) -> V3 {
        below * self.left + self.light
    }

    /// Both, one on top of the `other`.
    #[inline(always)]
    pub fn on(&self, other: &Overlay) -> Overlay {
        Overlay { light: self.over(other.light), left: self.left * other.left }
    }
}

impl Frame {
    /// An empty one, every pixel of which will have paths of its own.
    pub fn new(w: usize, h: usize) -> Frame {
        let n = w * h;
        Frame {
            w,
            h,
            squares: Squares::new(w, h, 1),
            air: Seen::new(n),
            shine: Seen::new(n),
            lit: from_fn(|_| Lit::new(n)),
            guides: Guides::new(n),
            item: vec![u32::MAX; n],
            pos: vec![V3::ZERO; n],
            items: vec![],
            camera: Camera::default(),
            rush: vec![],
            overlay: vec![Overlay::NOTHING; n],
        }
    }

    /// Light of one kind as rendered. Pixels that share their paths share what
    /// these have brought.
    pub fn light(&self, part: Part, i: usize) -> V3 {
        let near = |l: &Light| if self.squares.side == 1 { l.mean[i] } else { l.of(self.squares.pixels(self.squares.of(i))) };
        match part {
            Part::Air => self.air.light.mean[i],
            Part::Shine => self.shine.light.mean[i],
            Part::Body => near(&self.lit[0].light),
            Part::Gloss => near(&self.lit[1].light),
        }
    }

    /// Radiance of a pixel as rendered, before any filtering.
    pub fn radiance(&self, i: usize) -> V3 {
        let over = self.rush.iter().fold(self.overlay[i], |o, c| o.on(&c.raw(i % self.w, i / self.w)));
        over.over(Part::ALL.into_iter().fold(V3::ZERO, |s, part| s + self.light(part, i)))
    }

    /// Luminance of a pixel as most are, be there a lamp in the picture or not:
    /// the geometric mean, in which black counts as almost black.
    pub fn usual(&self) -> f32 {
        let all: Vec<f32> = self.beauty().iter().map(|c| c.luma()).collect();
        let n = all.len() as f32;
        let least = 1e-4 * all.iter().sum::<f32>() / n;
        if least > 0.0 { (all.iter().map(|l| l.max(least).ln()).sum::<f32>() / n).exp() } else { 0.0 }
    }

    pub fn beauty(&self) -> Vec<V3> {
        (0..self.w * self.h).map(|i| self.radiance(i)).collect()
    }

    /// World position at mid-shutter of what a pixel shows first.
    pub fn place(&self, i: usize) -> V3 {
        self.items.get(self.item[i] as usize).map_or(self.pos[i], |(_, xf)| xf.point(self.pos[i]))
    }

    /// A picture put together from the tiles that fill `rects`, still without
    /// its items and camera.
    pub(crate) fn of_tiles(squares: Squares, rects: &[[usize; 4]], tiles: &[Frame]) -> Frame {
        let size @ [w, h] = squares.size;
        let light = |of: &(dyn Fn(&Frame) -> &Light + Sync)| {
            let [mean, a, b] = joined(size, rects, tiles, |t| [&of(t).mean, &of(t).peak[0], &of(t).peak[1]]);
            let [count] = joined(size, rects, tiles, |t| [&of(t).count]);
            Light { count, mean, peak: [a, b] }
        };
        let [body, gloss, normal, pos] = joined(size, rects, tiles, |t| [&t.guides.body, &t.guides.gloss, &t.guides.normal, &t.pos]);
        let [depth, blur, a, b, c, d] = joined(size, rects, tiles, |t| {
            let g = &t.guides;
            [&g.depth, &g.blur, &g.var[0], &g.var[1], &g.var[2], &g.var[3]]
        });
        let [air_var, shine_var] = joined(size, rects, tiles, |t| [&t.air.var, &t.shine.var]);
        let air = Seen { light: light(&|t| &t.air.light), var: air_var };
        let shine = Seen { light: light(&|t| &t.shine.light), var: shine_var };
        let [item] = joined(size, rects, tiles, |t| [&t.item]);
        let met = joined(size, rects, tiles, |t| t.lit.each_ref().map(|l| &l.met));
        let mut lit = met.map(|met| Lit { light: Light::default(), met });
        lit.iter_mut().enumerate().for_each(|(k, l)| l.light = light(&|t| &t.lit[k].light));
        let guides = Guides { body, gloss, normal, depth, var: [a, b, c, d], blur };
        let overlay = vec![Overlay::NOTHING; w * h];
        Frame { w, h, squares, air, shine, lit, guides, item, pos, overlay, ..Frame::default() }
    }
}

/// Some buffers of a picture, each put together on a thread of its own.
fn joined<T, const N: usize>([w, h]: [usize; 2], rects: &[[usize; 4]], tiles: &[Frame], of: impl Fn(&Frame) -> [&Vec<T>; N] + Sync) -> [Vec<T>; N]
where
    T: Copy + Default + Send + Sync,
{
    let all = par::map(N, |k| paste(w, h, rects, |i| of(&tiles[i])[k]));
    all.try_into().unwrap_or_else(|_| unreachable!("N were made"))
}

/// Values of a whole picture, `w` by `h`, from those of the tiles in `rects`.
pub(crate) fn paste<'t, T: Copy + Default + 't>(w: usize, h: usize, rects: &[[usize; 4]], tile: impl Fn(usize) -> &'t [T]) -> Vec<T> {
    let mut all = vec![T::default(); w * h];
    for (i, [x, y, tw, _]) in rects.iter().enumerate() {
        for (j, row) in tile(i).chunks_exact(*tw).enumerate() {
            all[(y + j) * w + x..][..*tw].copy_from_slice(row);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_of_a_square_take_turns() {
        for (per_pixel, n) in [(0.25, 1), (0.5, 2), (0.75, 3)] {
            let set = Settings { w: 8, h: 6, ..Settings::default() }.with_paths(per_pixel);
            assert_eq!((set.spp, set.side, set.paths()), (n, 2, 12 * n as usize));
            let mut met = [0; 48];
            for seed in 0..4 {
                let set = Settings { seed, ..set.clone() };
                for i in 0..12 {
                    let corner = [i % 4 * 2, i / 4 * 2];
                    let all: Vec<u32> = (0..4).map(|k| set.share(n, corner[0] + k % 2, corner[1] + k / 2)).collect();
                    assert_eq!(all.iter().sum::<u32>(), n, "{all:?}");
                    // Two paths go through corners that face each other.
                    assert!(n != 2 || all[0] == all[3], "{all:?}");
                    (0..4).for_each(|k| met[(corner[1] + k / 2) * 8 + corner[0] + k % 2] += all[k]);
                }
            }
            // After four frames every pixel has had as many as any other.
            assert!(met.iter().all(|m| *m == n), "{met:?}");
        }
        let whole = Settings::default().with_paths(3.0);
        assert_eq!((whole.spp, whole.side, whole.share(5, 7, 9)), (3, 1, 5));
    }

    /// Every pixel is one of those of its square, also where the picture ends
    /// in the middle of one.
    #[test]
    fn squares_know_their_pixels() {
        for (squares, len) in [(Squares::new(6, 4, 2), 6), (Squares::new(7, 5, 2), 12), (Squares::new(7, 5, 1), 35)] {
            assert_eq!(squares.len(), len);
            let [w, h] = squares.size;
            let mut met = vec![0; w * h];
            for s in 0..len {
                for i in squares.pixels(s) {
                    assert_eq!(squares.of(i), s, "{i}");
                    met[i] += 1;
                }
            }
            assert!(met.iter().all(|n| *n == 1), "{met:?}");
        }
    }
}
