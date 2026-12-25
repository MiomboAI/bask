//! Renderer settings and output buffers.

use em_base::{Xf, V3};
use em_scene::Camera;

#[derive(Clone, Debug)]
pub struct Settings {
    pub w: usize,
    pub h: usize,
    /// Paths per pixel on average; noisy places get more of them.
    pub spp: u32,
    /// Longest path, counted in surface interactions.
    pub bounces: u32,
    /// Changes every random decision; use the frame number for animation.
    pub seed: u32,
    /// Leave out shortcuts that only vanish with many samples per pixel, for
    /// references averaged from many renders.
    pub exact: bool,
    /// Density of the light followed through glass and off mirrors relative
    /// to what the picture resolves; 0 leaves caustics to chance.
    pub caustics: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { w: 960, h: 540, spp: 16, bounces: 12, seed: 0, exact: false, caustics: 1.0 }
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

/// Light of one kind. Pixels differ in their number of samples, which shows
/// in the variance.
#[derive(Clone, Default)]
pub struct Light {
    /// The mean radiance, estimated twice from separate halves of the samples.
    pub half: [Vec<V3>; 2],
    /// What the brightest sample contributed to each half, to find outliers.
    pub peak: [Vec<V3>; 2],
    /// Variance of the mean of both halves, per channel.
    pub var: Vec<V3>,
}

impl Light {
    fn new(n: usize) -> Light {
        let v = || vec![V3::ZERO; n];
        Light { half: [v(), v()], peak: [v(), v()], var: v() }
    }
    pub fn mean(&self, i: usize) -> V3 {
        (self.half[0][i] + self.half[1][i]) * 0.5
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
}

impl Guides {
    fn new(n: usize) -> Guides {
        let v = || vec![V3::ZERO; n];
        let f = || vec![0.0; n];
        Guides { body: v(), gloss: v(), normal: v(), depth: f(), var: [f(), f(), f(), f()] }
    }
}

/// One rendered picture before filtering.
#[derive(Clone, Default)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// Samples in each half of a pixel.
    pub count: [Vec<u32>; 2],
    /// Indexed by `Part`.
    pub light: [Light; PARTS],
    pub guides: Guides,
    /// First surface hit: index into `items` and position in the item's own
    /// space. For the sky `u32::MAX` and a far point in the world.
    pub item: Vec<u32>,
    pub pos: Vec<V3>,
    /// Identity and mid-shutter transform of every item, for motion.
    pub items: Vec<(u64, Xf)>,
    pub camera: Camera,
    /// Blur discs of lamps, drawn free of noise: to be added as they are to
    /// the filtered light.
    pub lamps: Vec<V3>,
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Frame {
        let n = w * h;
        Frame {
            w,
            h,
            count: [vec![0; n], vec![0; n]],
            light: std::array::from_fn(|_| Light::new(n)),
            guides: Guides::new(n),
            item: vec![u32::MAX; n],
            pos: vec![V3::ZERO; n],
            items: vec![],
            camera: Camera::default(),
            lamps: vec![V3::ZERO; n],
        }
    }

    /// Radiance of a pixel as rendered, before any filtering.
    pub fn radiance(&self, i: usize) -> V3 {
        self.light.iter().fold(self.lamps[i], |s, l| s + l.mean(i))
    }

    pub fn beauty(&self) -> Vec<V3> {
        (0..self.w * self.h).map(|i| self.radiance(i)).collect()
    }

    /// World position at mid-shutter of what a pixel shows first.
    pub fn place(&self, i: usize) -> V3 {
        self.items.get(self.item[i] as usize).map_or(self.pos[i], |(_, xf)| xf.point(self.pos[i]))
    }

    /// Paste a tile with its corner at `(x, y)`.
    pub(crate) fn blit(&mut self, t: &Frame, x: usize, y: usize) {
        fn copy<T: Copy>(dst: &mut [T], src: &[T], dw: usize, sw: usize, at: usize) {
            for (j, row) in src.chunks_exact(sw).enumerate() {
                dst[j * dw + at..][..sw].copy_from_slice(row);
            }
        }
        let (dw, sw, at) = (self.w, t.w, y * self.w + x);
        for (d, s) in self.count.iter_mut().zip(&t.count) {
            copy(d, s, dw, sw, at);
        }
        for (d, s) in self.light.iter_mut().zip(&t.light) {
            for k in 0..2 {
                copy(&mut d.half[k], &s.half[k], dw, sw, at);
                copy(&mut d.peak[k], &s.peak[k], dw, sw, at);
            }
            copy(&mut d.var, &s.var, dw, sw, at);
        }
        let (d, s) = (&mut self.guides, &t.guides);
        copy(&mut d.body, &s.body, dw, sw, at);
        copy(&mut d.gloss, &s.gloss, dw, sw, at);
        copy(&mut d.normal, &s.normal, dw, sw, at);
        copy(&mut d.depth, &s.depth, dw, sw, at);
        for (d, s) in d.var.iter_mut().zip(&s.var) {
            copy(d, s, dw, sw, at);
        }
        copy(&mut self.item, &t.item, dw, sw, at);
        copy(&mut self.pos, &t.pos, dw, sw, at);
    }
}
