//! A field given by its values on an even net, such as smoke from a
//! simulation. Outside of the net it is zero.

use em_base::{hash, Fx8, Ix8, V3x8, V3};
use std::fmt;

pub struct Lattice {
    /// First point, distance between points, points along x, y and z.
    pub lo: V3,
    pub h: f32,
    pub n: [usize; 3],
    v: Vec<f32>,
    /// Blocks of cells that hold anything but zeros.
    blocks: [usize; 3],
    full: Vec<bool>,
}

/// Cells along the side of a block.
const SIDE: usize = 8;

/// Stretches of a ray with something on them, nearest first.
pub struct Spans {
    n: usize,
    each: [(f32, f32); 6],
}

impl Lattice {
    /// `v` holds the values, x fastest, then y.
    pub fn new(lo: V3, h: f32, n: [usize; 3], v: Vec<f32>) -> Lattice {
        assert!(v.len() == n.iter().product() && n.iter().all(|&n| n > 1));
        let blocks = n.map(|n| (n - 1).div_ceil(SIDE));
        let mut full = vec![false; blocks.iter().product()];
        for (i, _) in v.iter().enumerate().filter(|v| *v.1 != 0.0) {
            // A point on a border belongs to the cells on both sides.
            let at = [i % n[0], i / n[0] % n[1], i / n[0] / n[1]];
            let span = |a: usize| at[a].saturating_sub(1) / SIDE..=(at[a] / SIDE).min(blocks[a] - 1);
            for z in span(2) {
                for y in span(1) {
                    for x in span(0) {
                        full[x + blocks[0] * (y + blocks[1] * z)] = true;
                    }
                }
            }
        }
        Lattice { lo, h, n, v, blocks, full }
    }

    pub fn hi(&self) -> V3 {
        self.lo + V3::new((self.n[0] - 1) as f32, (self.n[1] - 1) as f32, (self.n[2] - 1) as f32) * self.h
    }

    /// The value of a point of the net.
    pub fn at(&self, [x, y, z]: [usize; 3]) -> f32 {
        self.v[x + self.n[0] * (y + self.n[1] * z)]
    }

    /// Values at 8 places, linear between points.
    #[inline(always)]
    pub fn sample(&self, p: V3x8) -> Fx8 {
        let (zero, one) = (Fx8::zero(), Fx8::one());
        let q = (p - V3x8::splat(self.lo)) * (1.0 / self.h);
        let cell = |q: Fx8, n: usize| {
            let c = q.floor().max(zero).min(Fx8::splat((n - 2) as f32));
            let f = q - c;
            (c.to_int(), f, f.ge(zero) & f.le(one))
        };
        let ((x, fx, a), (y, fy, b), (z, fz, c)) = (cell(q.x, self.n[0]), cell(q.y, self.n[1]), cell(q.z, self.n[2]));
        let inside = a & b & c;
        if !inside.any() {
            return zero;
        }
        let (dy, dz) = (Ix8::splat(self.n[0] as i32), Ix8::splat((self.n[0] * self.n[1]) as i32));
        let i = x + y * dy + z * dz;
        let row = |i: Ix8| {
            let v = Fx8::gather(&self.v, i);
            (Fx8::gather(&self.v, i + Ix8::splat(1)) - v).mul_add(fx, v)
        };
        let flat = |i: Ix8| {
            let v = row(i);
            (row(i + dy) - v).mul_add(fy, v)
        };
        let v = flat(i);
        inside.select((flat(i + dz) - v).mul_add(fz, v), zero)
    }

    /// The stretches of a ray between `near` and `far` that run through
    /// blocks with something in them.
    pub fn spans(&self, o: V3, d: V3, near: f32, far: f32) -> Spans {
        let side = self.h * SIDE as f32;
        let (o, d) = ((o - self.lo) / side, d / side);
        let mut out = Spans::default();
        let start = o + d * (near + 1e-4 * (far - near));
        let mut at = [0isize; 3];
        // Distance to the next border and between borders, for each axis.
        let (mut next, mut step, mut way) = ([f32::INFINITY; 3], [f32::INFINITY; 3], [0isize; 3]);
        for a in 0..3 {
            at[a] = (start[a].floor() as isize).clamp(0, self.blocks[a] as isize - 1);
            if d[a].abs() > 1e-12 {
                way[a] = if d[a] > 0.0 { 1 } else { -1 };
                let border = (at[a] + (way[a] > 0) as isize) as f32;
                next[a] = (border - o[a]) / d[a];
                step[a] = 1.0 / d[a].abs();
            }
        }
        let mut t = near;
        while t < far {
            let a = if next[0] < next[1] && next[0] < next[2] { 0 } else if next[1] < next[2] { 1 } else { 2 };
            let end = next[a].min(far);
            let b = at[0] as usize + self.blocks[0] * (at[1] as usize + self.blocks[1] * at[2] as usize);
            if self.full[b] && end > t {
                out.add(t, end);
            }
            t = end;
            at[a] += way[a];
            next[a] += step[a];
            if at[a] < 0 || at[a] >= self.blocks[a] as isize {
                break;
            }
        }
        out
    }
}

