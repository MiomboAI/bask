//! Float images.

pub use crate::png::write_png;
use crate::vec::V3;

/// Row-major image, top row first.
#[derive(Clone, Debug, Default)]
pub struct Image<T = V3> {
    pub w: usize,
    pub h: usize,
    pub px: Vec<T>,
}

impl<T: Copy + Default> Image<T> {
    pub fn new(w: usize, h: usize) -> Self {
        Image { w, h, px: vec![T::default(); w * h] }
    }
    #[inline(always)]
    pub fn at(&self, x: usize, y: usize) -> T {
        self.px[y * self.w + x]
    }
    /// Read with coordinates clamped to the border.
    #[inline(always)]
    pub fn at_clamped(&self, x: i32, y: i32) -> T {
        self.at(x.clamp(0, self.w as i32 - 1) as usize, y.clamp(0, self.h as i32 - 1) as usize)
    }
}

impl Image<V3> {
    /// Bilinear lookup at pixel coordinates (pixel centres at +0.5).
    pub fn bilinear(&self, x: f32, y: f32) -> V3 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (i, j) = (x0 as i32, y0 as i32);
        let a = self.at_clamped(i, j).mix(self.at_clamped(i + 1, j), fx);
        let b = self.at_clamped(i, j + 1).mix(self.at_clamped(i + 1, j + 1), fx);
        a.mix(b, fy)
    }
}
