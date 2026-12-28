//! Tiles for filters that compare a whole tile with a shifted or moved one
//! before going on to the next: the difference of two patches is then a sum
//! over differences of pixels that are computed only once.

use super::plane::{Mosaic, Plane};
use super::signal::Signal;
use em_base::Fx8;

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
    /// Its first pixel, and the one behind its last.
    pub fn corners(&self) -> [[usize; 2]; 2] {
        [[self.x, self.y], [self.x + 8 * self.vecs, self.y + self.rows]]
    }

    /// Eight pixels at a time: where they are in the picture and in what is kept
    /// for the tile.
    #[inline(always)]
    pub fn cells(&self, mut f: impl FnMut(isize, isize, usize)) {
        for j in 0..self.rows {
            for v in 0..self.vecs {
                f((self.x + 8 * v) as isize, (self.y + j) as isize, j * W + 8 * v);
            }
        }
    }

    /// The same for the tile with the rim that patches of `N` x `N` pixels
    /// need, and the place in a `Rimmed`.
    #[inline(always)]
    pub fn rimmed<const N: usize>(&self, mut f: impl FnMut(isize, isize, usize)) {
        let (x, y, first) = (self.x as isize - 8, self.y as isize - (N / 2) as isize, RIM - N / 2);
        for j in 0..self.rows + N - 1 {
            for v in 0..self.vecs + 2 {
                f(x + 8 * v as isize, y + j as isize, (first + j) * RIM_W + 8 * v);
            }
        }
    }
}

/// One value per pixel of a tile and its rim.
pub struct Rimmed(Vec<f32>);

/// Where a place of a tile without its rim is in one that has it.
#[inline(always)]
fn inside(at: usize) -> usize {
    (at / W + RIM) * RIM_W + 8 + at % W
}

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
    /// Some of a row, from a place on.
    #[inline(always)]
    pub fn row(&mut self, at: usize, long: usize) -> &mut [f32] {
        &mut self.0[at..at + long]
    }
    /// The value at place `at` of an `Inner`.
    #[inline(always)]
    pub fn inner(&self, at: usize) -> Fx8 {
        self.get(inside(at))
    }
    #[inline(always)]
    pub fn put_inner(&mut self, at: usize, v: Fx8) {
        self.put(inside(at), v);
    }
    /// Mean over the patch of `N` x `N` pixels around every pixel of the tile:
    /// first along the rows, then across them.
    #[inline(always)]
    pub fn patches<const N: usize>(&self, tile: &Tile) -> Inner {
        let mut rows = [0.0; W * RIM_H];
        for j in 0..tile.rows + N - 1 {
            for v in 0..tile.vecs {
                let first = (RIM - N / 2 + j) * RIM_W + 8 - N / 2 + 8 * v;
                let sum = (1..N).fold(self.get(first), |s, k| s + self.get(first + k));
                sum.store(&mut rows[j * W + 8 * v..][..8]);
            }
        }
        let mut out = Inner::new();
        tile.cells(|_, _, at| {
            let row = |k: usize| Fx8::load(&rows[at + k * W..][..8]);
            let sum = (1..N).fold(row(0), |s, k| s + row(k));
            out.put(at, sum * (1.0 / (N * N) as f32));
        });
        out
    }
}

/// One value per pixel of a tile without its rim.
pub struct Inner([f32; W * H]);

impl Inner {
    pub fn new() -> Inner {
        Inner([0.0; W * H])
    }
    #[inline(always)]
    pub fn put(&mut self, at: usize, v: Fx8) {
        v.store(&mut self.0[at..at + 8]);
    }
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

    /// Add channels, and their variance if they have one, over the whole tile.
    pub fn add_all<'a>(&mut self, tile: &Tile, k: &Inner, c: impl Iterator<Item = &'a Rimmed>, var: Option<&Rimmed>) {
        let (last, channels) = self.v.split_last_mut().unwrap();
        for (a, c) in channels.iter_mut().zip(c) {
            tile.cells(|_, _, at| {
                let a = &mut a[at..at + 8];
                c.inner(at).mul_add(k.at(at), Fx8::load(a)).store(a);
            });
        }
        if let Some(var) = var {
            tile.cells(|_, _, at| {
                let (a, k) = (&mut last[at..at + 8], k.at(at));
                var.inner(at).mul_add(k * k, Fx8::load(a)).store(a);
            });
        }
        tile.cells(|_, _, at| {
            let a = &mut self.weight[at..at + 8];
            (Fx8::load(a) + k.at(at)).store(a);
        });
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

/// Compute means tile by tile: `f` returns those of a tile, with as many
/// `channels` each.
pub fn assemble(w: usize, h: usize, channels: &[usize], f: impl Fn(Tile) -> Vec<Mean> + Sync) -> Vec<Total> {
    let tx = w.div_ceil(W);
    let all = Mosaic::new(w, h, channels.iter().map(|n| n + 2).sum(), H);
    let mut all = all
        .fill(tx * h.div_ceil(H), W, |t| {
            let (x, y) = (t % tx * W, t / tx * H);
            let means = f(Tile { x, y, vecs: W.min(w - x).div_ceil(8), rows: H.min(h - y) });
            ([x, y], means.into_iter().flat_map(|m| m.0).collect())
        })
        .into_iter();
    let mut total = |n: &usize| {
        let c = all.by_ref().take(*n).collect();
        let [var, weight] = [(); 2].map(|_| all.next().expect("one of each plane"));
        Total { mean: Signal { c, var }, weight }
    };
    channels.iter().map(&mut total).collect()
}
