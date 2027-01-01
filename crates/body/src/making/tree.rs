//! The faces of a form in boxes, to find those that are near each other, or on a line.
//!
//! Eight faces after the other are put into a box, eight of these into a larger one, and so on,
//! and each box knows which ways the faces in it look and which solids they are of. Two boxes
//! that are far apart, or in which no face looks at one in the other, are done with at once.

use super::form::Form;
use crate::wide::{cross, dot, sub, wide, W3};
use em_base::simd::{Fx8, Mx8};
use std::array::from_fn;

/// Normals of faces that are all but level with each other add up to no more than this along
/// any axis.
const LEVEL: f32 = 0.211;

/// A box around faces, from where to where the normals of these go, and the first and the last of
/// the solids that they are of.
#[derive(Copy, Clone)]
struct Around {
    lo: [f32; 3],
    hi: [f32; 3],
    least: [f32; 3],
    most: [f32; 3],
    solids: [f32; 2],
}

/// Eight of those.
#[derive(Copy, Clone)]
pub struct Boxes {
    lo: [Fx8; 3],
    hi: [Fx8; 3],
    least: [Fx8; 3],
    most: [Fx8; 3],
    solids: [Fx8; 2],
}

impl Boxes {
    /// Those of so many faces, or boxes, by what `one` says of each.
    fn of(count: usize, one: impl Fn(usize) -> Around) -> Boxes {
        // Where there is none the box is around nothing.
        let (none, all) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        let own: [Around; 8] = from_fn(|i| if i < count { one(i) } else { Around { lo: none, hi: all, least: none, most: all, solids: [none[0], all[0]] } });
        let part = |of: &dyn Fn(&Around) -> f32| Fx8::from_array(from_fn(|i| of(&own[i])));
        Boxes { lo: from_fn(|k| part(&|a| a.lo[k])), hi: from_fn(|k| part(&|a| a.hi[k])), least: from_fn(|k| part(&|a| a.least[k])), most: from_fn(|k| part(&|a| a.most[k])), solids: from_fn(|k| part(&|a| a.solids[k])) }
    }

    /// What is around all of them.
    fn around(&self) -> Around {
        Around { lo: self.lo.map(Fx8::least), hi: self.hi.map(Fx8::most), least: self.least.map(Fx8::least), most: self.most.map(Fx8::most), solids: [self.solids[0].least(), self.solids[1].most()] }
    }

    /// The same one eight times.
    fn one(&self, i: usize) -> Boxes {
        let all = |c: Fx8| Fx8::splat(c.lane(i));
        Boxes { lo: self.lo.map(all), hi: self.hi.map(all), least: self.least.map(all), most: self.most.map(all), solids: self.solids.map(all) }
    }

    /// Which hold faces of more than one solid together.
    pub fn differ(&self, o: &Boxes) -> Mx8 {
        self.solids[0].min(o.solids[0]).lt(self.solids[1].max(o.solids[1]))
    }

    /// Which come as near to each other along each axis as this.
    fn beside(&self, o: &Boxes, near: f32) -> [Mx8; 3] {
        let near = Fx8::splat(near);
        from_fn(|k| self.lo[k].le(o.hi[k] + near) & o.lo[k].le(self.hi[k] + near))
    }

    /// And along all of them.
    pub fn meet(&self, o: &Boxes, near: f32) -> Mx8 {
        let [x, y, z] = self.beside(o, near);
        x & y & z
    }

    /// Which may hold faces that are all but level with each other, back to back or face to face.
    pub fn level(&self, o: &Boxes) -> Mx8 {
        (0..3).fold(Mx8::splat(true), |all, k| all & (self.least[k] + o.least[k]).le(Fx8::splat(LEVEL)) & (self.most[k] + o.most[k]).ge(Fx8::splat(-LEVEL)))
    }

    /// And faces of which each looks at least a little against the other.
    pub fn against(&self, o: &Boxes) -> Mx8 {
        let least = (0..3).fold(Fx8::zero(), |sum, k| {
            let [a, b, c, d] = [self.least[k] * o.least[k], self.least[k] * o.most[k], self.most[k] * o.least[k], self.most[k] * o.most[k]];
            sum + a.min(b).min(c.min(d))
        });
        least.lt(Fx8::splat(-1e-5))
    }

    /// Which may hold two faces one over the other along an axis with something between them, no
    /// more than so much of matter, and of air.
    pub fn over(&self, o: &Boxes, near: f32, [matter, air]: [f32; 2]) -> Mx8 {
        let (over, zero) = (self.beside(o, near), Fx8::zero());
        let mut any = Mx8::splat(false);
        for k in 0..3 {
            let mut here = Mx8::splat(false);
            for (below, above) in [(self, o), (o, self)] {
                let apart = above.lo[k] - below.hi[k];
                let matter = below.least[k].lt(zero) & above.most[k].gt(zero) & apart.le(Fx8::splat(matter));
                let air = below.most[k].gt(zero) & above.least[k].lt(zero) & apart.le(Fx8::splat(air));
                here |= (matter | air) & (above.hi[k] - below.lo[k]).gt(Fx8::splat(0.5 * near));
            }
            any |= here & over[(k + 1) % 3] & over[(k + 2) % 3];
        }
        any
    }
}

/// The faces of a form in boxes.
pub struct Tree<'a> {
    pub form: &'a Form,
    /// The triangles in the order in which they are in the boxes, and these from the smallest up
    /// to that around all.
    order: Vec<u32>,
    levels: Vec<Vec<Boxes>>,
}

