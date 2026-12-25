//! A field given by its values on an even net, such as smoke from a
//! simulation. Outside of the net it is zero.

use em_base::{hash, Fx8, V3x8, V3};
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

    /// Values at 8 places, linear between points.
    pub fn sample(&self, p: V3x8) -> Fx8 {
        let mut out = [0.0; 8];
        for (l, o) in out.iter_mut().enumerate() {
            let q = (p.lane(l) - self.lo) / self.h;
            let inside = |v: f32, n: usize| v >= 0.0 && v < (n - 1) as f32;
            if !(inside(q.x, self.n[0]) && inside(q.y, self.n[1]) && inside(q.z, self.n[2])) {
                continue;
            }
            let (x, y, z) = (q.x as usize, q.y as usize, q.z as usize);
            let (fx, fy, fz) = (q.x - x as f32, q.y - y as f32, q.z - z as f32);
            let i = x + self.n[0] * (y + self.n[1] * z);
            let (dy, dz) = (self.n[0], self.n[0] * self.n[1]);
            let row = |i: usize| self.v[i] + (self.v[i + 1] - self.v[i]) * fx;
            let flat = |i: usize| row(i) + (row(i + dy) - row(i)) * fy;
            *o = flat(i) + (flat(i + dz) - flat(i)) * fz;
        }
        Fx8::from_array(out)
    }

    /// The stretches of a ray between `near` and `far` that run through
    /// blocks with something in them.
    pub fn spans(&self, o: V3, d: V3, near: f32, far: f32) -> Vec<(f32, f32)> {
        let side = self.h * SIDE as f32;
        let (o, d) = ((o - self.lo) / side, d / side);
        let mut out: Vec<(f32, f32)> = vec![];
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
                match out.last_mut() {
                    Some(l) if l.1 >= t => l.1 = end,
                    _ => out.push((t, end)),
                }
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
        let sum = |spans: &[(f32, f32)]| {
            let one = |s: &(f32, f32)| {
                let k = ((s.1 - s.0) / 0.01).ceil();
                let dt = (s.1 - s.0) / k;
                (0..k as usize).map(|i| l.sample(V3x8::splat(o + d * (s.0 + (i as f32 + 0.5) * dt))).lane(0) * dt).sum::<f32>()
            };
            spans.iter().map(one).sum::<f32>()
        };
        let (near, far) = (1.5, 18.0);
        let spans = l.spans(o, d, near, far);
        let (all, some) = (sum(&[(near, far)]), sum(&spans));
        assert!(all > 1.0 && (all / some - 1.0).abs() < 0.01, "{all} {some}");
        let long: f32 = spans.iter().map(|s| s.1 - s.0).sum();
        assert!(long < 0.8 * (far - near), "{long} of {}", far - near);
        assert!(l.spans(v3(-1.0, 2.0, 2.0), V3::X, 1.0, 17.0).is_empty());
    }
}
