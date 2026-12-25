//! Single-channel images with a margin, so that windows can hang over the
//! border without a test per pixel.

use em_base::{par, Fx8, V3};

/// Widest reach of any filter window, patch included.
pub const MARGIN: usize = 16;

#[derive(Clone, Default)]
pub struct Plane {
    pub w: usize,
    pub h: usize,
    stride: usize,
    data: Vec<f32>,
}

impl Plane {
    pub fn new(w: usize, h: usize) -> Plane {
        // Rows end in spare room for one whole vector.
        let stride = w + 2 * MARGIN + 8;
        Plane { w, h, stride, data: vec![0.0; stride * (h + 2 * MARGIN)] }
    }

    /// Computed per pixel from its index; the margin repeats the border.
    pub fn from_fn(w: usize, h: usize, f: impl Fn(usize) -> f32 + Sync) -> Plane {
        let mut p = Plane::new(w, h);
        p.fill_rows(|y, row| row.iter_mut().enumerate().for_each(|(x, v)| *v = f(y * w + x)));
        p.pad();
        p
    }

    /// Compute every row in parallel; leaves the margin alone.
    pub fn fill_rows(&mut self, f: impl Fn(usize, &mut [f32]) + Sync) {
        let (w, stride) = (self.w, self.stride);
        let body = &mut self.data[MARGIN * stride..][..self.h * stride];
        par::chunks_mut(body, stride, |y, row| f(y, &mut row[MARGIN..MARGIN + w]));
    }

    /// Copy the border pixels outwards.
    pub fn pad(&mut self) {
        let (w, h, s) = (self.w, self.h, self.stride);
        for y in MARGIN..MARGIN + h {
            let row = &mut self.data[y * s..][..s];
            let (a, b) = (row[MARGIN], row[MARGIN + w - 1]);
            row[..MARGIN].fill(a);
            row[MARGIN + w..].fill(b);
        }
        for y in 0..MARGIN {
            self.data.copy_within(MARGIN * s..(MARGIN + 1) * s, y * s);
            self.data.copy_within((MARGIN + h - 1) * s..(MARGIN + h) * s, (MARGIN + h + y) * s);
        }
    }

    /// Set the whole margin to `v`.
    pub fn fence(&mut self, v: f32) {
        let (w, h, s) = (self.w, self.h, self.stride);
        self.data[..MARGIN * s].fill(v);
        self.data[(MARGIN + h) * s..].fill(v);
        for y in MARGIN..MARGIN + h {
            self.data[y * s..][..MARGIN].fill(v);
            self.data[y * s + MARGIN + w..(y + 1) * s].fill(v);
        }
    }

    /// Mean over the `2 r + 1` square around every pixel.
    pub fn blur(&self, r: isize) -> Plane {
        let mut out = Plane::new(self.w, self.h);
        let k = 1.0 / ((2 * r + 1) * (2 * r + 1)) as f32;
        out.fill_rows(|y, row| {
            for (v, o) in row.chunks_mut(8).enumerate() {
                let mut s = Fx8::zero();
                for dy in -r..=r {
                    for dx in -r..=r {
                        s += self.load(8 * v as isize + dx, y as isize + dy);
                    }
                }
                o.copy_from_slice(&(s * k).to_array()[..o.len()]);
            }
        });
        out.pad();
        out
    }

    #[inline(always)]
    pub fn at(&self, x: isize, y: isize) -> f32 {
        self.data[self.index(x, y)]
    }

    #[inline(always)]
    fn index(&self, x: isize, y: isize) -> usize {
        (y + MARGIN as isize) as usize * self.stride + (x + MARGIN as isize) as usize
    }

    /// Eight pixels from `(x, y)` rightwards; all may lie in the margin.
    #[inline(always)]
    pub fn load(&self, x: isize, y: isize) -> Fx8 {
        Fx8::load(&self.data[self.index(x, y)..][..8])
    }
}

/// The three channels of a colour computed per pixel.
pub fn colour(w: usize, h: usize, f: impl Fn(usize) -> V3 + Sync) -> Vec<Plane> {
    (0..3).map(|c| Plane::from_fn(w, h, |i| f(i)[c])).collect()
}

/// Pixel `i` of three channels.
pub fn pixel(c: &[Plane], i: usize) -> V3 {
    let (x, y) = ((i % c[0].w) as isize, (i / c[0].w) as isize);
    V3::new(c[0].at(x, y), c[1].at(x, y), c[2].at(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn margin_repeats_the_border() {
        let (w, h) = (13, 5);
        let p = Plane::from_fn(w, h, |i| i as f32);
        let m = MARGIN as isize;
        assert_eq!(p.at(-m, -m), 0.0);
        assert_eq!(p.at(w as isize + m - 1, 2), (2 * w + w - 1) as f32);
        assert_eq!(p.load(9, h as isize + m - 1).to_array()[3..], [(w * h - 1) as f32; 5]);
    }
}
