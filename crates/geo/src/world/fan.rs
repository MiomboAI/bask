//! Rays from one point to a small part of a picture, looked up together.
//!
//! Boxes are passed by for all of them at once. And since all start in the same
//! place, three products with the direction of a ray tell where it meets a
//! triangle: what these take is worked out once for all rays.

use super::{Hit, Index, World};
use crate::bvh::{Ray, Wedge};
use em_base::simd::fetch;
use em_base::{Fx8, Ix8, Mx8, V3x8, Xf, V3};

/// What eight rays meet first.
#[derive(Copy, Clone)]
pub struct Met {
    pub t: Fx8,
    pub u: Fx8,
    pub v: Fx8,
    pub tri: Ix8,
    /// `Hit::NONE` where there is nothing.
    pub item: Ix8,
}

impl Met {
    fn nothing() -> Met {
        let zero = Fx8::zero();
        Met { t: Fx8::splat(f32::INFINITY), u: zero, v: zero, tri: Ix8::splat(0), item: Ix8::splat(Hit::NONE as i32) }
    }

    /// Where there is something.
    #[inline(always)]
    pub fn some(&self) -> Mx8 {
        self.t.lt(Fx8::splat(f32::INFINITY))
    }

    pub fn hits(&self) -> [Hit; 8] {
        let (t, u, v, tri, item) = (self.t.to_array(), self.u.to_array(), self.v.to_array(), self.tri.to_array(), self.item.to_array());
        std::array::from_fn(|l| Hit { t: t[l], u: u[l], v: v[l], tri: tri[l] as u32, item: item[l] as u32, steps: 0.0 })
    }

    #[inline(always)]
    fn put(&mut self, lanes: Mx8, t: Fx8, u: Fx8, v: Fx8, tri: u32, item: u32) {
        (self.t, self.u, self.v) = (lanes.select(t, self.t), lanes.select(u, self.u), lanes.select(v, self.v));
        self.tri = lanes.select_int(Ix8::splat(tri as i32), self.tri);
        self.item = lanes.select_int(Ix8::splat(item as i32), self.item);
    }
}

/// The items that rays side by side meet, or any ray between them.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Near {
    Nothing,
    One(u32),
    /// Perhaps more than one.
    Several,
}

/// Rays around the others, and what is met anywhere between them.
struct Rim {
    d: V3x8,
    /// How far they get ahead per cm.
    along: Fx8,
    met: Met,
    /// Items, and how far ahead of where the rays begin their first point is, at
    /// least.
    items: [(u32, f32); Rim::MOST],
    count: usize,
}

impl Rim {
    /// So many items are told apart.
    const MOST: usize = 6;

    fn new(d: V3x8, ahead: V3) -> Rim {
        Rim { d, along: d.dot(V3x8::splat(ahead)), met: Met::nothing(), items: [(0, 0.0); Rim::MOST], count: 0 }
    }

    /// Something of `item` lies there, not nearer than `least`.
    fn note(&mut self, item: u32, least: f32) {
        let known = self.items[..self.count.min(Rim::MOST)].iter_mut().find(|i| i.0 == item);
        match known {
            Some(i) => i.1 = i.1.min(least),
            None => {
                if self.count < Rim::MOST {
                    self.items[self.count] = (item, least);
                }
                self.count += 1;
            }
        }
    }

    /// What is seen by the rays around, by others that have met something `deep`
    /// ahead at most, and anywhere between them. What begins farther away than all
    /// of that is hidden.
    fn near(&self, deep: f32) -> Near {
        let deep = deep.max((self.met.t * self.along).most());
        let mut seen = self.items[..self.count.min(Rim::MOST)].iter().filter(|i| i.1 <= deep);
        match (seen.next(), seen.next()) {
            _ if self.count > Rim::MOST => Near::Several,
            (None, _) => Near::Nothing,
            (Some(i), None) => Near::One(i.0),
            _ => Near::Several,
        }
    }
}

