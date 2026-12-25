//! Drawing points from a picture in proportion to its brightness.

use em_base::{par, Fx8, Ix8, LANES};

/// Weights of a grid over the unit square, ready to draw from.
#[derive(Clone)]
pub struct Table {
    w: usize,
    h: usize,
    /// Row and per-row column cumulative distributions, each ending at 1.
    rows: Vec<f32>,
    cols: Vec<f32>,
    /// Sum of all weights.
    pub sum: f32,
}

impl Table {
    pub fn new(w: usize, h: usize, weight: impl Fn(usize, usize) -> f32) -> Table {
        let mut rows = vec![0.0; h + 1];
        let mut cols = vec![0.0; (w + 1) * h];
        for y in 0..h {
            let c = &mut cols[y * (w + 1)..][..w + 1];
            for x in 0..w {
                c[x + 1] = c[x] + weight(x, y);
            }
            let sum = c[w];
            for (x, v) in c.iter_mut().enumerate() {
                *v = if sum > 0.0 { *v / sum } else { x as f32 / w as f32 };
            }
            rows[y + 1] = rows[y] + sum;
        }
        let sum = rows[h];
        rows.iter_mut().for_each(|v| *v /= sum.max(1e-30));
        Table { w, h, rows, cols, sum }
    }

    /// A point of the unit square, from two uniform variates.
    pub fn sample(&self, u: f32, v: f32) -> (f32, f32) {
        let (y, fy) = invert(&self.rows, v);
        let (x, fx) = invert(&self.cols[y * (self.w + 1)..][..self.w + 1], u);
        ((x as f32 + fx) / self.w as f32, (y as f32 + fy) / self.h as f32)
    }

    /// Density of `sample` at a point; 1 on average.
    pub fn density(&self, u: f32, v: f32) -> f32 {
        let x = ((u * self.w as f32) as usize).min(self.w - 1);
        let y = ((v * self.h as f32) as usize).min(self.h - 1);
        let c = &self.cols[y * (self.w + 1)..];
        (c[x + 1] - c[x]) * (self.rows[y + 1] - self.rows[y]) * (self.w * self.h) as f32
    }
}

/// A function of the unit square worked out in advance, at the centre of each
/// of `side` by `side` cells. Drawing one of so many points is as good as
/// drawing any, and a good deal faster.
pub struct Grid<T> {
    side: usize,
    cells: Vec<T>,
}

impl<T: Send + Clone> Grid<T> {
    pub fn new(side: usize, f: impl Fn(f32, f32) -> T + Sync) -> Grid<T> {
        let at = |i: usize| (i as f32 + 0.5) / side as f32;
        Grid { side, cells: par::map(side, |y| (0..side).map(|x| f(at(x), at(y))).collect::<Vec<_>>()).concat() }
    }

    #[inline(always)]
    pub fn at(&self, u: f32, v: f32) -> &T {
        let cell = |u: f32| ((u * self.side as f32) as usize).min(self.side - 1);
        &self.cells[cell(v) * self.side + cell(u)]
    }

    /// `at` for eight points.
    #[inline(always)]
    pub fn at8(&self, u: Fx8, v: Fx8) -> [&T; LANES] {
        let side = self.side as f32;
        cells(u * side, v * side, self.side, self.side).map(|i| &self.cells[i as usize])
    }
}

/// Which of `w` by `h` cells, counted row by row, each of eight points lies in.
/// Points are given in cells from the first corner; those outside count for
/// the nearest cell, and what is no number for the first.
#[inline(always)]
pub fn cells(x: Fx8, y: Fx8, w: usize, h: usize) -> [u32; LANES] {
    let cell = |x: Fx8, n: usize| x.clamp(0.0, n as f32 - 1.0).to_int();
    (cell(y, h) * Ix8::splat(w as i32) + cell(x, w)).to_array().map(|i| i as u32)
}

/// Bin and fractional position where a cumulative table reaches `u`.
fn invert(cdf: &[f32], u: f32) -> (usize, f32) {
    let i = cdf.partition_point(|&c| c <= u).clamp(1, cdf.len() - 1) - 1;
    (i, ((u - cdf[i]) / (cdf[i + 1] - cdf[i]).max(1e-12)).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Points fall as often as the density says, and never where it is 0.
    #[test]
    fn draws_follow_the_weights() {
        let weight = |x: usize, y: usize| if (x + y) % 3 == 0 { 0.0 } else { (1 + x * y) as f32 };
        let t = Table::new(7, 5, weight);
        let mut r = Rng::new(3);
        let mut count = [0.0f32; 35];
        let n = 60_000;
        for _ in 0..n {
            let (u, v) = t.sample(r.f(), r.f());
            assert!(t.density(u, v) > 0.0);
            count[(v * 5.0) as usize * 7 + (u * 7.0) as usize] += 1.0 / n as f32;
        }
        for (i, c) in count.iter().enumerate() {
            assert!((c - weight(i % 7, i / 7) / t.sum).abs() < 0.004, "{i}: {c}");
        }
    }
}
