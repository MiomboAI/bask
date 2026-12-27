//! Single-channel images with a margin, so that windows can hang over the
//! border without a test per pixel.

use em_base::{par, Fx8, V3};
use std::array::from_fn;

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

    /// The same, where no pixel lies outside of what `seen` holds in the
    /// `2 r + 1` square around it.
    pub fn within(&self, seen: &Plane, r: isize) -> Plane {
        let mut out = Plane::new(self.w, self.h);
        out.fill_rows(|y, row| {
            for (v, o) in row.chunks_mut(8).enumerate() {
                let (x, y) = (8 * v as isize, y as isize);
                let (mut lo, mut hi) = (seen.load(x, y), seen.load(x, y));
                for dy in -r..=r {
                    for dx in -r..=r {
                        let v = seen.load(x + dx, y + dy);
                        (lo, hi) = (lo.min(v), hi.max(v));
                    }
                }
                o.copy_from_slice(&self.load(x, y).max(lo).min(hi).to_array()[..o.len()]);
            }
        });
        out.pad();
        out
    }

    /// Values made from those of two pictures, the margin's too.
    pub fn with(&self, other: &Plane, f: impl Fn(f32, f32) -> f32) -> Plane {
        Plane { data: self.data.iter().zip(&other.data).map(|(a, b)| f(*a, *b)).collect(), ..*self }
    }

    /// Every value changed by itself, the margin's too.
    pub fn map(&self, f: impl Fn(f32) -> f32) -> Plane {
        Plane { data: self.data.iter().map(|v| f(*v)).collect(), ..*self }
    }

    /// The picture at half the size: means over squares of four pixels.
    pub fn half(&self) -> Plane {
        let mut out = Plane::new(self.w.div_ceil(2), self.h.div_ceil(2));
        out.fill_rows(|y, row| {
            let y = 2 * y as isize;
            for (x, o) in row.iter_mut().enumerate() {
                let x = 2 * x as isize;
                *o = 0.25 * (self.at(x, y) + self.at(x + 1, y) + self.at(x, y + 1) + self.at(x + 1, y + 1));
            }
        });
        out.pad();
        out
    }

    /// Give this picture the coarse part of `other`, which is half its size,
    /// as far as they differ by no more than `most`.
    pub fn settle(&mut self, other: &Plane, most: &Plane) {
        let mut off = self.half();
        for ((o, c), m) in off.data.iter_mut().zip(&other.data).zip(&most.data) {
            *o = (c - *o).clamp(-m, *m);
        }
        let (w, stride) = (self.w, self.stride);
        let body = &mut self.data[MARGIN * stride..][..self.h * stride];
        par::chunks_mut(body, stride, |y, row| {
            // Between the centres of the four nearest squares.
            let near = |i: usize| (i as isize / 2, i as isize / 2 + if i % 2 == 0 { -1 } else { 1 });
            let (y0, y1) = near(y);
            for (x, v) in row[MARGIN..MARGIN + w].iter_mut().enumerate() {
                let (x0, x1) = near(x);
                *v += 0.1875 * (off.at(x1, y0) + off.at(x0, y1)) + 0.5625 * off.at(x0, y0) + 0.0625 * off.at(x1, y1);
            }
        });
        self.pad();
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

    /// Where pixel `i`, counted without the margin, is stored.
    #[inline(always)]
    pub fn place(&self, i: u32) -> u32 {
        let (w, s, m) = (self.w as u32, self.stride as u32, MARGIN as u32);
        (i / w + m) * s + i % w + m
    }

    /// Pixel `i`, counted without the margin.
    #[inline(always)]
    pub fn pixel(&self, i: usize) -> f32 {
        self.data[self.place(i as u32) as usize]
    }

    /// Eight pixels by their places.
    #[inline(always)]
    pub fn fetch(&self, places: &[u32; 8]) -> Fx8 {
        Fx8::load_at(&self.data, places)
    }
}

/// A value for every pixel of a picture.
pub fn all<T: Send>(w: usize, h: usize, of: impl Fn(usize) -> T + Sync) -> Vec<T> {
    par::map(h, |y| (y * w..(y + 1) * w).map(&of).collect::<Vec<_>>()).into_iter().flatten().collect()
}

/// The channels of a colour for every pixel.
pub fn colour(w: usize, h: usize, of: impl Fn(usize) -> V3 + Sync) -> [Plane; 3] {
    from_fn(|c| Plane::from_fn(w, h, |i| of(i)[c]))
}

/// Pixel `i` of three channels.
pub fn pixel(c: &[Plane], i: usize) -> V3 {
    V3::new(c[0].pixel(i), c[1].pixel(i), c[2].pixel(i))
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
