//! Mountain country as water and gravity leave it.
//!
//! Some places are lifted faster than others. Water runs down from
//! everywhere, gathers and cuts in the deeper the more of it there is (the
//! stream power law, solved downstream first: Braun and Willett 2013), and
//! what gets steeper than rock can stand comes down. That leaves plane faces
//! between sharp ridges, gullies that join on their way, and scree at the
//! foot. The piece is a square that goes on on its other side, so land made of
//! it has no end. Lengths count in mountains, heights in the highest of them.

use em_base::{hash, Fx8, Ix8, LANES};
use std::f32::consts::TAU;

/// Mountains along each side of the piece.
pub const SIDE: f32 = 4.0;
/// Points along each side of the first net, on which valleys find their way.
/// From one net to the next each mesh is divided in four.
const FIRST: usize = 128;
/// Steps of time taken on each net, and how long they are.
const STEPS: [usize; 5] = [70, 36, 20, 8, 4];
const STEP: f32 = 0.03;
/// How fast water cuts, against how fast the land rises.
const CUT: f32 = 8.0;
/// Slopes, as height over length: 1 is 21 degrees where mountains are 0.4
/// times as high as wide. Loose stones lie at the first, rock stands at up to
/// something between the other two.
const LOOSE: f32 = 1.6;
const ROCK: [f32; 2] = [2.2, 4.6];
/// Up to this height the foot of a wall may lie under what fell from it.
const APRON: [f32; 2] = [0.10, 0.42];
/// How far lines are bent at the end.
const BEND: f32 = 0.05;
/// How much stronger or weaker rock is from one point to the next.
const UNEVEN: f32 = 0.4;