impl World {
    /// Closest hits at shutter time `s` of rays from `o` in the directions `d` on
    /// those items that count; and what is seen anywhere between the rays `rim`
    /// around them, if there are any.
    pub fn fan<const N: usize>(&self, o: V3, d: &[V3x8; N], rim: Option<V3x8>, s: f32, counts: impl Fn(u32) -> bool) -> ([Met; N], Near) {
        let mut met = [Met::nothing(); N];
        let Some(w) = Wedge::new(o, d.iter().chain(&rim)) else {
            return (d.map(|d| self.one_by_one(o, d, s, &counts)), Near::Several);
        };
        let mut rim = rim.map(|d| Rim::new(d, w.ahead()));
        let along = d.map(|d| d.dot(V3x8::splat(w.ahead())));
        let mut far = f32::INFINITY;
        let mut item = |i: u32, far: &mut f32| {
            if !counts(i) {
                return;
            }
            let it = &self.items[i as usize];
            let (to, back, index) = (it.at(s), it.inv_at(s), it.shape.index());
            let (o, d, w) = (back.point(o), d.map(|d| turned(&back, d)), w.within(&to));
            let around = rim.as_ref().map(|r| turned(&back, r.d));
            index.bvh.walk_wedge(&w, far, |k| fetch(&index.tris[k as usize]), |k, far| {
                let [v0, e1, e2] = index.corners(k, s);
                let seen = w.meets(v0, e1, e2);
                if !seen.any() {
                    return;
                }
                let mut any = index.fan(k, [v0, e1, e2], seen, (o, &d), i, &mut met);
                if let (Some(rim), Some(d)) = (&mut rim, around) {
                    any |= index.fan(k, [v0, e1, e2], seen, (o, &[d]), i, std::array::from_mut(&mut rim.met));
                    let least = least([v0, e1, e2], seen, o, d, rim.along);
                    if least < f32::INFINITY {
                        rim.note(i, least);
                    }
                }
                if any {
                    *far = far.min(deepest(&met, &along).max(rim.as_ref().map_or(0.0, |r| (r.met.t * r.along).most())));
                }
            });
        };
        self.still.walk_wedge(&w, &mut far, self.soon(), &mut item);
        self.moving.walk_wedge(&w, &mut far, s, self.soon(), &mut item);
        (met, rim.map_or(Near::Several, |r| r.near(deepest(&met, &along))))
    }

    fn one_by_one(&self, o: V3, d: V3x8, s: f32, counts: &impl Fn(u32) -> bool) -> Met {
        let mut met = Met::nothing();
        for (l, d) in d.to_lanes().into_iter().enumerate() {
            let mut ray = Ray { o, d, tmin: 0.0, tmax: f32::INFINITY };
            let mut hit = self.hit(ray, s);
            while hit.item != Hit::NONE && !counts(hit.item) {
                ray.tmin = hit.t.next_up();
                hit = self.hit(ray, s);
            }
            if hit.item != Hit::NONE {
                met.put(Mx8::from_bits(1 << l), Fx8::splat(hit.t), Fx8::splat(hit.u), Fx8::splat(hit.v), hit.tri, hit.item);
            }
        }
        met
    }
}

/// How far ahead the last of what they have met is.
#[inline(always)]
fn deepest<const N: usize>(met: &[Met; N], along: &[Fx8; N]) -> f32 {
    met.iter().zip(along).fold(Fx8::zero(), |m, (h, a)| m.max(h.t * *a)).most()
}

/// How far ahead at least the first point of `some` triangles is, between the rays
/// `d` from `o`: on a plane that is where one of these crosses it, and if none does
/// there is no point.
#[inline(always)]
fn least([v0, e1, e2]: [V3x8; 3], some: Mx8, o: V3, d: V3x8, along: Fx8) -> f32 {
    let out = e2.cross(e1);
    let t = (v0 - V3x8::splat(o)).dot(out);
    some.each().fold(f32::INFINITY, |least, i| {
        let t = Fx8::splat(t.lane(i)) / d.dot(V3x8::splat(out.lane(i)));
        least.min(t.gt(Fx8::zero()).select(t * along, Fx8::splat(f32::INFINITY)).least() * 0.999)
    })
}

#[inline(always)]
fn turned(by: &Xf, d: V3x8) -> V3x8 {
    (V3x8::splat(by.x) * d.x).madd(V3x8::splat(by.y), d.y).madd(V3x8::splat(by.z), d.z)
}

