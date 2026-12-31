//! Single-channel images with a margin, so that windows can hang over the
//! border without a test per pixel.

use em_base::spare::Spare;
use em_base::{par, Fx8, V3};
use std::array::from_fn;
use std::ops::Deref;
use std::sync::Mutex;

/// How a picture goes on beyond its edge is told by a line through so many pixels next to it.
/// Through two of them the margin would be made of the noise that they have.
const TREND: usize = 12;

/// Widest reach of any filter window, patch included.
pub const MARGIN: usize = 16;

/// How the pixels of a picture lie in memory, whatever is stored for them.
#[derive(Copy, Clone, Default, PartialEq)]
pub struct Shape {
    pub w: usize,
    pub h: usize,
    pub stride: usize,
}

#[derive(Default)]
pub struct Plane {
    shape: Shape,
    data: Vec<f32>,
}

/// Those of planes that are gone, for the next ones.
static SPARE: Spare<f32> = Spare::new();

impl Drop for Plane {
    fn drop(&mut self) {
        SPARE.give(std::mem::take(&mut self.data));
    }
}

impl Clone for Plane {
    fn clone(&self) -> Plane {
        let mut data = SPARE.take(self.data.len(), 0.0);
        data.copy_from_slice(&self.data);
        Plane { shape: self.shape, data }
    }
}

impl Deref for Plane {
    type Target = Shape;
    fn deref(&self) -> &Shape {
        &self.shape
    }
}

impl Shape {
    fn new(w: usize, h: usize) -> Shape {
        // Rows end in spare room for one whole vector.
        Shape { w, h, stride: w + 2 * MARGIN + 8 }
    }

    /// Room for the pixels, the margin and what is spare.
    fn all(&self) -> usize {
        self.stride * (self.h + 2 * MARGIN)
    }

    #[inline(always)]
    pub fn index(&self, x: isize, y: isize) -> usize {
        (y + MARGIN as isize) as usize * self.stride + (x + MARGIN as isize) as usize
    }

    /// Where pixel `i`, counted without the margin, is stored.
    #[inline(always)]
    pub fn place(&self, i: u32) -> u32 {
        let (w, s, m) = (self.w as u32, self.stride as u32, MARGIN as u32);
        (i / w + m) * s + i % w + m
    }

    /// Where eight pixels are stored.
    #[inline(always)]
    pub fn places(&self, of: [u32; 8]) -> Places {
        let run = (1..8).all(|l| of[l] == of[0] + l as u32) && of[0] % self.w as u32 + 7 < self.w as u32;
        if run { Places::Run(self.place(of[0]) as usize) } else { Places::Each(of.map(|i| self.place(i))) }
    }
}

impl Plane {
    /// Nothing but zeros.
    pub fn new(w: usize, h: usize) -> Plane {
        let mut p = Plane::any(w, h);
        p.data.fill(0.0);
        p
    }

    /// With anything in it, to be written over.
    fn any(w: usize, h: usize) -> Plane {
        let shape = Shape::new(w, h);
        Plane { shape, data: SPARE.take(shape.all(), 0.0) }
    }

    /// All that is stored, the margin too.
    pub fn whole(&self) -> &[f32] {
        &self.data
    }

    /// Computed per pixel from its index.
    pub fn from_fn(w: usize, h: usize, f: impl Fn(usize) -> f32 + Sync) -> Plane {
        let [p] = each(w, h, |i| [f(i)]);
        p
    }

    /// The border pixels, outwards: of a whole row of the memory, and of the
    /// picture above and below.
    fn sides(row: &mut [f32], w: usize) {
        let (a, b) = (row[MARGIN], row[MARGIN + w - 1]);
        row[..MARGIN].fill(a);
        row[MARGIN + w..].fill(b);
    }

    fn ends(&mut self) {
        let (h, s) = (self.h, self.stride);
        for y in 0..MARGIN {
            self.data.copy_within(MARGIN * s..(MARGIN + 1) * s, y * s);
            self.data.copy_within((MARGIN + h - 1) * s..(MARGIN + h) * s, (MARGIN + h + y) * s);
        }
    }

    /// With margins in which the picture goes on as it comes to its edge, so that means
    /// over what lies on both sides keep a slope.
    pub fn leaning(mut self) -> Plane {
        let (w, h, stride) = (self.w, self.h, self.stride);
        for y in 0..h {
            let (first, last) = (self.index(0, y as isize), self.index(w as isize - 1, y as isize));
            self.lean(first, w, 1, true);
            self.lean(last, w, 1, false);
        }
        for x in 0..stride {
            self.lean(MARGIN * stride + x, h, stride, true);
            self.lean((MARGIN + h - 1) * stride + x, h, stride, false);
        }
        self
    }

