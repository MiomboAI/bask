//! Quantities stored over space, in cubes about as large as the detail that is
//! asked for. Each value is worked out when it is first needed and then shared
//! by all threads. It may depend on nothing but its cell, so that it does not
//! matter who asks first.

use em_base::hash::combine64;
use em_base::{v3, V3};
use std::array::from_fn;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// A cube of a lattice with edges of `2^level` cm.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    level: i32,
    at: [i32; 3],
    /// What the lattice belongs to, a well mixed number; zero for space itself.
    owner: u64,
}

impl Cell {
    /// One of the cells around a point `p` of a surface with normal `n`, with
    /// edges of about `size`. Random numbers `u` pick it such that on average
    /// values are interpolated linearly along the surface; `u[2]` softens the
    /// step from one size to the next.
    pub fn around(p: V3, n: V3, size: f32, u: [f32; 3]) -> Cell {
        let level = (size.max(1e-4).log2() + 0.375 + u[2] * 0.25).floor();
        let k = (-level).exp2();
        let n = n.map(f32::abs);
        // Across the surface the nearest cell will do.
        let u = if n.x > n.y.max(n.z) {
            [0.5, u[0], u[1]]
        } else if n.y > n.z {
            [u[0], 0.5, u[1]]
        } else {
            [u[0], u[1], 0.5]
        };
        Cell { level: level as i32, at: from_fn(|a| (p[a] * k - 0.5 + u[a]).floor() as i32), owner: 0 }
    }

    /// One of the cells around a point `p` in the air, with edges of about
    /// `size`. Random numbers `u` pick it such that on average values are
    /// interpolated linearly; the last softens the step between sizes.
    pub fn within(p: V3, size: f32, u: [f32; 4]) -> Cell {
        let level = (size.max(1e-4).log2() + 0.375 + u[3] * 0.25).floor();
        let k = (-level).exp2();
        Cell { level: level as i32, at: from_fn(|a| (p[a] * k - 0.5 + u[a]).floor() as i32), owner: 0 }
    }

    /// The same cell in the lattice of something else.
    pub fn of(self, owner: u64) -> Cell {
        Cell { owner, ..self }
    }

    pub fn edge(&self) -> f32 {
        (self.level as f32).exp2()
    }

    pub fn center(&self) -> V3 {
        v3(self.at[0] as f32 + 0.5, self.at[1] as f32 + 0.5, self.at[2] as f32 + 0.5) * self.edge()
    }

    /// The cells `step` steps away along one or more of the axes, and how much
    /// each has to say in a smooth mean, where this one has 1.
    pub fn neighbours(self, step: i32) -> impl Iterator<Item = (Cell, f32)> {
        (0..27).filter(|k| *k != 13).map(move |k| {
            let off = [k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1];
            let share = off.iter().fold(1.0, |w, o| if *o == 0 { w } else { w * 0.5 });
            (Cell { at: from_fn(|a| self.at[a].wrapping_add(off[a] * step)), ..self }, share)
        })
    }

    /// The cell `2^n` times as large that this one is in.
    pub fn wider(self, n: i32) -> Cell {
        Cell { level: self.level + n, at: self.at.map(|a| a >> n), ..self }
    }

    /// The cells `2^n` times as large with this one between their centres, and
    /// the share of each in a value that is interpolated here.
    pub fn between(self, n: i32) -> impl Iterator<Item = (Cell, f32)> {
        let half = 1 << (n - 1);
        let from = self.at.map(|a| a.wrapping_sub(half));
        (0..8).map(move |k| {
            let up = [k & 1, k >> 1 & 1, k >> 2];
            let share = (0..3).fold(1.0, |w, a| {
                let part = ((from[a] & ((1 << n) - 1)) as f32 + 0.5) / (1 << n) as f32;
                w * if up[a] == 1 { part } else { 1.0 - part }
            });
            (Cell { level: self.level + n, at: from_fn(|a| (from[a] >> n) + up[a]), ..self }, share)
        })
    }

    /// Never zero, and even: the lowest bit is free.
    pub fn key(&self) -> u64 {
        let [x, y, z] = self.at.map(|v| v as u32 as u64);
        // The first half has to be mixed before the second meets it: small
        // numbers would cancel each other.
        combine64(combine64(self.owner, x << 32 | y), z << 32 | self.level as u32 as u64) << 1 | 1 << 63
    }
}

/// The axis that a normal `n` is closest to, and a well mixed number for it:
/// what faces another way has cells of its own.
pub fn side(n: V3) -> (V3, u64) {
    let a = n.map(f32::abs);
    let axis = if a.x > a.y.max(a.z) { V3::X } else if a.y > a.z { V3::Y } else { V3::Z };
    let side = axis * n.dot(axis).signum();
    (side, combine64(1, side.dot(v3(1.0, 2.0, 3.0)) as i64 as u64))
}

/// Places tried for a cell before its value is not kept.
const PROBES: usize = 8;

