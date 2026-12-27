//! Tiles for filters that compare a whole tile with a shifted or moved one
//! before going on to the next: the difference of two patches is then a sum
//! over differences of pixels that are computed only once.

use super::plane::Plane;
use super::signal::Signal;
use em_base::{par, Fx8};

const W: usize = 64;
const H: usize = 32;
/// Differences are kept with a rim, for patches that hang over the tile: a
/// vector at the sides, some rows above and below.
const RIM: usize = 3;
const RIM_W: usize = W + 16;
const RIM_H: usize = H + 2 * RIM;
/// Less of a sample than this is none.
const SOME: f32 = 0.01;
/// Side of the largest patch that the rim has room for.
pub const BROAD: usize = 2 * RIM + 1;

/// A part of the picture, measured in vectors of eight pixels.
pub struct Tile {
    x: usize,
    y: usize,
    vecs: usize,
    rows: usize,
}

impl Tile {
    /// Eight pixels at a time: where they are in the picture and in a sum.
    pub fn cells(&self) -> impl Iterator<Item = (isize, isize, usize)> + '_ {
        (0..self.rows).flat_map(move |j| (0..self.vecs).map(move |v| ((self.x + 8 * v) as isize, (self.y + j) as isize, j * W + 8 * v)))
    }

    /// Which of `rimmed` these are.
    pub fn within<const N: usize>(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.rows).flat_map(move |j| (0..self.vecs).map(move |v| (j + N / 2) * (self.vecs + 2) + v + 1))
    }

    /// The same for the tile with the rim that patches of `N` x `N` pixels
    /// need, and the place in a `Rimmed`.
    pub fn rimmed<const N: usize>(&self) -> impl Iterator<Item = (isize, isize, usize)> + '_ {
        let (x, y, first) = (self.x as isize - 8, self.y as isize - (N / 2) as isize, RIM - N / 2);
        (0..self.rows + N - 1).flat_map(move |j| (0..self.vecs + 2).map(move |v| (x + 8 * v as isize, y + j as isize, (first + j) * RIM_W + 8 * v)))
    }
}

/// One value per pixel of a tile and its rim.
pub struct Rimmed(Vec<f32>);

impl Rimmed {
    pub fn new() -> Rimmed {
        Rimmed(vec![0.0; RIM_W * RIM_H])
    }
    #[inline(always)]
    pub fn put(&mut self, at: usize, v: Fx8) {
        v.store(&mut self.0[at..at + 8]);
    }
    #[inline(always)]
    pub fn get(&self, at: usize) -> Fx8 {
        Fx8::load(&self.0[at..at + 8])
    }
    /// The value at place `at` of a sum.
    #[inline(always)]
    pub fn inner(&self, at: usize) -> Fx8 {
        self.get((at / W + RIM) * RIM_W + 8 + at % W)
    }
    /// Mean over the patch of `N` x `N` pixels around every place of a sum:
    /// first along the rows, then across them.
    #[inline(always)]
    pub fn patches<const N: usize>(&self, tile: &Tile) -> Patches {
        let mut rows = [0.0; W * RIM_H];
        for j in 0..tile.rows + N - 1 {
            for v in 0..tile.vecs {
                let first = (RIM - N / 2 + j) * RIM_W + 8 - N / 2 + 8 * v;
                let sum = (1..N).fold(self.get(first), |s, k| s + self.get(first + k));
                sum.store(&mut rows[j * W + 8 * v..][..8]);
            }
        }
        let mut out = Patches([0.0; W * H]);
        for (_, _, at) in tile.cells() {
            let row = |k: usize| Fx8::load(&rows[at + k * W..][..8]);
            let sum = (1..N).fold(row(0), |s, k| s + row(k));
            (sum * (1.0 / (N * N) as f32)).store(&mut out.0[at..at + 8]);
        }
        out
    }
}

/// Means of patches around the pixels of a tile.
pub struct Patches([f32; W * H]);

impl Patches {
    #[inline(always)]
    pub fn at(&self, at: usize) -> Fx8 {
        Fx8::load(&self.0[at..at + 8])
    }
}

/// Weighted sums of a signal over a tile.
pub struct Sum {
    /// The channels, then the variance.
    v: Vec<Vec<f32>>,
    weight: Vec<f32>,
}

impl Sum {
    /// For a signal of `n` channels.
    pub fn new(n: usize) -> Sum {
        Sum { v: vec![vec![0.0; W * H]; n + 1], weight: vec![0.0; W * H] }
    }

    #[inline(always)]
    pub fn add(&mut self, at: usize, k: Fx8, c: impl Iterator<Item = Fx8>, var: Fx8) {
        let (last, channels) = self.v.split_last_mut().unwrap();
        for (a, c) in channels.iter_mut().zip(c) {
            let a = &mut a[at..at + 8];
            c.mul_add(k, Fx8::load(a)).store(a);
        }
        let a = &mut last[at..at + 8];
        var.mul_add(k * k, Fx8::load(a)).store(a);
        let a = &mut self.weight[at..at + 8];
        (Fx8::load(a) + k).store(a);
    }

    /// Weighted means, and the variance that is left in them. Nothing where
    /// hardly anything was added: it does not look like what is there.
    pub fn mean(mut self) -> Mean {
        let n = self.v.len() - 1;
        self.weight.iter_mut().filter(|w| **w < SOME).for_each(|w| *w = 0.0);
        for (i, a) in self.v.iter_mut().enumerate() {
            for (v, w) in a.iter_mut().zip(&self.weight) {
                *v *= if *w > 0.0 { 1.0 / if i == n { w * w } else { *w } } else { 0.0 };
            }
        }
        self.v.push(self.weight);
        Mean(self.v)
    }
}

/// Channels, variance and weight of a mean over one tile.
pub struct Mean(Vec<Vec<f32>>);

/// The same over a whole picture.
pub struct Total {
    pub mean: Signal,
    /// How much was added in every pixel.
    pub weight: Plane,
}

/// Compute means tile by tile; `f` returns the same number of them, of the
/// same shapes, for every tile.
pub fn assemble(w: usize, h: usize, f: impl Fn(Tile) -> Vec<Mean> + Sync) -> Vec<Total> {
    let tx = w.div_ceil(W);
    let tiles = par::map(tx * h.div_ceil(H), |t| {
        let (x, y) = (t % tx * W, t / tx * H);
        f(Tile { x, y, vecs: W.min(w - x).div_ceil(8), rows: H.min(h - y) })
    });
    let plane = |k: usize, c: usize| {
        let mut p = Plane::new(w, h);
        p.fill_rows(|y, row| {
            for (i, part) in row.chunks_mut(W).enumerate() {
                part.copy_from_slice(&tiles[y / H * tx + i][k].0[c][y % H * W..][..part.len()]);
            }
        });
        p.pad();
        p
    };
    let total = |k: usize| {
        let n = tiles[0][k].0.len() - 2;
        Total { mean: Signal { c: (0..n).map(|c| plane(k, c)).collect(), var: plane(k, n) }, weight: plane(k, n + 1) }
    };
    (0..tiles[0].len()).map(total).collect()
}