    /// The margin next to the pixel stored at `edge`, one of the ends of `n` that are so many
    /// places `apart`: the first of them or the last.
    fn lean(&mut self, edge: usize, n: usize, apart: usize, first: bool) {
        let n = n.min(TREND);
        let place = |d: isize| (edge as isize + d * if first { apart as isize } else { -(apart as isize) }) as usize;
        let middle = 0.5 * (n - 1) as f32;
        let (mut mean, mut slope, mut squares, mut lo, mut hi) = (0.0, 0.0, 1e-9, f32::MAX, f32::MIN);
        for d in 0..n {
            let (v, off) = (self.data[place(d as isize)], d as f32 - middle);
            (mean, slope, squares) = (mean + v / n as f32, slope + v * off, squares + off * off);
            (lo, hi) = (lo.min(v), hi.max(v));
        }
        let slope = slope / squares;
        // Nothing changes its sign there: less than no light is none.
        let (least, most) = (if lo >= 0.0 { 0.0 } else { f32::MIN }, if hi <= 0.0 { 0.0 } else { f32::MAX });
        for d in 1..=MARGIN as isize {
            self.data[place(-d)] = (mean - slope * (middle + d as f32)).max(least).min(most);
        }
    }

    /// With margins that mirror the picture. What is told by several planes together, as sums
    /// and the products of the same samples are, stays true of samples there.
    pub fn mirrored(mut self) -> Plane {
        let (w, h, stride) = (self.w, self.h, self.stride);
        let ends = |first: usize, n: usize, apart: usize| (1..=MARGIN).flat_map(move |d| {
            let inside = (d - 1).min(n - 1) * apart;
            let last = first + (n - 1) * apart;
            [(first - d * apart, first + inside), (last + d * apart, last - inside)]
        });
        for y in 0..h {
            for (to, from) in ends(self.index(0, y as isize), w, 1) {
                self.data[to] = self.data[from];
            }
        }
        for (to, from) in ends(MARGIN * stride, h, stride) {
            self.data.copy_within(from..from + stride, to);
        }
        self
    }

    /// Mean over the `2 r + 1` square around every pixel.
    pub fn blur(&self, r: isize) -> Plane {
        let k = 1.0 / ((2 * r + 1) * (2 * r + 1)) as f32;
        let [p] = eights(self.w, self.h, |x, y| {
            let mut s = Fx8::zero();
            for dy in -r..=r {
                for dx in -r..=r {
                    s += self.load(x + dx, y + dy);
                }
            }
            [s * k]
        });
        p
    }

    /// The same, where no pixel lies outside of what `seen` holds in the
    /// `2 r + 1` square around it.
    pub fn within(&self, seen: &Plane, r: isize) -> Plane {
        let [p] = eights(self.w, self.h, |x, y| {
            let (mut lo, mut hi) = (seen.load(x, y), seen.load(x, y));
            for dy in -r..=r {
                for dx in -r..=r {
                    let v = seen.load(x + dx, y + dy);
                    (lo, hi) = (lo.min(v), hi.max(v));
                }
            }
            [self.load(x, y).max(lo).min(hi)]
        });
        p
    }

    /// Values made from those of two pictures, the margin's too.
    pub fn with(&self, other: &Plane, f: impl Fn(f32, f32) -> f32 + Sync) -> Plane {
        let mut out = Plane::any(self.w, self.h);
        par::chunks_mut(&mut out.data, self.stride, |y, row| {
            let (a, b) = (&self.data[y * self.stride..], &other.data[y * self.stride..]);
            row.iter_mut().zip(a).zip(b).for_each(|((o, a), b)| *o = f(*a, *b));
        });
        out
    }

    /// Every value changed by itself, the margin's too.
    pub fn map(&self, f: impl Fn(f32) -> f32 + Sync) -> Plane {
        self.with(self, |v, _| f(v))
    }

    /// Mean over all pixels.
    pub fn mean(&self) -> f32 {
        let rows = (0..self.h as isize).map(|y| (0..self.w as isize).map(|x| self.at(x, y)).sum::<f32>() / self.w as f32);
        rows.sum::<f32>() / self.h as f32
    }

    /// The picture at half the size: means over squares of four pixels.
    pub fn half(&self) -> Plane {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        Plane::from_fn(w, h, |i| {
            let (x, y) = (2 * (i % w) as isize, 2 * (i / w) as isize);
            0.25 * (self.at(x, y) + self.at(x + 1, y) + self.at(x, y + 1) + self.at(x + 1, y + 1))
        })
    }