impl Tree<'_> {
    pub fn of(form: &Form) -> Tree<'_> {
        let order = order(form);
        let face = |t: u32| {
            let p = form.body.tri[t as usize].map(|i| form.body.p[i as usize]);
            let look = form.looks[t as usize].map(|c| c as f32);
            let solid = form.solid[t as usize] as f32;
            Around { lo: from_fn(|k| p[0][k].min(p[1][k]).min(p[2][k])), hi: from_fn(|k| p[0][k].max(p[1][k]).max(p[2][k])), least: look, most: look, solids: [solid; 2] }
        };
        let mut levels: Vec<Vec<Boxes>> = vec![order.chunks(8).map(|own| Boxes::of(own.len(), |i| face(own[i]))).collect()];
        while let Some(last) = levels.last().filter(|l| l.len() > 1) {
            let next = last.chunks(8).map(|own| Boxes::of(own.len(), |i| own[i].around())).collect();
            levels.push(next);
        }
        Tree { form, order, levels }
    }

    /// Go to all pairs of faces, but not into boxes that `may` not hold any: it tells which of
    /// eight may, seen from one.
    pub fn walk<S>(&self, state: &mut S, mut may: impl FnMut(&S, &Boxes, &Boxes) -> Mx8, mut each: impl FnMut(&mut S, [u32; 2])) {
        let mut next = vec![(self.levels.len() - 1, 0, 0)];
        while let Some((level, a, b)) = next.pop() {
            let (these, those) = (&self.levels[level][a], &self.levels[level][b]);
            // First which of these may be close to any of those.
            let any = self.levels.get(level + 1).map_or(Mx8::splat(true), |up| may(state, &up[b / 8].one(b % 8), these));
            for i in any.each().filter(|i| *i < self.count(level, a)) {
                // Each two are looked at once.
                let which = may(state, &these.one(i), those).each().filter(|j| a != b || i <= *j);
                if level > 0 {
                    next.extend(which.map(|j| (level - 1, 8 * a + i, 8 * b + j)));
                } else {
                    which.filter(|j| a != b || i != *j).for_each(|j| each(state, [self.order[8 * a + i], self.order[8 * b + j]]));
                }
            }
        }
    }

    /// How many of the eight there are.
    fn count(&self, level: usize, a: usize) -> usize {
        (if level > 0 { self.levels[level - 1].len() } else { self.order.len() } - 8 * a).min(8)
    }

    /// All faces that a ray meets, with how far away each is.
    pub fn along(&self, from: W3, way: W3) -> Vec<(f64, u32)> {
        let [o, d] = [from, way].map(|v| v.map(|c| c as f32));
        let mut found = vec![];
        let mut next = vec![(self.levels.len() - 1, 0)];
        while let Some((level, a)) = next.pop() {
            let own = &self.levels[level][a];
            let (mut lo, mut hi) = (Fx8::zero(), Fx8::splat(f32::INFINITY));
            for k in 0..3 {
                let near = self.form.touch as f32;
                let [x, y] = [own.lo[k] - Fx8::splat(o[k] + near), own.hi[k] - Fx8::splat(o[k] - near)];
                if d[k].abs() > 1e-9 {
                    let [x, y] = [x, y].map(|c| c * Fx8::splat(1.0 / d[k]));
                    (lo, hi) = (lo.max(x.min(y)), hi.min(x.max(y)));
                } else {
                    let within = x.le(Fx8::zero()) & y.ge(Fx8::zero());
                    hi = within.select(hi, Fx8::splat(f32::NEG_INFINITY));
                }
            }
            for i in lo.le(hi * 1.000_01 + Fx8::splat(1e-6)).each().filter(|i| *i < self.count(level, a)) {
                if level > 0 {
                    next.push((level - 1, 8 * a + i));
                } else {
                    let t = self.order[8 * a + i];
                    let corners = self.form.body.tri[t as usize].map(|i| wide(self.form.body.p[i as usize]));
                    found.extend(met(corners, from, way).map(|far| (far, t)));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }
}

/// How far away a ray meets a triangle, if it does.
fn met([a, b, c]: [W3; 3], from: W3, way: W3) -> Option<f64> {
    let [a, b, c] = [a, b, c].map(|p| sub(p, from));
    let sides = [(b, c), (c, a), (a, b)].map(|(x, y)| dot(way, cross(x, y)));
    let all: f64 = sides.iter().sum();
    let one_side = sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0);
    let far = (0..3).map(|k| sides[k] / all * dot([a, b, c][k], way)).sum::<f64>() / dot(way, way);
    (one_side && all != 0.0 && far >= 0.0).then_some(far)
}

/// The triangles of a form, one after the other: first those that look about the same way, and
/// among them those that are near each other.
fn order(form: &Form) -> Vec<u32> {
    let size: W3 = form.size().map(|s| 1023.0 / s.max(1e-30));
    let key = |(t, look): (usize, &W3)| {
        let most = (0..3).fold(0, |m, k| if look[k].abs() > look[m].abs() { k } else { m });
        let side = 2 * most as u64 + u64::from(look[most] < 0.0);
        let p = form.body.tri[t].map(|i| wide(form.body.p[i as usize]));
        let place = (0..3).fold(0, |all, k| {
            let middle = (p[0][k] + p[1][k] + p[2][k]) / 3.0 - form.lo[k];
            all | apart(((middle * size[k]) as u64).min(1023)) << k
        });
        (side << 30 | place) << 31 | t as u64
    };
    let mut order: Vec<u64> = form.looks.iter().enumerate().map(key).collect();
    order.sort_unstable();
    order.into_iter().map(|o| (o & 0x7fff_ffff) as u32).collect()
}

/// The lowest ten bits, with two more between each of them and the next.
fn apart(c: u64) -> u64 {
    let c = (c | c << 16) & 0x0300_00ff;
    let c = (c | c << 8) & 0x0300_f00f;
    let c = (c | c << 4) & 0x030c_30c3;
    (c | c << 2) & 0x0924_9249
}
