//! Renderer settings and output buffers.

use em_base::{Xf, V3};
use em_scene::Camera;

#[derive(Clone, Debug)]
pub struct Settings {
    pub w: usize,
    pub h: usize,
    /// Paths per pixel.
    pub spp: u32,
    /// Longest path, counted in surface interactions.
    pub bounces: u32,
    /// Changes every random decision; use the frame number for animation.
    pub seed: u32,
    /// Clamp on indirect sample luminance relative to the local exposure
    /// level; 0 disables. Trades a little energy for no fireflies.
    pub clamp: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { w: 960, h: 540, spp: 16, bounces: 12, seed: 0, clamp: 0.0 }
    }
}

/// Per-pixel results: noisy light, split so that each part can be filtered on
/// its own terms, and the features that guide the filter.
#[derive(Clone, Default)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// Light leaving the first rough surface by its diffuse body.
    pub diffuse: Vec<V3>,
    /// Everything else: highlights, reflections, refractions, emitters, sky.
    pub glossy: Vec<V3>,
    /// Variance of the pixel mean of each part's luminance.
    pub var_diffuse: Vec<f32>,
    pub var_glossy: Vec<f32>,
    /// Body albedo at the first rough surface; `diffuse / albedo` is smooth.
    pub albedo: Vec<V3>,
    /// World normal at the first rough surface.
    pub normal: Vec<V3>,
    /// World position of the first surface hit; far away for sky.
    pub pos: Vec<V3>,
    /// Distance along the ray to the first hit.
    pub depth: Vec<f32>,
    /// Index into `items` of the first hit, or `u32::MAX`.
    pub item: Vec<u32>,
    /// Identity and mid-shutter transform of every item, for reprojection.
    pub items: Vec<(u64, Xf)>,
    pub camera: Camera,
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Frame {
        let n = w * h;
        Frame {
            w,
            h,
            diffuse: vec![V3::ZERO; n],
            glossy: vec![V3::ZERO; n],
            var_diffuse: vec![0.0; n],
            var_glossy: vec![0.0; n],
            albedo: vec![V3::ZERO; n],
            normal: vec![V3::ZERO; n],
            pos: vec![V3::ZERO; n],
            depth: vec![0.0; n],
            item: vec![u32::MAX; n],
            items: vec![],
            camera: Camera::default(),
        }
    }

    /// Radiance as rendered, before any filtering.
    pub fn beauty(&self) -> Vec<V3> {
        self.diffuse.iter().zip(&self.glossy).map(|(&d, &g)| d + g).collect()
    }

    pub(crate) fn blit(&mut self, t: &Frame, x: usize, y: usize) {
        fn copy<T: Copy>(dst: &mut [T], src: &[T], dw: usize, sw: usize, x: usize, y: usize) {
            for (j, row) in src.chunks_exact(sw).enumerate() {
                dst[(y + j) * dw + x..][..sw].copy_from_slice(row);
            }
        }
        let (dw, sw) = (self.w, t.w);
        copy(&mut self.diffuse, &t.diffuse, dw, sw, x, y);
        copy(&mut self.glossy, &t.glossy, dw, sw, x, y);
        copy(&mut self.var_diffuse, &t.var_diffuse, dw, sw, x, y);
        copy(&mut self.var_glossy, &t.var_glossy, dw, sw, x, y);
        copy(&mut self.albedo, &t.albedo, dw, sw, x, y);
        copy(&mut self.normal, &t.normal, dw, sw, x, y);
        copy(&mut self.pos, &t.pos, dw, sw, x, y);
        copy(&mut self.depth, &t.depth, dw, sw, x, y);
        copy(&mut self.item, &t.item, dw, sw, x, y);
    }
}