    /// Give this picture the coarse part of `other`, which is half its size,
    /// as far as they differ by no more than `most`.
    pub fn settle(&mut self, other: &Plane, most: &Plane) {
        let mut off = self.half();
        for ((o, c), m) in off.data.iter_mut().zip(&other.data).zip(&most.data) {
            *o = (c - *o).clamp(-m, *m);
        }
        rows(std::slice::from_mut(self), |y, row| row[0].iter_mut().enumerate().for_each(|(x, v)| *v += off.between(x, y)));
    }

    /// The picture at about twice the size, `w` by `h`.
    pub fn twice(&self, w: usize, h: usize) -> Plane {
        Plane::from_fn(w, h, |i| self.between(i % w, i / w))
    }

    /// What it holds at a pixel of a picture of twice the size: between the centres
    /// of the four that are nearest.
    #[inline(always)]
    fn between(&self, x: usize, y: usize) -> f32 {
        let near = |i: usize| (i as isize / 2, i as isize / 2 + if i % 2 == 0 { -1 } else { 1 });
        let ((x0, x1), (y0, y1)) = (near(x), near(y));
        0.1875 * (self.at(x1, y0) + self.at(x0, y1)) + 0.5625 * self.at(x0, y0) + 0.0625 * self.at(x1, y1)
    }

    #[inline(always)]
    pub fn at(&self, x: isize, y: isize) -> f32 {
        self.data[self.index(x, y)]
    }

    /// Eight pixels from `(x, y)` rightwards; all may lie in the margin.
    #[inline(always)]
    pub fn load(&self, x: isize, y: isize) -> Fx8 {
        Fx8::load(&self.data[self.index(x, y)..][..8])
    }

    /// `N` pixels from `(x, y)` rightwards; all may lie in the margin.
    #[inline(always)]
    pub fn row<const N: usize>(&self, x: isize, y: isize) -> &[f32; N] {
        self.data[self.index(x, y)..].first_chunk().expect("no window reaches beyond the margin")
    }

    /// Pixel `i`, counted without the margin.
    #[inline(always)]
    pub fn pixel(&self, i: usize) -> f32 {
        self.data[self.place(i as u32) as usize]
    }
}

/// Places of eight pixels in a plane: one after another from the first, as most
/// are, or anywhere.
pub enum Places {
    Run(usize),
    Each([u32; 8]),
}

/// Compute planes of one size together, row by row: `f` fills or changes a row
/// of each. Many loops over one plane after another would keep threads waiting
/// for the last of them again and again.
pub fn rows(planes: &mut [Plane], f: impl Fn(usize, &mut [&mut [f32]]) + Sync) {
    let Some((w, h, stride)) = planes.first().map(|p| (p.w, p.h, p.stride)) else { return };
    let mut all: Vec<Vec<&mut [f32]>> = (0..h).map(|_| Vec::with_capacity(planes.len())).collect();
    for p in planes.iter_mut() {
        assert_eq!((p.w, p.h), (w, h), "planes of one size");
        let body = p.data[MARGIN * stride..].chunks_mut(stride);
        all.iter_mut().zip(body).for_each(|(rows, row)| rows.push(row));
    }
    par::chunks_mut(&mut all, 1, |y, rows| {
        let mut own: Vec<&mut [f32]> = rows[0].iter_mut().map(|r| &mut r[MARGIN..MARGIN + w]).collect();
        f(y, &mut own);
        rows[0].iter_mut().for_each(|r| Plane::sides(r, w));
    });
    planes.iter_mut().for_each(Plane::ends);
}

/// Some planes computed together, per pixel from its index.
pub fn each<const N: usize>(w: usize, h: usize, f: impl Fn(usize) -> [f32; N] + Sync) -> [Plane; N] {
    let mut all: [Plane; N] = from_fn(|_| Plane::any(w, h));
    rows(&mut all, |y, rows| {
        for x in 0..w {
            rows.iter_mut().zip(f(y * w + x)).for_each(|(r, v)| r[x] = v);
        }
    });
    all
}

/// The same, eight pixels from a place on at a time.
pub fn eights<const N: usize>(w: usize, h: usize, f: impl Fn(isize, isize) -> [Fx8; N] + Sync) -> [Plane; N] {
    let mut all: [Plane; N] = from_fn(|_| Plane::any(w, h));
    rows(&mut all, |y, rows| {
        for x in (0..w).step_by(8) {
            for (r, v) in rows.iter_mut().zip(f(x as isize, y as isize)) {
                match r[x..].first_chunk_mut::<8>() {
                    Some(to) => v.store(to),
                    None => r[x..].iter_mut().zip(v.to_array()).for_each(|(o, v)| *o = v),
                }
            }
        }
    });
    all
}

