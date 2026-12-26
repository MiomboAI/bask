//! Renderer settings and output buffers.

use em_base::hash::combine;
use em_base::{par, Xf, V3};
use em_scene::Camera;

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
    /// The same with so many paths per pixel on average. Less than one is
    /// shared by a square of four.
    pub fn with_paths(self, per_pixel: f32) -> Settings {
        let (each, side) = if per_pixel < 1.0 { (4.0 * per_pixel, 2) } else { (per_pixel, 1) };
        Settings { spp: each.round().max(1.0) as u32, side, ..self }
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
        self.squares() * self.spp as usize
    }

    /// How many squares it has. Light is no finer than these.
    pub(crate) fn squares(&self) -> usize {
        self.w * self.h / (self.side * self.side)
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
}
pub const PARTS: usize = 3;

impl Part {
    pub const ALL: [Part; PARTS] = [Part::Air, Part::Body, Part::Gloss];
}

/// Light of one kind.
#[derive(Clone, Default)]
pub struct Light {
    /// Samples by pixel, and their mean radiance. Paths that are shared by a
    /// square of pixels go through single ones, and the others have none.
    pub count: Vec<u32>,
    pub mean: Vec<V3>,
    /// What the two brightest samples contributed to it, to find outliers.
    pub peak: [Vec<V3>; 2],
}

impl Light {
    fn new(n: usize) -> Light {
        let v = || vec![V3::ZERO; n];
        Light { count: vec![0; n], mean: v(), peak: [v(), v()] }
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
    /// `body` and `gloss` as only those samples have met them that brought
    /// light from there. The others merely had a look.
    pub met: [Vec<V3>; 2],
}

impl Guides {
    fn new(n: usize) -> Guides {
        let v = || vec![V3::ZERO; n];
        let f = || vec![0.0; n];
        Guides { body: v(), gloss: v(), normal: v(), depth: f(), var: [f(), f(), f(), f()], met: [v(), v()] }
    }
}

/// One rendered picture before filtering.
#[derive(Clone, Default)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// Side of the squares of pixels that share the light from surfaces.
    pub side: usize,
    /// Indexed by `Part`.
    pub light: [Light; PARTS],
    /// Variance of the mean of `Air` light, summed over channels. For light
    /// from surfaces a pixel has too few samples to know it.
    pub var: Vec<f32>,
    pub guides: Guides,
    /// First surface hit: index into `items` and position in the item's own
    /// space. For the sky `u32::MAX` and a far point in the world.
    pub item: Vec<u32>,
    pub pos: Vec<V3>,
    /// Identity and mid-shutter transform of every item, for motion.
    pub items: Vec<(u64, Xf)>,
    pub camera: Camera,
    /// To be laid over the light once it is filtered.
    pub overlay: Vec<Overlay>,
}

/// What is drawn on top of a pixel, free of noise: blur discs of lamps and of
/// other small things (`Bokeh`).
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
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Frame {
        let n = w * h;
        Frame {
            w,
            h,
            side: 1,
            light: std::array::from_fn(|_| Light::new(n)),
            var: vec![0.0; n],
            guides: Guides::new(n),
            item: vec![u32::MAX; n],
            pos: vec![V3::ZERO; n],
            items: vec![],
            camera: Camera::default(),
            overlay: vec![Overlay::NOTHING; n],
        }
    }

    /// Radiance of a pixel as rendered, before any filtering.
    pub fn radiance(&self, i: usize) -> V3 {
        self.overlay[i].over(self.light.iter().fold(V3::ZERO, |s, l| s + self.shared(l, i)))
    }

    /// Light of a pixel, or that of its square if it has none of its own.
    fn shared(&self, l: &Light, i: usize) -> V3 {
        if self.side == 1 || l.count[i] > 0 {
            return l.mean[i];
        }
        let near = |i: usize, n: usize| i / self.side * self.side..((i / self.side + 1) * self.side).min(n);
        let square = near(i / self.w, self.h).flat_map(|y| near(i % self.w, self.w).map(move |x| y * self.w + x));
        let (sum, n) = square.fold((V3::ZERO, 0), |(s, n), k| (s + l.mean[k] * l.count[k] as f32, n + l.count[k]));
        sum * (1.0 / n.max(1) as f32)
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
    pub(crate) fn of_tiles(w: usize, h: usize, rects: &[[usize; 4]], tiles: &[Frame]) -> Frame {
        let light = std::array::from_fn(|k| {
            let [mean, a, b] = joined([w, h], rects, tiles, |t| {
                let l = &t.light[k];
                [&l.mean, &l.peak[0], &l.peak[1]]
            });
            let [count] = joined([w, h], rects, tiles, |t| [&t.light[k].count]);
            Light { count, mean, peak: [a, b] }
        });
        let [var] = joined([w, h], rects, tiles, |t| [&t.var]);
        let [body, gloss, normal, pos] = joined([w, h], rects, tiles, |t| [&t.guides.body, &t.guides.gloss, &t.guides.normal, &t.pos]);
        let met = joined([w, h], rects, tiles, |t| [&t.guides.met[0], &t.guides.met[1]]);
        let [depth, a, b, c, d] = joined([w, h], rects, tiles, |t| {
            let g = &t.guides;
            [&g.depth, &g.var[0], &g.var[1], &g.var[2], &g.var[3]]
        });
        let [item] = joined([w, h], rects, tiles, |t| [&t.item]);
        let guides = Guides { body, gloss, normal, depth, var: [a, b, c, d], met };
        let overlay = vec![Overlay::NOTHING; w * h];
        Frame { w, h, side: 1, light, var, guides, item, pos, overlay, ..Frame::default() }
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
}