impl Default for Spans {
    fn default() -> Spans {
        Spans { n: 0, each: [(0.0, 0.0); 6] }
    }
}

impl Spans {
    /// Go on from the last stretch, or begin another if there is a gap. The
    /// gap does not count when there are too many.
    fn add(&mut self, from: f32, to: f32) {
        let last = self.n.saturating_sub(1);
        if self.n > 0 && (self.each[last].1 >= from || self.n == self.each.len()) {
            self.each[last].1 = to;
        } else {
            self.each[self.n] = (from, to);
            self.n += 1;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Length of all stretches together.
    pub fn len(&self) -> f32 {
        self.each[..self.n].iter().map(|s| s.1 - s.0).sum()
    }

    /// Distances along the ray that divide the stretches into even steps, each
    /// distance at `jitter` of its step. Returns how long a step is.
    #[inline(always)]
    pub fn divide(&self, jitter: f32, out: &mut [f32]) -> f32 {
        let step = self.len() / out.len() as f32;
        let (mut k, mut before) = (0, 0.0);
        for (i, t) in out.iter_mut().enumerate() {
            let along = (i as f32 + jitter) * step;
            while k + 1 < self.n && along - before > self.each[k].1 - self.each[k].0 {
                before += self.each[k].1 - self.each[k].0;
                k += 1;
            }
            *t = self.each[k].0 + along - before;
        }
        step
    }
}

/// Values are many; a hash tells two of them apart.
impl fmt::Debug for Lattice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = self.v.iter().fold(0, |k, v| hash::combine64(k, v.to_bits() as u64));
        write!(f, "Lattice({:?} {} {:?} {key:x})", self.lo, self.h, self.n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    #[test]
    fn a_ray_finds_all_there_is_and_skips_the_rest() {
        let n = [33, 65, 33];
        let place = |i: usize| v3((i % n[0]) as f32, (i / n[0] % n[1]) as f32, (i / n[0] / n[1]) as f32) * 0.5;
        let blob = |p: V3| (1.0 - (p - v3(4.0, 20.0, 9.0)).len() / 3.0).max(0.0);
        let l = Lattice::new(V3::ZERO, 0.5, n, (0..n.iter().product()).map(|i| blob(place(i))).collect());
        let (o, d) = (v3(-1.0, 12.0, 6.0), v3(5.2, 8.3, 3.1).norm());
        let (near, far) = (1.5, 18.0);
        let sum = |spans: &Spans| {
            let mut t = vec![0.0; 4000];
            let step = spans.divide(0.5, &mut t);
            t.iter().map(|&t| l.sample(V3x8::splat(o + d * t)).lane(3) * step).sum::<f32>()
        };
        let mut all = Spans::default();
        all.add(near, far);
        let spans = l.spans(o, d, near, far);
        let (long, short) = (sum(&all), sum(&spans));
        assert!(long > 1.0 && (long / short - 1.0).abs() < 0.01, "{long} {short}");
        assert!(spans.len() < 0.8 * (far - near), "{} of {}", spans.len(), far - near);
        assert!(l.spans(v3(-1.0, 2.0, 2.0), V3::X, 1.0, 17.0).is_empty());
    }

    #[test]
    fn values_run_straight_between_points_and_end_with_the_net() {
        let n = [4, 5, 6];
        let place = |i: usize| v3((i % n[0]) as f32, (i / n[0] % n[1]) as f32, (i / n[0] / n[1]) as f32) * 2.0;
        let f = |p: V3| 1.0 + p.x - 0.5 * p.y + 0.25 * p.z;
        let l = Lattice::new(V3::ZERO, 2.0, n, (0..n.iter().product()).map(|i| f(place(i))).collect());
        let mut rng = hash::Rng::new(4);
        for _ in 0..200 {
            let p = v3(rng.range(-1.0, 7.0), rng.range(-1.0, 9.0), rng.range(-1.0, 11.0));
            let inside = p.x.min(p.y).min(p.z) >= 0.0 && p.x <= 6.0 && p.y <= 8.0 && p.z <= 10.0;
            let want = if inside { f(p) } else { 0.0 };
            assert!((l.sample(V3x8::splat(p)).lane(5) - want).abs() < 1e-4, "{p:?}");
        }
    }
}