/// Neighbours of a point.
const AROUND: [(isize, isize); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

/// A sum of waves that repeats with the piece: smooth, about 0, mostly within
/// 1. `per` is how many of them pass in the width of a mountain.
struct Swell(Vec<[f32; 4]>);

impl Swell {
    fn new(seed: u32, per: [f32; 2]) -> Swell {
        let mut r = hash::Rng::new(seed);
        let mut waves: Vec<[f32; 4]> = vec![];
        while waves.len() < 28 {
            let f = per[0] * (per[1] / per[0]).powf(r.f());
            let (s, c) = (r.f() * TAU).sin_cos();
            let (kx, kz) = ((f * c * SIDE).round(), (f * s * SIDE).round());
            if kx != 0.0 || kz != 0.0 {
                waves.push([kx * TAU / SIDE, kz * TAU / SIDE, r.f() * TAU, per[0] / f]);
            }
        }
        let all = waves.iter().map(|w| w[3] * w[3] * 0.5).sum::<f32>().sqrt() * 1.6;
        waves.iter_mut().for_each(|w| w[3] /= all);
        Swell(waves)
    }

    fn at(&self, x: f32, z: f32) -> f32 {
        self.0.iter().map(|w| w[3] * (x * w[0] + z * w[1] + w[2]).cos()).sum()
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// The land on one net while it is being worn.
struct Land {
    n: usize,
    h: Vec<f32>,
    /// How fast it rises. Where it does not, it stays: there the valleys end.
    lift: Vec<f32>,
    /// Slope at which rock comes down, and how high the scree reaches.
    stands: Vec<f32>,
    apron: Vec<f32>,
}

/// Values on a net twice as fine as that of `v`, `n` along each side.
fn halved(v: &[f32], n: usize) -> Vec<f32> {
    let m = 2 * n;
    let at = |x: usize, z: usize| v[(z % n) * n + x % n];
    let row = |z: usize| {
        let (a, b) = (z / 2, z.div_ceil(2));
        (0..m).map(|x| 0.25 * (at(x / 2, a) + at(x.div_ceil(2), a) + at(x / 2, b) + at(x.div_ceil(2), b))).collect::<Vec<_>>()
    };
    em_base::par::map(m, row).concat()
}

impl Land {
    fn new(n: usize) -> Land {
        let (mass, detail) = (Swell::new(11, [0.35, 0.8]), Swell::new(5, [0.8, 3.5]));
        let (hard, foot) = (Swell::new(23, [0.8, 5.0]), Swell::new(31, [1.0, 6.0]));
        let over = |f: &dyn Fn(f32, f32) -> f32| -> Vec<f32> {
            let at = |i: usize| i as f32 * SIDE / n as f32;
            (0..n * n).map(|i| f(at(i % n), at(i / n))).collect()
        };
        let between = |r: [f32; 2], k: f32| r[0] + (r[1] - r[0]) * smooth(-0.8, 0.8, k);
        let lift = over(&|x, z| {
            let m = mass.at(x, z) + 0.35 * detail.at(x, z);
            0.07 * smooth(-1.0, -0.8, m) + 1.3 * smooth(-0.35, 1.0, m)
        });
        Land {
            n,
            // Uneven from the start, or all water would run in straight lines.
            h: lift.iter().enumerate().map(|(i, l)| if *l > 0.0 { 0.03 * hash::unit(hash::mix32(i as u32)) } else { 0.0 }).collect(),
            lift,
            stands: over(&|x, z| between(ROCK, hard.at(x, z))),
            apron: over(&|x, z| between(APRON, foot.at(x, z))),
        }
    }

    /// The same land on a net twice as fine. Rock is of uneven strength on
    /// every scale, which leaves ribs, ledges and gullies in the faces.
    fn finer(&self) -> Land {
        let half = |v: &[f32]| halved(v, self.n);
        let mut stands = half(&self.stands);
        for (i, s) in stands.iter_mut().enumerate() {
            *s *= 1.0 + UNEVEN * (2.0 * hash::unit(hash::combine(i as u32, self.n as u32)) - 1.0);
        }
        Land { n: 2 * self.n, h: half(&self.h), lift: half(&self.lift), stands, apron: half(&self.apron) }
    }

    /// Its heights with all lines a little bent: on a square net valleys come
    /// to run in eight directions.
    fn bent(&self) -> Vec<f32> {
        let (n, cell) = (self.n, self.cell());
        let [over, down] = [41, 43].map(|seed| Swell::new(seed, [0.9, 2.2]));
        let row = |j: usize| {
            let at = |i: usize| {
                let (x, z) = (i as f32 * cell, j as f32 * cell);
                let (x, z) = (x + BEND * over.at(x, z), z + BEND * down.at(x, z));
                let (x, z) = ((x / cell).rem_euclid(n as f32), (z / cell).rem_euclid(n as f32));
                let (cx, cz) = (x as usize, z as usize);
                let h = |a: usize, b: usize| self.h[((cz + b) % n) * n + (cx + a) % n];
                let (fx, fz) = (x - cx as f32, z - cz as f32);
                (h(0, 0) * (1.0 - fx) + h(1, 0) * fx) * (1.0 - fz) + (h(0, 1) * (1.0 - fx) + h(1, 1) * fx) * fz
            };
            (0..n).map(at).collect::<Vec<_>>()
        };
        em_base::par::map(n, row).concat()
    }

    /// Does the land stay where it is there?
    fn rests(&self, i: usize) -> bool {
        self.lift[i] <= 0.0
    }

    fn cell(&self) -> f32 {
        SIDE / self.n as f32
    }

    fn beside(&self, i: usize, k: usize) -> usize {
        // The sides are powers of two long.
        let (last, (dx, dz)) = (self.n - 1, AROUND[k]);
        let (x, z) = ((i & last).wrapping_add_signed(dx), (i >> self.n.trailing_zeros()).wrapping_add_signed(dz));
        (z & last) << self.n.trailing_zeros() | (x & last)
    }

    /// Way from each of eight points to its neighbour `k`, a little longer or
    /// shorter each time: on a perfect net water would run in eight directions
    /// only.
    fn way(&self, i: Ix8, k: usize, time: u32) -> Fx8 {
        let r = hash::unit8(hash::combine8(i.shl::<3>() + Ix8::splat(k as i32), time));
        (r * 0.6 + 0.7) * (self.cell() * if k % 2 == 0 { 1.0 } else { 1.414 })
    }

    /// Fill what has no way out, and tell for every point where it drains to.
    fn flood(&mut self) -> Vec<u32> {
        const LEVELS: usize = 4096;
        let top = self.h.iter().fold(1e-6f32, |m, h| m.max(*h));
        let level = |h: f32| ((h / top * LEVELS as f32) as usize).min(LEVELS - 1);
        let mut to = vec![u32::MAX; self.h.len()];
        let mut wait: Vec<Vec<u32>> = vec![vec![]; LEVELS];
        for i in 0..self.h.len() {
            if self.rests(i) {
                to[i] = i as u32;
                wait[0].push(i as u32);
            }
        }
        for l in 0..LEVELS {
            let mut k = 0;
            while k < wait[l].len() {
                let i = wait[l][k] as usize;
                k += 1;
                for d in 0..8 {
                    let j = self.beside(i, d);
                    if to[j] == u32::MAX {
                        to[j] = i as u32;
                        self.h[j] = self.h[j].max(self.h[i]);
                        wait[level(self.h[j]).max(l)].push(j as u32);
                    }
                }
            }
            wait[l] = vec![];
        }
        to
    }

    /// The steepest way down from every point.
    fn drain(&self, time: u32) -> Vec<u32> {
        let (n, zero) = (self.n, Fx8::zero());
        let within = |v: Ix8| v & Ix8::splat(n as i32 - 1);
        let row = |z: usize| {
            // The rows before it, there and after it, each with what follows on either side.
            let near = [n - 1, 0, 1].map(|dz| {
                let row = &self.h[(z + dz) % n * n..][..n];
                [&row[n - 1..], row, &row[..1]].concat()
            });
            let mut to = vec![0; n];
            for x in (0..n).step_by(LANES) {
                let over = Ix8::from_array(std::array::from_fn(|l| (x + l) as i32));
                let i = Ix8::splat((z * n) as i32) + over;
                let here = Fx8::load(&near[1][x + 1..]);
                let (mut most, mut down) = (zero, i);
                for (k, (dx, dz)) in AROUND.into_iter().enumerate() {
                    let there = Fx8::load(&near[1_usize.wrapping_add_signed(dz)][(x + 1).wrapping_add_signed(dx)..]);
                    let fall = (here - there) / self.way(i, k, time);
                    // Of two that are as steep it is the later one.
                    let steeper = fall.gt(zero) & fall.ge(most);
                    let beside = within(Ix8::splat(z as i32 + dz as i32)) * Ix8::splat(n as i32) + within(over + Ix8::splat(dx as i32));
                    (most, down) = (steeper.select(fall, most), steeper.select_int(beside, down));
                }
                Fx8::load(&self.lift[z * n + x..]).le(zero).select_int(i, down).store(&mut to[x..]);
            }
            to
        };
        em_base::par::map(n, row).concat()
    }

    /// How high point `i` may be if the land is to fall by no more than `fall`
    /// from one point to the next, in whichever direction it falls.
    fn steepest(&self, i: usize, fall: f32) -> f32 {
        let a: [f32; 8] = std::array::from_fn(|k| self.h[self.beside(i, k)]);
        // Planes through the point, one straight beside it and one at the
        // corner next to that.
        let beside = Fx8::from_array([a[0], a[0], a[2], a[2], a[4], a[4], a[6], a[6]]);
        let corner = Fx8::from_array([a[1], a[7], a[3], a[1], a[5], a[3], a[7], a[5]]);
        let along = (beside - corner).clamp(0.0, fall * std::f32::consts::FRAC_1_SQRT_2);
        (beside.min(corner + along) + (Fx8::splat(fall * fall) - along * along).sqrt()).least()
    }

    /// Let water run along `to` for a while.
    fn wear(&mut self, to: &[u32], dt: f32) {
        let n = to.len();
        // Every point after the one it drains to.
        let mut first = vec![0u32; n + 1];
        for (i, &t) in to.iter().enumerate() {
            first[t as usize + 1] += (t as usize != i) as u32;
        }
        for i in 0..n {
            first[i + 1] += first[i];
        }
        let mut next = first.clone();
        let mut from = vec![0u32; first[n] as usize];
        let mut wait = vec![];
        for (i, &t) in to.iter().enumerate() {
            if t as usize == i {
                wait.push(i as u32);
            } else {
                from[next[t as usize] as usize] = i as u32;
                next[t as usize] += 1;
            }
        }
        // One valley after the other: what is near in the land is near in
        // memory too.
        let mut order: Vec<u32> = Vec::with_capacity(n);
        while let Some(i) = wait.pop() {
            order.push(i);
            wait.extend_from_slice(&from[first[i as usize] as usize..first[i as usize + 1] as usize]);
        }
        let cell = self.cell();
        let mut water = vec![cell * cell; n];
        for &i in order.iter().rev() {
            let t = to[i as usize];
            if t != i {
                water[t as usize] += water[i as usize];
            }
        }
        for &i in &order {
            let (i, t) = (i as usize, to[i as usize] as usize);
            if i == t {
                if !self.rests(i) {
                    // A hole fills up until water runs over its rim.
                    let rim = (0..8).map(|k| self.h[self.beside(i, k)]).fold(f32::INFINITY, f32::min);
                    self.h[i] = self.h[i].max(rim) + 0.01 * cell;
                }
                continue;
            }
            let (x, z) = ((i % self.n) as i32 - (t % self.n) as i32, (i / self.n) as i32 - (t / self.n) as i32);
            let way = if x == 0 || z == 0 { cell } else { cell * 1.414 };
            let f = CUT * dt * water[i].sqrt() / way;
            let low = self.h[t];
            let h = (self.h[i] + dt * self.lift[i] + f * low) / (1.0 + f);
            let most = LOOSE + (self.stands[i] - LOOSE) * smooth(-0.05, 0.05, low - self.apron[i]);
            // Never below what it drains to.
            self.h[i] = h.min(self.steepest(i, most * cell)).max(low + 0.01 * cell);
        }
    }
}

/// The finished land: how many points are along its sides, and their heights.
pub fn worn() -> (usize, Vec<f32>) {
    let mut land = Land::new(FIRST);
    let mut time = 0;
    for (k, steps) in STEPS.into_iter().enumerate() {
        if k > 0 {
            land = land.finer();
        }
        let mut to = land.flood();
        for _ in 0..steps {
            land.wear(&to, STEP);
            time += 1;
            to = land.drain(time);
        }
    }
    (land.n, land.bent())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eight points at a time find the way down that each of them finds by itself, also
    /// across the sides of the piece.
    #[test]
    fn water_runs_down_the_steepest_way() {
        let mut land = Land::new(16);
        // A terrace, where nothing is steeper than anything else.
        land.h[70..75].fill(0.5);
        land.h[86..91].fill(0.5);
        let mut kinds = [0; 3];
        for time in 1..4 {
            for (i, to) in land.drain(time).into_iter().enumerate() {
                let mut best = (0.0, i);
                for k in 0..8 {
                    let r = hash::unit(hash::combine(i as u32 * 8 + k as u32, time));
                    let way = land.cell() * if k % 2 == 0 { 1.0 } else { 1.414 } * (0.7 + 0.6 * r);
                    let fall = (land.h[i] - land.h[land.beside(i, k)]) / way;
                    if fall > 0.0 && fall >= best.0 {
                        best = (fall, land.beside(i, k));
                    }
                }
                let want = if land.rests(i) { i } else { best.1 };
                assert_eq!(to as usize, want, "from {i}");
                kinds[if land.rests(i) { 0 } else { 1 + (want != i) as usize }] += 1;
            }
        }
        assert!(kinds.iter().all(|k| *k > 5), "{kinds:?}");
    }
}
