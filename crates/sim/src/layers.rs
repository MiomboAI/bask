//! Keeps the layers of a folded cloth apart: points come no closer to each
//! other than a fold would let them.

use crate::points::Points;
use em_base::{Fx8, V3x8, V3};

/// Least distance between points of different layers, in steps of the net.
/// Any less and a point could slip through between four others.
const APART: f32 = 0.85;
/// Pairs are looked for within this much more: nobody knows exactly how they
/// will move.
const MARGIN: f32 = 0.45;
/// Friction between layers: share of the sliding that is stopped.
const RUB: f32 = 0.3;

/// Eight by eight points.
#[derive(Clone)]
struct Patch {
    /// How it moves on average, and all that its points reach before the next
    /// look, seen from something that moves like that.
    moves: V3,
    lo: V3,
    hi: V3,
    /// The way it faces on average, and the greatest angle off that.
    face: V3,
    bends: f32,
}

#[derive(Clone)]
pub struct Layers {
    /// Patches across and down.
    n: [usize; 2],
    h: f32,
    patches: Vec<Patch>,
    /// The boxes of the patches, low and then high along x, y and z, and how
    /// they move.
    boxes: [Vec<f32>; 9],
    pairs: Vec<(u32, u32)>,
}

impl Layers {
    pub fn new(n: [usize; 2], h: f32) -> Layers {
        Layers { n: n.map(|n| n / 8), h, patches: vec![], boxes: Default::default(), pairs: vec![] }
    }

    /// The points of a patch, by rows of eight.
    fn rows(&self, patch: usize) -> impl Iterator<Item = usize> + Clone + use<> {
        let across = self.n[0] * 8;
        let first = patch / self.n[0] * 8 * across + patch % self.n[0] * 8;
        (0..8).map(move |row| first + row * across)
    }

    /// Find the points that may meet within `time` as they move at `v`;
    /// `face` tells which way the cloth faces.
    pub fn look(&mut self, p: &Points, v: &Points, face: &Points, time: f32) {
        let reach = (APART + MARGIN) * self.h;
        let count = self.n[0] * self.n[1];
        self.patches.clear();
        for patch in 0..count {
            self.patches.push(Patch::new(self.rows(patch), p, v, face, time, 0.5 * reach));
        }
        for (k, b) in self.boxes.iter_mut().enumerate() {
            b.clear();
            b.extend(self.patches.iter().map(|q| [q.lo, q.hi, q.moves][k / 3][k % 3]));
            // Those that fill up the last eight are nowhere.
            b.resize(count.next_multiple_of(8), [f32::INFINITY, f32::NEG_INFINITY, 0.0][k / 3]);
        }
        let mut pairs = std::mem::take(&mut self.pairs);
        pairs.clear();
        for a in 0..count {
            let own = &self.patches[a];
            for some in (a / 8 * 8..count).step_by(8) {
                let side = |k: usize| Fx8::load(&self.boxes[k][some..some + 8]);
                let meets = |k: usize| {
                    let goes = (side(k + 6) - own.moves[k]) * time;
                    let (lo, hi) = (side(k) + goes.min(Fx8::zero()), side(k + 3) + goes.max(Fx8::zero()));
                    lo.le(Fx8::splat(own.hi[k])) & Fx8::splat(own.lo[k]).le(hi)
                };
                let mut hits = (meets(0) & meets(1) & meets(2)).bits();
                while hits != 0 {
                    let b = some + hits.trailing_zeros() as usize;
                    hits &= hits - 1;
                    if b >= a && !self.calm(a, b) {
                        self.compare([a, b], p, v, time, reach, &mut pairs);
                    }
                }
            }
        }
        self.pairs = pairs;
    }

    fn next_to(&self, a: usize, b: usize) -> bool {
        let n = self.n[0];
        (a % n).abs_diff(b % n) <= 1 && (a / n).abs_diff(b / n) <= 1
    }

    /// Cloth cannot touch itself where it faces one way all over (Volino and
    /// Magnenat-Thalmann 1994).
    fn calm(&self, a: usize, b: usize) -> bool {
        let (p, q) = (&self.patches[a], &self.patches[b]);
        self.next_to(a, b) && p.bends + q.bends + p.face.dot(q.face).clamp(-1.0, 1.0).acos() < 1.4
    }

    /// Note the points of two patches that come close to each other.
    fn compare(&self, [a, b]: [usize; 2], p: &Points, v: &Points, time: f32, reach: f32, pairs: &mut Vec<(u32, u32)>) {
        let (across, near) = (self.n[0] * 8, self.next_to(a, b));
        // Only the points that come near the other's box, as that one sees it;
        // half of the reach is part of the box.
        let (q, more) = (&self.patches[b], 0.5 * reach);
        let comes = |row: usize| {
            let from = p.load(row);
            let to = from.madd(v.load(row) - V3x8::splat(q.moves), Fx8::splat(time));
            let (lo, hi) = (from.min(to), from.max(to));
            let within = |lo: Fx8, hi: Fx8, k: usize| lo.le(Fx8::splat(q.hi[k] + more)) & Fx8::splat(q.lo[k] - more).le(hi);
            (within(lo.x, hi.x, 0) & within(lo.y, hi.y, 1) & within(lo.z, hi.z, 2)).bits()
        };
        let own = self.rows(a).flat_map(|row| {
            let some = comes(row);
            (0..8).filter(move |l| some >> l & 1 != 0).map(move |l| row + l)
        });
        for i in own {
            let (pi, vi) = (V3x8::splat(p.get(i)), V3x8::splat(v.get(i)));
            for row in self.rows(b) {
                let (d, u) = (p.load(row) - pi, v.load(row) - vi);
                // When they are closest, if that is within the time.
                let when = (-d.dot(u) / u.len2().max(Fx8::splat(1e-6))).max(Fx8::zero()).min(Fx8::splat(time));
                let mut hits = d.madd(u, when).len2().lt(Fx8::splat(reach * reach)).bits();
                while hits != 0 {
                    let j = row + hits.trailing_zeros() as usize;
                    hits &= hits - 1;
                    // Not so close in the cloth that they are always near.
                    let far = !near || (i % across).abs_diff(j % across) > 2 || (i / across).abs_diff(j / across) > 2;
                    if far && (a != b || j > i) {
                        pairs.push((i as u32, j as u32));
                    }
                }
            }
        }
    }