/// Planes of one size that many threads put together from tiles.
pub struct Mosaic {
    w: usize,
    h: usize,
    /// Rows of the picture that are written by one at a time.
    band: usize,
    planes: Vec<Plane>,
}

impl Mosaic {
    /// Of so many planes, from tiles of so many rows.
    pub fn new(w: usize, h: usize, planes: usize, band: usize) -> Mosaic {
        Mosaic { w, h, band, planes: (0..planes).map(|_| Plane::any(w, h)).collect() }
    }

    /// Have `n` tiles made and put where they belong. `make` tells the corner of
    /// a tile and the values that every plane has there, `across` of them for a
    /// row.
    pub fn fill<T: AsRef<[f32]>>(mut self, n: usize, across: usize, make: impl Fn(usize) -> ([usize; 2], Vec<T>) + Sync) -> Vec<Plane> {
        let (w, h, band) = (self.w, self.h, self.band);
        let stride = Shape::new(w, 0).stride;
        let mut bands: Vec<Vec<&mut [f32]>> = (0..h.div_ceil(band)).map(|_| vec![]).collect();
        for p in &mut self.planes {
            let body = p.data[MARGIN * stride..][..h * stride].chunks_mut(band * stride);
            bands.iter_mut().zip(body).for_each(|(b, rows)| b.push(rows));
        }
        let bands: Vec<Mutex<Vec<&mut [f32]>>> = bands.into_iter().map(Mutex::new).collect();
        par::for_each(n, |t| {
            let ([x, y], values) = make(t);
            let wide = across.min(w - x);
            for (to, from) in bands[y / band].lock().unwrap().iter_mut().zip(&values) {
                for (to, from) in to.chunks_mut(stride).zip(from.as_ref().chunks(across)) {
                    to[MARGIN + x..][..wide].copy_from_slice(&from[..wide]);
                }
            }
        });
        drop(bands);
        par::map_into(self.planes, |_, mut p| {
            p.data[MARGIN * stride..][..h * stride].chunks_mut(stride).for_each(|row| Plane::sides(row, w));
            p.ends();
            p
        })
    }
}

/// A value for every pixel of a picture.
pub fn all<T: Send>(w: usize, h: usize, of: impl Fn(usize) -> T + Sync) -> Vec<T> {
    par::map(h, |y| (y * w..(y + 1) * w).map(&of).collect::<Vec<_>>()).into_iter().flatten().collect()
}

/// The channels of a colour for every pixel.
pub fn colour(w: usize, h: usize, of: impl Fn(usize) -> V3 + Sync) -> [Plane; 3] {
    each(w, h, |i| of(i).to_array())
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

    #[test]
    fn a_mirrored_margin_has_what_lies_inside() {
        for (w, h) in [(40, 24), (13, 5), (1, 1)] {
            let p = Plane::from_fn(w, h, |i| i as f32).mirrored();
            let back = |v: isize, n: usize| (if v < 0 { -1 - v } else if v >= n as isize { 2 * n as isize - 1 - v } else { v }).clamp(0, n as isize - 1) as usize;
            let m = MARGIN as isize;
            for (x, y) in (-m..h as isize + m).flat_map(|y| (-m..w as isize + m).map(move |x| (x, y))) {
                assert_eq!(p.at(x, y), (back(y, h) * w + back(x, w)) as f32, "{x}, {y} of {w}x{h}");
            }
        }
    }

    #[test]
    fn nothing_is_left_of_what_a_buffer_has_held() {
        let (w, h) = (301, 230);
        let spoil = || (0..4).for_each(|_| SPARE.give(vec![f32::NAN; Shape::new(w, h).all()]));
        let whole = |what: &str, p: &Plane| assert!(p.whole().iter().all(|v| !v.is_nan()), "{what}");
        spoil();
        whole("zeros", &Plane::new(w, h));
        spoil();
        let p = Plane::from_fn(w, h, |i| i as f32);
        whole("by pixels", &p);
        spoil();
        whole("by eights", &p.blur(1));
        spoil();
        whole("from two", &p.with(&p, |a, b| a + b));
        spoil();
        whole("a copy", &p.clone());
        spoil();
        let (across, down) = (w.div_ceil(48), h.div_ceil(48));
        let tiles = Mosaic::new(w, h, 1, 48).fill(across * down, 48, |t| ([t % across * 48, t / across * 48], vec![vec![1.0; 48 * 48]]));
        whole("from tiles", &tiles[0]);
    }
}
