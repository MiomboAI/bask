//! Rays that run side by side, as those of one pixel do, pass nearly the same
//! boxes. They go through a tree together, so that these are looked at, and
//! waited for, only once.

use super::{Bvh8, Node, Ray, LEAF, STACK};
use em_base::simd::{fetch, Stack};
use em_base::{Aabb, Fx8, Mx8, LANES, V3x8};

/// Eight rays side by side. Lanes that end before they begin are empty.
#[derive(Copy, Clone)]
pub struct Rays {
    pub o: V3x8,
    pub d: V3x8,
    pub tmin: Fx8,
    pub tmax: Fx8,
}

impl Rays {
    /// Lanes in which there is a ray.
    #[inline(always)]
    pub fn lanes(&self) -> Mx8 {
        self.tmin.le(self.tmax)
    }

    /// Leave only those in `lanes`.
    #[inline(always)]
    pub fn only(self, lanes: Mx8) -> Rays {
        Rays { tmax: lanes.select(self.tmax, Fx8::splat(f32::NEG_INFINITY)), ..self }
    }

    /// Lanes whose rays come through a box.
    #[inline(always)]
    pub fn meet(&self, b: &Aabb) -> Mx8 {
        let (mut near, mut far) = (self.tmin, self.tmax);
        let axes = [(self.o.x, self.d.x), (self.o.y, self.d.y), (self.o.z, self.d.z)];
        for (k, (o, d)) in axes.into_iter().enumerate() {
            let tiny = Fx8::splat(1e-12);
            let inv = d.abs().lt(tiny).select(tiny, d).recip();
            let (a, b) = ((Fx8::splat(b.lo[k]) - o) * inv, (Fx8::splat(b.hi[k]) - o) * inv);
            (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
        }
        near.le(far * GRAZE)
    }

    /// Lanes whose rays come through a box, reusing precomputed `1 / d` from a
    /// bundle `Hull` where every active lane already has `|d| >= 1e-12`.
    #[inline(always)]
    pub(crate) fn meet_inv(&self, b: &Aabb, inv: &V3x8) -> Mx8 {
        let (mut near, mut far) = (self.tmin, self.tmax);
        let axes = [(self.o.x, inv.x), (self.o.y, inv.y), (self.o.z, inv.z)];
        for (k, (o, inv)) in axes.into_iter().enumerate() {
            let (a, b) = ((Fx8::splat(b.lo[k]) - o) * inv, (Fx8::splat(b.hi[k]) - o) * inv);
            (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
        }
        self.lanes() & near.le(far * GRAZE)
    }

    /// How far from their starts they come closest to each other, by least
    /// squares.
    #[inline(always)]
    pub fn waist(&self) -> f32 {
        let one = self.lanes().select(Fx8::one(), Fx8::zero());
        let n = one.sum();
        let from_mean = |v: V3x8| [v.x, v.y, v.z].map(|v| v - (v * one).sum() / n);
        let (o, d) = (from_mean(self.o), from_mean(self.d));
        let sum = |a: &[Fx8; 3], b: &[Fx8; 3]| ((a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) * one).sum();
        let wide = sum(&d, &d);
        if wide > 1e-12 { (-sum(&o, &d) / wide).max(0.0) } else { 0.0 }
    }

    #[inline(always)]
    pub fn each(&self) -> [Ray; LANES] {
        let (o, d, tmin, tmax) = (self.o.to_lanes(), self.d.to_lanes(), self.tmin.to_array(), self.tmax.to_array());
        std::array::from_fn(|l| Ray { o: o[l], d: d[l], tmin: tmin[l], tmax: tmax[l] })
    }
}

/// Least and greatest value of the lanes set in `lanes`.
#[inline(always)]
fn span(v: Fx8, lanes: Mx8) -> [f32; 2] {
    [lanes.select(v, Fx8::splat(f32::INFINITY)).least(), lanes.select(v, Fx8::splat(f32::NEG_INFINITY)).most()]
}

/// What holds all rays of a bundle, and the rays, for tests against boxes.
///
/// It knows the ranges of their starts and directions, not which go together.
/// Rays from all over a lens meet again where it is focused: seen from there
/// they are a slim double cone, seen from the lens a wide funnel. So distances
/// count from where the rays come closest to each other.
struct Hull {
    /// How far that is from their starts.
    waist: f32,
    /// Per axis one over the direction, least and greatest.
    inv: [V3x8; 2],
    /// Where rays start that come to a plane first and last.
    from: [V3x8; 2],
    /// Which of `Node::b` they meet first, per axis.
    near: [usize; 3],
    tmin: Fx8,
    /// The rays by themselves.
    each: V3x8,
    o: V3x8,
}

impl Hull {
    /// None if they do not all run the same way along every axis.
    #[inline(always)]
    fn new(r: &Rays, waist: f32) -> Option<Hull> {
        let lanes = r.lanes();
        let [dx0, dx1] = span(r.d.x, lanes);
        let [dy0, dy1] = span(r.d.y, lanes);
        let [dz0, dz1] = span(r.d.z, lanes);
        if dx0 * dx1 <= 0.0
            || dy0 * dy1 <= 0.0
            || dz0 * dz1 <= 0.0
            || dx0.abs().min(dx1.abs()) < 1e-12
            || dy0.abs().min(dy1.abs()) < 1e-12
            || dz0.abs().min(dz1.abs()) < 1e-12
        {
            return None;
        }
        let one = V3x8::one();
        let each = V3x8::new(one.x / r.d.x, one.y / r.d.y, one.z / r.d.z);
        // Since all active lanes share a non-zero sign per axis, `1 / d` is
        // strictly decreasing so its extrema are the exact reciprocals of `d`'s.
        let [ix_hi, ix_lo] = span(each.x, lanes);
        let [iy_hi, iy_lo] = span(each.y, lanes);
        let [iz_hi, iz_lo] = span(each.z, lanes);
        let ow = r.o + r.d * waist;
        let [ox0, ox1] = span(ow.x, lanes);
        let [oy0, oy1] = span(ow.y, lanes);
        let [oz0, oz1] = span(ow.z, lanes);
        let (bx, by, bz) = (dx0 < 0.0, dy0 < 0.0, dz0 < 0.0);
        // Those that start farthest along come first.
        let first = V3x8::new(
            Fx8::splat(if bx { ox0 } else { ox1 }),
            Fx8::splat(if by { oy0 } else { oy1 }),
            Fx8::splat(if bz { oz0 } else { oz1 }),
        );
        let last = V3x8::new(
            Fx8::splat(if bx { ox1 } else { ox0 }),
            Fx8::splat(if by { oy1 } else { oy0 }),
            Fx8::splat(if bz { oz1 } else { oz0 }),
        );
        let inv_hi = V3x8::new(Fx8::splat(ix_hi), Fx8::splat(iy_hi), Fx8::splat(iz_hi));
        let inv_lo = V3x8::new(Fx8::splat(ix_lo), Fx8::splat(iy_lo), Fx8::splat(iz_lo));
        Some(Hull {
            waist,
            inv: [inv_hi, inv_lo],
            from: [first, last],
            near: [bx as usize, 2 + by as usize, 4 + bz as usize],
            tmin: Fx8::splat(span(r.tmin, lanes)[0] - waist),
            each,
            o: r.o,
        })
    }

    /// Children that some of the rays may cross before `tmax`, one bit each,
    /// and the least distances at which they may enter them. What is at `b[k]`
    /// in the node counts as at `side(k, b[k])`.
    #[inline(always)]
    fn cross(&self, n: &Node, side: impl Fn(usize, Fx8) -> Fx8, tmax: f32) -> (u32, Fx8) {
        let at = |k: usize, from: Fx8, inv: [Fx8; 2]| {
            let way = side(k, Fx8::load(&n.b[k])) - from;
            (way * inv[0], way * inv[1])
        };
        let ([a, b], [first, last]) = (&self.inv, &self.from);
        let (mut near, mut far) = (self.tmin, Fx8::splat(f32::INFINITY));
        let axes = [(first.x, last.x, [a.x, b.x]), (first.y, last.y, [a.y, b.y]), (first.z, last.z, [a.z, b.z])];
        for (k, (first, last, inv)) in self.near.into_iter().zip(axes) {
            let ((p, q), (r, s)) = (at(k, first, inv), at(k ^ 1, last, inv));
            near = near.max(p.min(q));
            far = far.min(r.max(s));
        }
        // Rounding errs by a part of the way, not of what is left of it.
        let slack = (far.abs() + self.waist.abs()) * (GRAZE - 1.0);
        (near.le((far + slack).min(Fx8::splat(tmax - self.waist))).bits(), near + self.waist)
    }

    /// Which of the rays cross child `i` before their ends.
    #[inline(always)]
    fn enter(&self, n: &Node, i: usize, side: impl Fn(usize, Fx8) -> Fx8, r: &Rays) -> Mx8 {
        let at = |k: usize, o: Fx8, inv: Fx8| (side(k, Fx8::splat(n.b[k][i])) - o) * inv;
        let ([x, y, z], o, inv) = (self.near, &self.o, &self.each);
        let near = at(x, o.x, inv.x).max(at(y, o.y, inv.y)).max(at(z, o.z, inv.z)).max(r.tmin);
        let far = at(x ^ 1, o.x, inv.x).min(at(y ^ 1, o.y, inv.y)).min(at(z ^ 1, o.z, inv.z));
        near.le((far * GRAZE).min(r.tmax))
    }
}

/// Pads the far plane so rounding never drops a grazing box (Ize 2013).
const GRAZE: f32 = 1.000_000_5;

impl Bvh8 {
    /// Visit the leaves that a bundle crosses, nearest first, with the rays
    /// that do. The rays come closest to each other `waist` from their starts;
    /// that only decides how tightly they are held. `leaf` shortens
    /// `rays.tmax` where it finds hits. Tells how many nodes and leaves there
    /// were on the way; nothing, and nothing is done, if the rays part and are
    /// better sent one by one.
    #[inline(always)]
    pub fn walk_together(&self, rays: &mut Rays, waist: f32, soon: impl Fn(u32), leaf: impl FnMut(u32, Mx8, &mut Rays)) -> Option<u32> {
        self.visit_together(rays, waist, |_, b| b, soon, leaf)
    }

    /// The same if every side `k` of the boxes in a node is at `side(k, b[k])`.
    #[inline(always)]
    pub(super) fn visit_together(&self, rays: &mut Rays, waist: f32, side: impl Fn(usize, Fx8) -> Fx8, soon: impl Fn(u32), mut leaf: impl FnMut(u32, Mx8, &mut Rays)) -> Option<u32> {
        self.visit_bundle(rays, waist, side, soon, |k, lanes, rays| {
            leaf(k, lanes, rays);
            true
        })
        .map(|(steps, _)| steps)
    }

    /// As `walk_together`, recomputing the bundle's `tmax` bound only when
    /// `leaf` reports that at least one lane was shortened, and returning the
    /// bundle's precomputed per-lane `1 / d` alongside the step count.
    #[inline(always)]
    pub(crate) fn walk_bundle(
        &self,
        rays: &mut Rays,
        waist: f32,
        soon: impl Fn(u32),
        leaf: impl FnMut(u32, Mx8, &mut Rays) -> bool,
    ) -> Option<(u32, V3x8)> {
        self.visit_bundle(rays, waist, |_, b| b, soon, leaf)
    }

    #[inline(always)]
    fn visit_bundle(
        &self,
        rays: &mut Rays,
        waist: f32,
        side: impl Fn(usize, Fx8) -> Fx8,
        soon: impl Fn(u32),
        mut leaf: impl FnMut(u32, Mx8, &mut Rays) -> bool,
    ) -> Option<(u32, V3x8)> {
        let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch(&self.nodes[c as usize]) };
        let hull = Hull::new(rays, waist)?;
        let mut steps = 0;
        let mut tmax = span(rays.tmax, rays.lanes())[1];
        // What is next, how near it may be, and whose child it is.
        let mut stack: Stack<(u32, f32, u32), STACK> = Stack::default();
        if !self.nodes.is_empty() {
            stack.push((0, 0.0, 0));
        }
        while let Some((cur, near, of)) = stack.pop() {
            if near > tmax {
                continue;
            }
            steps += 1;
            if cur & LEAF != 0 {
                let i = of as usize % LANES;
                let lanes = hull.enter(&self.nodes[of as usize / LANES], i, &side, rays);
                if lanes.any() && leaf(cur & !LEAF, lanes, rays) {
                    tmax = span(rays.tmax, rays.lanes())[1];
                }
                continue;
            }
            let n = &self.nodes[cur as usize];
            let (mut hit, near) = hull.cross(n, &side, tmax);
            let (t, base) = (near.to_array(), stack.len());
            while hit != 0 {
                let i = hit.trailing_zeros() as usize;
                hit &= hit - 1;
                stack.push((n.child[i], t[i], cur * LANES as u32 + i as u32));
                soon(n.child[i]);
                stack.sink(base, |a, b| a.1 > b.1);
            }
        }
        Some((steps, hull.each))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    /// `walk_bundle` matches `walk_together` in leaf visit order and exact step
    /// counts, including on coincident child boxes.
    #[test]
    fn walk_bundle_matches_walk_together() {
        let same = Aabb::new(v3(-1.0, -1.0, -1.0), v3(1.0, 1.0, 1.0));
        let bvh = Bvh8::build(&[same, same], 1, |leaf| leaf[0]);
        let mut r1 = Rays {
            o: V3x8::from_lanes(|l| v3(l as f32 * 0.01 - 0.04, 0.0, 5.0)),
            d: V3x8::splat(v3(0.01, 0.01, -1.0).norm()),
            tmin: Fx8::zero(),
            tmax: Fx8::splat(f32::INFINITY),
        };
        let mut r2 = r1;
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let s1 = bvh.walk_together(&mut r1, 0.0, |_| {}, |k, lanes, _| a.push((k, lanes.bits())));
        let s2 = bvh
            .walk_bundle(&mut r2, 0.0, |_| {}, |k, lanes, _| {
                b.push((k, lanes.bits()));
                false
            })
            .map(|(s, _)| s);
        assert_eq!(s1, s2);
        assert_eq!(a, b);
    }

    /// `Hull::new`'s vector-derived inverse extrema and `Rays::meet_inv` match
    /// scalar reciprocals and `Rays::meet` bit for bit across partial masks.
    #[test]
    fn hull_inv_and_meet_inv_match_exact() {
        let lanes = Mx8::from_bits(0b1011_0101);
        let r = Rays {
            o: V3x8::from_lanes(|l| v3(l as f32 * 0.1 - 0.4, l as f32 * -0.05, 5.0)),
            d: V3x8::from_lanes(|l| {
                if lanes.has(l) {
                    v3(0.05 + l as f32 * 0.02, -0.08 - l as f32 * 0.01, -1.0 - l as f32 * 0.03)
                } else {
                    // Inactive lanes may hold zero directions.
                    v3(0.0, 0.0, 0.0)
                }
            }),
            tmin: Fx8::zero(),
            tmax: Fx8::splat(20.0),
        }
        .only(lanes);
        let hull = Hull::new(&r, 1.5).expect("valid hull");
        let [dx0, dx1] = span(r.d.x, lanes);
        let [dy0, dy1] = span(r.d.y, lanes);
        let [dz0, dz1] = span(r.d.z, lanes);
        assert_eq!(hull.inv[0].x.lane(0).to_bits(), (1.0 / dx1).to_bits());
        assert_eq!(hull.inv[1].x.lane(0).to_bits(), (1.0 / dx0).to_bits());
        assert_eq!(hull.inv[0].y.lane(0).to_bits(), (1.0 / dy1).to_bits());
        assert_eq!(hull.inv[1].y.lane(0).to_bits(), (1.0 / dy0).to_bits());
        assert_eq!(hull.inv[0].z.lane(0).to_bits(), (1.0 / dz1).to_bits());
        assert_eq!(hull.inv[1].z.lane(0).to_bits(), (1.0 / dz0).to_bits());
        for b in [
            Aabb::new(v3(-2.0, -2.0, -2.0), v3(2.0, 2.0, 2.0)),
            Aabb::new(v3(0.1, -1.0, -1.0), v3(0.4, 0.0, 1.0)),
            Aabb::new(v3(10.0, 10.0, 10.0), v3(12.0, 12.0, 12.0)),
        ] {
            assert_eq!(r.meet_inv(&b, &hull.each).bits(), r.meet(&b).bits());
        }
    }
}