/// A table of `N` numbers per cell.
pub struct Cells<const N: usize> {
    entries: Vec<Entry<N>>,
}

/// Six numbers fill half a cache line.
#[repr(align(32))]
struct Entry<const N: usize> {
    /// Zero while free, the cell's key while somebody works on it, and one
    /// more than that when the value is there.
    key: AtomicU64,
    value: [AtomicU32; N],
}

impl<const N: usize> Default for Cells<N> {
    fn default() -> Self {
        Cells::new(1)
    }
}

impl<const N: usize> Cells<N> {
    /// Room for at least `count` cells.
    pub fn new(count: usize) -> Self {
        let entry = || Entry { key: AtomicU64::new(0), value: from_fn(|_| AtomicU32::new(0)) };
        Cells { entries: (0..count.next_power_of_two()).map(|_| entry()).collect() }
    }

    /// For how many cells there is room.
    pub fn room(&self) -> usize {
        self.entries.len()
    }

    /// The value of a cell if it has been worked out.
    #[inline(always)]
    pub fn peek(&self, c: Cell) -> Option<[f32; N]> {
        let (key, mask) = (c.key(), self.entries.len() - 1);
        let e = (0..PROBES).map(|k| &self.entries[((key >> 24) as usize + k) & mask]);
        let e = e.take_while(|e| e.key.load(Ordering::Relaxed) != 0).find(|e| e.key.load(Ordering::Acquire) == key | 1)?;
        Some(from_fn(|j| f32::from_bits(e.value[j].load(Ordering::Relaxed))))
    }

    /// The value of a cell, worked out by `make` if nobody has done so.
    #[inline(always)]
    pub fn get(&self, c: Cell, make: impl FnOnce(Cell) -> [f32; N]) -> [f32; N] {
        let (key, mask) = (c.key(), self.entries.len() - 1);
        for k in 0..PROBES {
            let e = &self.entries[((key >> 24) as usize + k) & mask];
            let seen = e.key.load(Ordering::Acquire);
            if seen == key | 1 {
                return from_fn(|j| f32::from_bits(e.value[j].load(Ordering::Relaxed)));
            }
            if seen == 0 && e.key.compare_exchange(0, key, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                let v = make(c);
                e.value.iter().zip(v).for_each(|(a, v)| a.store(v.to_bits(), Ordering::Relaxed));
                e.key.store(key | 1, Ordering::Release);
                return v;
            }
            if e.key.load(Ordering::Relaxed) & !1 == key {
                // Being worked out right now; the result will be the same.
                break;
            }
        }
        make(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, par};

    /// No two cells of a wide and a tall lattice share a key.
    #[test]
    fn keys_are_distinct() {
        let mut keys: Vec<u64> = vec![];
        for (a, b) in (-350..350).flat_map(|a| (-350..350).map(move |b| (a, b))) {
            keys.push(Cell { level: -4, at: [a, 1184, b], owner: 0 }.key());
            keys.push(Cell { level: -3, at: [b, a, 7], owner: 0 }.key());
        }
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n);
        assert!(keys.iter().all(|k| k & 1 == 0));
    }

    #[test]
    fn large_cells_interpolate_at_small_ones() {
        let f = |p: V3| 3.0 + p.x * 2.0 - p.y + p.z * 0.5;
        for at in [[0, 0, 0], [-1, 5, 7], [-9, -8, 3], [100, -101, 64]] {
            let c = Cell { level: -1, at, owner: 3 };
            let (share, value) = c.between(3).fold((0.0, 0.0), |(s, v), (b, w)| (s + w, v + w * f(b.center())));
            assert!((share - 1.0).abs() < 1e-6 && (value - f(c.center())).abs() < 1e-3, "{at:?}: {share} {value}");
            let off = (c.wider(3).center() - c.center()).map(f32::abs);
            assert!(c.wider(3).edge() == 4.0 && off.x.max(off.y).max(off.z) < 2.0, "{at:?} is not in {:?}", c.wider(3));
        }
    }

    /// Many threads fill a small table and always read what belongs to a cell;
    /// on average that interpolates along a surface.
    #[test]
    fn cells_interpolate_whoever_fills_them() {
        let table = Cells::<2>::new(300);
        let f = |p: V3| p.x * 2.0 + p.z * 0.5;
        let off = par::map(64, |t| {
            let mut r = Rng::new(t as u32 + 1);
            let p = v3(r.f() * 9.0, -r.f() * 5.0, r.f());
            let n = 4000;
            let sum: f32 = (0..n)
                .map(|_| {
                    let c = Cell::around(p, V3::Y, 1.4, from_fn(|_| r.f()));
                    let v = table.get(c, |c| [f(c.center()), c.edge()]);
                    assert_eq!(v, [f(c.center()), c.edge()]);
                    v[0]
                })
                .sum();
            sum / n as f32 - f(p)
        });
        assert!(off.iter().all(|e| e.abs() < 0.12), "{off:?}");
    }
}