impl Index {
    /// Some of the triangles in packet `k`, which belongs to `item`, against rays
    /// from `o` in the directions `d`. Has any of them met one?
    #[inline(always)]
    fn fan<const N: usize>(&self, k: u32, [v0, e1, e2]: [V3x8; 3], some: Mx8, (o, d): (V3, &[V3x8; N]), item: u32, met: &mut [Met; N]) -> bool {
        let from = V3x8::splat(o) - v0;
        let (out, u, v) = (e2.cross(e1), e2.cross(from), from.cross(e1));
        let t = e2.dot(v);
        let mut any = false;
        for i in some.each() {
            let [out, u, v] = [out, u, v].map(|v| V3x8::splat(v.lane(i)));
            let t = Fx8::splat(t.lane(i));
            for (d, h) in d.iter().zip(met.iter_mut()) {
                let per = d.dot(out).recip();
                let (u, v, t) = (d.dot(u) * per, d.dot(v) * per, t * per);
                // The same hair of tolerance as for single rays.
                let lo = Fx8::splat(-1e-6);
                let m = lo.le(u) & lo.le(v) & (u + v).le(Fx8::splat(1.000_001)) & Fx8::zero().lt(t) & t.lt(h.t);
                if m.any() {
                    h.put(m, t, u, v, self.tris[k as usize].id[i], item);
                    any = true;
                }
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::Near;
    use crate::{shapes, Hit, Placed, Ray, Shape, World};
    use em_base::{hash::Rng, v3, V3x8, Xf, V3};
    use std::sync::Arc;

    /// Things that stand, move, turn and swell, some behind others.
    fn world() -> World {
        let ball = shapes::sphere(1.0, 32);
        let mut swell = ball.clone();
        swell.motion = ball.p.iter().map(|&p| p * 0.5).collect();
        let shapes = [ball, swell, shapes::plane(30.0, 30.0)].map(|m| Arc::new(Shape::new(m)));
        let mut r = Rng::new(8);
        let mut items = vec![Placed::new(shapes[2].clone(), Xf::translate(V3::Y * -3.0), Xf::translate(V3::Y * -3.0))];
        for i in 0..60 {
            let at = Xf::translate(v3(r.range(-8.0, 8.0), r.range(-2.0, 6.0), r.range(-20.0, -4.0)));
            let turn = Xf::rotate(V3::Y, r.f() * 6.0) * Xf::rotate(V3::X, r.f()) * Xf::scale(v3(r.range(0.2, 1.0), r.range(0.2, 1.0), 0.7));
            let close = match i % 3 {
                0 => at * turn,
                1 => at * Xf::translate(v3(4.0, 1.0, 0.0)) * turn,
                _ => at * Xf::rotate(V3::Z, 1.0) * turn,
            };
            items.push(Placed::new(shapes[i % 2].clone(), at * turn, close));
        }
        World::new(items)
    }

    /// Together they meet what each meets by itself.
    #[test]
    fn a_fan_meets_what_its_rays_meet() {
        let (w, o) = (world(), v3(0.3, 1.0, 5.0));
        let (mut met, mut other, mut alone) = (0, 0, 0);
        for s in [0.0, 0.5, 0.9] {
            for tile in 0..40 * 24 {
                let at = |k: usize, l: usize| v3((tile % 40 * 8 + l) as f32 / 160.0 - 1.0, 0.6 - (tile / 40 * 8 + k) as f32 / 160.0, -1.0).norm();
                let d: [V3x8; 8] = std::array::from_fn(|k| V3x8::from_lanes(|l| at(k, l)));
                let counts = |i: u32| i % 7 != 3;
                let rim = V3x8::from_lanes(|l| at([0, 0, 8, 8][l % 4], [0, 8, 0, 8][l % 4]));
                let (all, near) = w.fan(o, &d, Some(rim), s, counts);
                alone += (near != Near::Several) as u32;
                for (k, m) in all.iter().enumerate() {
                    for (l, h) in m.hits().iter().enumerate() {
                        let mut ray = Ray { o, d: at(k, l), tmin: 0.0, tmax: f32::INFINITY };
                        let mut one = w.hit(ray, s);
                        while one.item != Hit::NONE && !counts(one.item) {
                            ray.tmin = one.t.next_up();
                            one = w.hit(ray, s);
                        }
                        assert!(one.item == Hit::NONE || near == Near::One(one.item) || near == Near::Several);
                        let same = h.item == one.item && (h.item == Hit::NONE || (h.t / one.t - 1.0).abs() < 1e-4);
                        met += (h.item != Hit::NONE) as u32;
                        other += !same as u32;
                    }
                }
            }
        }
        // Those that graze an edge may see it differently.
        assert!(met > 80_000 && other < 5 && alone > 300, "{met} {other} {alone}");
    }

    /// So do rays that go all ways.
    #[test]
    fn rays_all_around_are_looked_up_as_well() {
        let (w, o) = (world(), v3(0.0, 0.0, -9.0));
        let mut r = Rng::new(3);
        let ways: Vec<V3> = (0..32).map(|_| v3(r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0)).norm()).collect();
        let d: [V3x8; 4] = std::array::from_fn(|k| V3x8::from_lanes(|l| ways[k * 8 + l]));
        for (m, d) in w.fan(o, &d, None, 0.5, |_| true).0.iter().zip(&d) {
            for (l, h) in m.hits().iter().enumerate() {
                let one = w.hit(Ray { o, d: d.lane(l), tmin: 0.0, tmax: f32::INFINITY }, 0.5);
                assert!(h.item == one.item && h.t == one.t);
            }
        }
    }
}
