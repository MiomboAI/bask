//! What a ray surely comes by in a tree, without going through it.
//!
//! A tree leads a ray to a leaf if it enters all the boxes on the way there before it ends.
//! Each of these has that of the leaf in it. So it is enough to look at that one alone, by the
//! very arithmetic of a tree.

use super::{Ray, Rays, Slabs};
use em_base::{Fx8, Mx8, V3x8};

impl Rays {
    /// The same ray in every lane.
    pub fn all(r: &Ray) -> Rays {
        Rays { o: V3x8::splat(r.o), d: V3x8::splat(r.d), tmin: Fx8::splat(r.tmin), tmax: Fx8::splat(r.tmax) }
    }

    /// One over their directions, as trees have it.
    #[inline(always)]
    fn inverse(&self) -> V3x8 {
        let one = |d: Fx8| {
            let tiny = Fx8::splat(1e-12);
            d.abs().lt(tiny).select(tiny.copysign(d), d).recip()
        };
        V3x8::new(one(self.d.x), one(self.d.y), one(self.d.z))
    }

    /// Lanes whose rays enter a box, each its own, before they end, and where: a tree tells the
    /// very same. They also enter every box that has this one in it, and no later.
    #[inline(always)]
    pub fn enter(&self, [lo, hi]: [V3x8; 2]) -> (Mx8, Fx8) {
        let inv = self.inverse();
        // The side that a ray meets first, and the one across.
        let in_order = |inv: Fx8, lo: Fx8, hi: Fx8| {
            let back = inv.lt(Fx8::zero());
            [back.select(hi, lo), back.select(lo, hi)]
        };
        let sides = [in_order(inv.x, lo.x, hi.x), in_order(inv.y, lo.y, hi.y), in_order(inv.z, lo.z, hi.z)];
        let slabs = Slabs { o: self.o * inv, inv, near: [0, 2, 4], tmin: self.tmin };
        let (hit, near) = slabs.cross(|k| sides[k / 2][k % 2], self.tmax);
        (Mx8::from_bits(hit), near)
    }

    /// Lanes whose rays do so even if every side is off by up to a `hair` along its axis.
    #[inline(always)]
    pub fn surely_enter(&self, [lo, hi]: [V3x8; 2], hair: V3x8) -> Mx8 {
        let inv = self.inverse();
        let (a, b, off) = ((lo - self.o) * inv, (hi - self.o) * inv, inv.abs() * hair);
        let (from, to) = (a.min(b) + off, a.max(b) - off);
        let (from, to) = ([from.x, from.y, from.z], [to.x, to.y, to.z]);
        // Two sides across the same axis are in the right order wherever they are.
        let leaves_last = |i: usize| self.tmin.max(from[(i + 1) % 3]).max(from[(i + 2) % 3]).le(to[i]);
        (0..3).fold(self.lanes(), |sure, i| sure & from[i].le(self.tmax) & leaves_last(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bvh::Bvh8;
    use em_base::{hash::Rng, v3, Aabb, LANES, V3};

    /// Rays at boxes, of which many are flat. Many run right along a side, and half of them
    /// end where they get to.
    fn close_calls() -> Vec<(Ray, Aabb)> {
        let mut rng = Rng::new(3);
        let mut any = |by: f32| v3(rng.range(-by, by), rng.range(-by, by), rng.range(-by, by));
        let one = |k: usize| {
            let (lo, mut size) = (any(5.0), any(3.0).map(f32::abs));
            if k % 3 == 0 {
                size[k % 9 / 3] = 0.0;
            }
            let b = Aabb::new(lo, lo + size);
            let mut to = b.center() + any(0.6) * size;
            if k % 4 == 0 {
                to[k % 12 / 4] = b.hi[k % 12 / 4];
            }
            let o = if k % 5 == 0 { to + [V3::X, V3::Y, V3::Z][k % 15 / 5] * 7.0 } else { any(20.0) };
            // A zero may well be a negative one.
            let d = (to - o).norm().map(|d| if d == 0.0 && k % 2 == 0 { -0.0 } else { d });
            (Ray { o, d, tmin: 0.0, tmax: (to - o).len() + (k % 2) as f32 }, b)
        };
        (0..4000).map(one).collect()
    }

    fn boxes(b: impl Fn(usize) -> Aabb) -> [V3x8; 2] {
        [V3x8::from_lanes(|l| b(l).lo), V3x8::from_lanes(|l| b(l).hi)]
    }

    #[test]
    fn a_ray_enters_what_a_tree_says_it_does() {
        let mut entered = 0;
        for eight in close_calls().chunks(LANES) {
            let of = |f: &dyn Fn(&Ray) -> f32| Fx8::from_array(std::array::from_fn(|l| f(&eight[l].0)));
            let [o, d] = [V3x8::from_lanes(|l| eight[l].0.o), V3x8::from_lanes(|l| eight[l].0.d)];
            let rays = Rays { o, d, tmin: of(&|r| r.tmin), tmax: of(&|r| r.tmax) };
            let (own, larger) = (rays.enter(boxes(|l| eight[l].1)), rays.enter(boxes(|l| Aabb::new(eight[l].1.lo, eight[l].1.hi + v3(0.0, 0.3, 1e-6)))));
            for (l, (r, b)) in eight.iter().enumerate() {
                let mut comes = false;
                Bvh8::by_place(&[*b]).walk(&mut r.clone(), |_| (), |_, _| comes = true);
                assert_eq!(own.0.has(l), comes, "{r:?} {b:?}");
                if comes {
                    entered += 1;
                    assert!(larger.0.has(l) && larger.1.lane(l) <= own.1.lane(l), "a larger one is entered too: {r:?} {b:?}");
                }
            }
        }
        assert!((1000..3500).contains(&entered), "{entered}");
    }

    #[test]
    fn a_ray_is_sure_of_a_box_wherever_its_sides_are() {
        let hair = v3(1e-3, 2e-3, 5e-4);
        let sure = |r: &Ray, b: &Aabb, hair: V3| Rays::all(r).surely_enter(boxes(|_| *b), V3x8::splat(hair)).has(0);
        let mut rng = Rng::new(8);
        let (mut count, mut flat) = (0, 0);
        for (r, b) in close_calls().into_iter().filter(|(r, b)| sure(r, b, hair)) {
            count += 1;
            flat += (0..3).any(|k| b.size()[k] == 0.0) as u32;
            let mut off = || v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)) * hair * 0.99;
            let moved: [[V3; 2]; LANES] = std::array::from_fn(|_| [b.lo + off(), b.hi + off()]);
            let moved = |l: usize| Aabb::new(moved[l][0].min(moved[l][1]), moved[l][0].max(moved[l][1]));
            assert!(Rays::all(&r).enter(boxes(moved)).0.all(), "{r:?} {b:?}");
        }
        assert!(count > 1000 && flat > 200, "{count} {flat}");
        // Along a side, less than a hair within it, the next box might be missed.
        let (r, b) = (Ray { o: v3(0.9995, 9.0, 0.5), d: -V3::Y, tmin: 0.0, tmax: 99.0 }, Aabb::new(V3::ZERO, V3::splat(1.0)));
        assert!(!sure(&r, &b, hair) && sure(&r, &b, hair * 0.1) && sure(&r, &b, v3(1e-4, 1e-3, 1e-3)));
    }
}
