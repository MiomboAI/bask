//! What is kept of places: some numbers for each, one after the other for a whole
//! line, so that eight neighbours load in one go.

use em_base::simd::loads;
use em_base::{Fx8, Mx8, LANES, V3};
use std::array::from_fn;

/// Places in lines. A line has a rim on both sides, so that neighbours can be
/// asked for without a look at where it ends.
#[derive(Copy, Clone)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    rim: usize,
    /// Width with both rims.
    wide: usize,
}

/// `N` numbers for every place.
pub struct Table<const N: usize> {
    pub g: Grid,
    v: Vec<f32>,
}

/// Some lines of a table that are being filled. Places in it count from its first
/// line.
pub struct Lines<'a, const N: usize> {
    g: Grid,
    v: &'a mut [f32],
}

impl Grid {
    /// `rim` is how far beside a line anybody asks.
    pub fn new(w: usize, h: usize, rim: usize) -> Grid {
        Grid { w, h, rim, wide: w.next_multiple_of(LANES) + 2 * rim }
    }

    /// The same for every other place of every other line.
    pub fn halved(&self) -> Grid {
        Grid::new(self.w.div_ceil(2), self.h.div_ceil(2), self.rim)
    }

    /// Where the first number of a place is, for those of which there are `N`.
    #[inline(always)]
    fn start<const N: usize>(&self, x: isize, y: usize) -> usize {
        y * N * self.wide + (self.rim as isize + x) as usize
    }
}

impl<const N: usize> Table<N> {
    /// With the same for every place, and for those in the rim.
    pub fn new(g: Grid, same: [f32; N]) -> Table<N> {
        let mut v = vec![0.0; g.h * N * g.wide];
        for (k, same) in same.into_iter().enumerate().filter(|(_, s)| *s != 0.0) {
            v.chunks_exact_mut(g.wide).skip(k).step_by(N).for_each(|line| line.fill(same));
        }
        Table { g, v }
    }

    /// With no lines at all.
    pub fn empty(g: Grid) -> Table<N> {
        Table { g: Grid { h: 0, ..g }, v: vec![] }
    }

    /// Eight places side by side, from the one at `x` on.
    #[inline(always)]
    pub fn along(&self, x: isize, y: usize) -> [Fx8; N] {
        loads(&self.v, self.g.start::<N>(x, y), self.g.wide)
    }

    /// Eight places anywhere.
    #[inline(always)]
    pub fn each(&self, at: &[(usize, usize); LANES]) -> [Fx8; N] {
        let i = at.map(|(x, y)| self.g.start::<N>(x as isize, y) as u32);
        from_fn(|k| Fx8::load_at(&self.v[k * self.g.wide..], &i))
    }

    pub fn one(&self, x: usize, y: usize) -> [f32; N] {
        let i = self.g.start::<N>(x as isize, y);
        from_fn(|k| self.v[i + k * self.g.wide])
    }

    /// Parts of so many lines each, to be filled side by side.
    pub fn parts(&mut self, lines: usize) -> Vec<Lines<'_, N>> {
        let g = self.g;
        self.v.chunks_mut(lines * N * g.wide).map(|v| Lines { g, v }).collect()
    }
}

impl<const N: usize> Lines<'_, N> {
    /// How many there are.
    pub fn len(&self) -> usize {
        self.v.len() / (N * self.g.wide)
    }

    /// Fill in eight places anywhere, those of `lanes`.
    #[inline(always)]
    pub fn put(&mut self, at: impl Fn(usize) -> (usize, usize), of: [Fx8; N], lanes: Mx8) {
        let i: [usize; LANES] = from_fn(|l| {
            let (x, y) = at(l);
            self.g.start::<N>(x as isize, y)
        });
        for (k, of) in of.into_iter().enumerate() {
            let (to, of) = (&mut self.v[k * self.g.wide..], of.to_array());
            lanes.each().for_each(|l| to[i[l]] = of[l]);
        }
    }

    /// Fill in eight side by side.
    #[inline(always)]
    pub fn put_along(&mut self, x: usize, y: usize, of: [Fx8; N]) {
        let i = self.g.start::<N>(x as isize, y);
        for (k, of) in of.into_iter().enumerate() {
            of.store(&mut self.v[i + k * self.g.wide..][..LANES]);
        }
    }

    /// What has been filled in.
    #[inline(always)]
    pub fn along(&self, x: usize, y: usize) -> [Fx8; N] {
        loads(self.v, self.g.start::<N>(x as isize, y), self.g.wide)
    }

    pub fn put_one(&mut self, (x, y): (usize, usize), of: [f32; N]) {
        let i = self.g.start::<N>(x as isize, y);
        for (k, of) in of.into_iter().enumerate() {
            self.v[i + k * self.g.wide] = of;
        }
    }

    /// Add a colour to the numbers from `k` on.
    pub fn add(&mut self, (x, y): (usize, usize), k: usize, of: V3) {
        let i = self.g.start::<N>(x as isize, y);
        for (k, of) in (k..).zip(of.to_array()) {
            self.v[i + k * self.g.wide] += of;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_found_where_they_were_put() {
        let of = |x: usize, y: usize, k: usize| (x * 100 + y * 10 + k) as f32;
        let mut t = Table::<3>::new(Grid::new(21, 10, 5), [-1.0; 3]);
        for (part, mut lines) in t.parts(4).into_iter().enumerate() {
            for (j, x) in (0..lines.len()).flat_map(|j| (0..21).map(move |x| (j, x))) {
                lines.put_one((x, j), from_fn(|k| of(x, part * 4 + j, k)));
            }
        }
        assert_eq!(t.one(20, 9), [of(20, 9, 0), of(20, 9, 1), of(20, 9, 2)]);
        let side_by_side = t.along(13, 7);
        let anywhere = t.each(&from_fn(|l| (20 - l, l)));
        for l in 0..LANES {
            assert_eq!(side_by_side[2].lane(l), of(13 + l, 7, 2));
            assert_eq!(anywhere[1].lane(l), of(20 - l, l, 1));
        }
        // Beside a line there is what was there at first.
        assert_eq!(t.along(-3, 4)[0].to_array()[..4], [-1.0, -1.0, -1.0, of(0, 4, 0)]);
    }

    #[test]
    fn only_the_lanes_that_are_asked_for_are_filled() {
        let mut t = Table::<1>::new(Grid::new(8, 1, 0), [0.0]);
        t.parts(1)[0].put(|l| (7 - l, 0), [Fx8::splat(2.0)], Mx8::first(3));
        assert_eq!(t.along(0, 0)[0].to_array(), [0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0, 2.0]);
    }
}