    /// Push apart what has come too close. Where points `was` moves along, so
    /// that nothing bounces, and sliding is braked.
    pub fn part(&self, p: &mut Points, was: &mut Points, w: &[f32]) {
        let apart = APART * self.h;
        for &(i, j) in &self.pairs {
            let (i, j) = (i as usize, j as usize);
            let (pi, pj, ti, tj) = (p.get(i), p.get(j), was.get(i), was.get(j));
            let d = pj - pi;
            let len = d.len();
            let both = w[i] + w[j];
            if len >= apart || len < 1e-6 || both == 0.0 {
                continue;
            }
            let n = d / len;
            let (a, b) = (w[i] / both, w[j] / both);
            let push = n * (apart - len);
            // How they move against each other, less what brings them apart.
            let way = (pj - tj) - (pi - ti);
            let brake = way * RUB + n * (way.dot(n).min(0.0) * (1.0 - RUB));
            p.set(i, pi - push * a);
            p.set(j, pj + push * b);
            was.set(i, ti - (push + brake) * a);
            was.set(j, tj + (push + brake) * b);
        }
    }
}

impl Patch {
    fn new(rows: impl Iterator<Item = usize> + Clone, p: &Points, v: &Points, face: &Points, time: f32, room: f32) -> Patch {
        let all = |v: V3x8, f: fn(V3, V3) -> V3| (1..8).fold(v.lane(0), |a, l| f(a, v.lane(l)));
        let mean = |of: &Points| all(rows.clone().fold(V3x8::zero(), |a, row| a + of.load(row)), |a, b| a + b) / 64.0;
        let (moves, mean) = (mean(v), mean(face).norm());
        let (mut lo, mut hi) = (V3x8::splat(V3::splat(f32::INFINITY)), V3x8::splat(V3::splat(f32::NEG_INFINITY)));
        for row in rows.clone() {
            let from = p.load(row);
            let to = from.madd(v.load(row) - V3x8::splat(moves), Fx8::splat(time));
            (lo, hi) = (lo.min(from.min(to)), hi.max(from.max(to)));
        }
        let least = rows.fold(Fx8::one(), |a, row| a.min(face.load(row).dot(V3x8::splat(mean))));
        let least = (0..8).fold(1.0f32, |a, l| a.min(least.lane(l)));
        let room = V3::splat(room);
        Patch { moves, lo: all(lo, V3::min) - room, hi: all(hi, V3::max) + room, face: mean, bends: least.max(-1.0).acos() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    #[test]
    fn every_pair_that_comes_close_is_found() {
        // A strip folded to and fro in layers that come at each other.
        let (n, h, time) = ([16, 64], 0.5, 0.02);
        let (mut p, mut v, mut face) = (vec![], vec![], vec![]);
        for k in 0..n[0] * n[1] {
            let (i, j) = (k % n[0], k / n[0]);
            let (fold, along) = (j / 16, (j % 16) as f32);
            let up = fold % 2 == 0;
            let x = if up { along } else { 15.0 - along };
            let odd = ((k * 7919 % 101) as f32 / 101.0 - 0.5) * 0.3;
            p.push(v3(i as f32 + odd, fold as f32 * 1.6 + odd, x - odd) * h);
            v.push(v3(300.0, if up { 20.0 } else { -20.0 } + 9.0 * odd, 40.0 * odd));
            face.push(if up { V3::Y } else { -V3::Y });
        }
        let reach = (APART + MARGIN) * h;
        let close = |i: usize, j: usize| {
            let (d, u) = (p[j] - p[i], v[j] - v[i]);
            (d + u * (-d.dot(u) / u.len2().max(1e-6)).clamp(0.0, time)).len() < reach
        };
        let far = |i: usize, j: usize| (i % n[0]).abs_diff(j % n[0]) > 2 || (i / n[0]).abs_diff(j / n[0]) > 2;
        // Patches are eight points wide, so layers never share one here.
        let layer = |i: usize| i / n[0] / 16;
        let mut all = vec![];
        for i in 0..p.len() {
            all.extend((i + 1..p.len()).filter(|&j| layer(i) != layer(j) && far(i, j) && close(i, j)).map(|j| (i as u32, j as u32)));
        }
        let mut layers = Layers::new(n, h);
        layers.look(&Points::new(&p), &Points::new(&v), &Points::new(&face), time);
        let mut found: Vec<_> = layers.pairs.iter().copied().filter(|&(i, j)| layer(i as usize) != layer(j as usize)).collect();
        found.sort();
        assert!(all.len() > 1000, "{}", all.len());
        let lost: Vec<_> = all.iter().filter(|a| !found.contains(a)).take(5).collect();
        assert!(found == all, "{} of {}, such as {lost:?}", found.len(), all.len());
    }
}
