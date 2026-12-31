//! What holds rays that go from one point to a small part of a picture: four
//! planes through that point. A box outside of one of them is passed by for all
//! the rays at once.

use super::{Bvh8, LEAF, STACK};
use em_base::simd::{fetch, Stack};
use em_base::{Aabb, Fx8, Mx8, V3x8, Xf, V3};

/// A plane; `way.dot(p) - from` is how far `p` lies before it.
#[derive(Copy, Clone, Default)]
struct Plane {
    way: V3,
    from: f32,
}

#[derive(Copy, Clone)]
pub struct Wedge {
    /// Normals point inwards.
    sides: [Plane; 4],
    /// Across the way that the rays take, through the point.
    ahead: Plane,
}

/// How far something reaches along the normal of a plane, for boxes side by side.
struct Reach {
    way: V3x8,
    from: Fx8,
    /// Which of `Node::b` holds the corner that is asked for, per axis.
    at: [usize; 3],
}

impl Plane {
    fn through(o: V3, way: V3) -> Plane {
        Plane { way, from: way.dot(o) }
    }

    /// The same in the space of something that `to` puts into this one.
    fn within(&self, to: &Xf) -> Plane {
        let w = self.way;
        Plane { way: V3::new(w.dot(to.x), w.dot(to.y), w.dot(to.z)), from: self.from - w.dot(to.o) }
    }

    /// For the corners of boxes that lie farthest before it, or least far. What
    /// is as large as `bounds` is let off as much as rounding may err.
    fn reach(&self, farthest: bool, bounds: &Aabb) -> Reach {
        let w = self.way;
        let most = bounds.lo.map(f32::abs).max(bounds.hi.map(f32::abs));
        let slack = 1e-6 * (w.map(f32::abs).dot(most) + self.from.abs());
        let at = [w.x, w.y, w.z];
        Reach {
            way: V3x8::splat(w),
            from: Fx8::splat(if farthest { self.from - slack } else { self.from }),
            at: std::array::from_fn(|k| 2 * k + ((at[k] >= 0.0) == farthest) as usize),
        }
    }
}

impl Reach {
    #[inline(always)]
    fn of(&self, plane: impl Fn(usize) -> Fx8) -> Fx8 {
        let [x, y, z] = self.at.map(plane);
        x.mul_add(self.way.x, y.mul_add(self.way.y, z.mul_sub(self.way.z, self.from)))
    }
}

impl Wedge {
    /// Around rays from `o` in the directions `d`; none if they spread too far.
    pub fn new<'a>(o: V3, d: impl Iterator<Item = &'a V3x8> + Clone) -> Option<Wedge> {
        let sum = d.clone().fold(V3x8::zero(), |s, d| s + *d);
        let ahead = V3::new(sum.x.sum(), sum.y.sum(), sum.z.sum()).norm();
        let axes = ahead.basis();
        let mut span = [[Fx8::splat(f32::INFINITY), Fx8::splat(f32::NEG_INFINITY)]; 2];
        for d in d {
            let along = d.dot(V3x8::splat(ahead));
            if !along.gt(Fx8::splat(0.1)).all() {
                return None;
            }
            for (span, axis) in span.iter_mut().zip([axes.0, axes.1]) {
                let at = d.dot(V3x8::splat(axis)) / along;
                *span = [span[0].min(at), span[1].max(at)];
            }
        }
        let side = |[least, most]: [Fx8; 2], axis: V3| {
            let (a, b) = (least.least(), most.most());
            let hair = 1e-6 + 1e-4 * (b - a);
            [Plane::through(o, axis - ahead * (a - hair)), Plane::through(o, ahead * (b + hair) - axis)]
        };
        let ([a, b], [c, e]) = (side(span[0], axes.0), side(span[1], axes.1));
        Some(Wedge { sides: [a, b, c, e], ahead: Plane::through(o, ahead) })
    }

    /// The way that the rays take, about.
    pub fn ahead(&self) -> V3 {
        self.ahead.way
    }

    /// The same in the space of something that `to` puts into the world.
    /// Distances along the way ahead stay what they are in the world.
    pub fn within(&self, to: &Xf) -> Wedge {
        Wedge { sides: self.sides.map(|s| s.within(to)), ahead: self.ahead.within(to) }
    }

    /// Which triangles with a corner `p` and the edges `a` and `b` from there may
    /// be met by rays.
    #[inline(always)]
    pub fn meets(&self, p: V3x8, a: V3x8, b: V3x8) -> Mx8 {
        self.sides.iter().fold(Mx8::splat(true), |m, s| {
            let way = V3x8::splat(s.way);
            let (p, zero) = (p.dot(way), Fx8::zero());
            m & (p + a.dot(way).max(b.dot(way)).max(zero)).ge(Fx8::splat(s.from) - (p.abs() + s.from.abs()) * 2e-6)
        })
    }
}

impl Bvh8 {
    /// Visit the leaves that a wedge may cross, about the nearest first, up to
    /// `far` ahead of where its rays begin. `leaf` lowers that when it has found
    /// something for all of them.
    #[inline(always)]
    pub fn walk_wedge(&self, w: &Wedge, far: &mut f32, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut f32)) {
        self.pass(w, far, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf);
    }

    /// The same if plane `k` of the boxes in node `n` is at `plane(n, k)`.
    #[inline(always)]
    pub(super) fn pass(&self, w: &Wedge, far: &mut f32, plane: impl Fn(usize, usize) -> Fx8, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut f32)) {
        pass_nodes(
            self.nodes.len(),
            &self.bounds,
            w,
            far,
            plane,
            |n| &self.nodes[n].child,
            |n| fetch(&self.nodes[n]),
            soon,
            leaf,
        );
    }
}

#[inline(always)]
pub(super) fn pass_nodes<'a>(
    len: usize,
    bounds: &Aabb,
    w: &Wedge,
    far: &mut f32,
    plane: impl Fn(usize, usize) -> Fx8,
    children: impl Fn(usize) -> &'a [u32; super::WIDE],
    fetch_node: impl Fn(usize),
    soon: impl Fn(u32),
    mut leaf: impl FnMut(u32, &mut f32),
) {
    let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch_node(c as usize) };
    let sides = w.sides.map(|s| s.reach(true, bounds));
    let ahead = w.ahead.reach(false, bounds);
    let mut stack: Stack<(u32, f32), STACK> = Stack::default();
    if len != 0 {
        stack.push((0, f32::NEG_INFINITY));
    }
    while let Some((cur, near)) = stack.pop() {
        if near > *far {
            continue;
        }
        if cur & LEAF != 0 {
            leaf(cur & !LEAF, far);
            continue;
        }
        let plane = |k: usize| plane(cur as usize, k);
        let within = sides.iter().fold(Mx8::splat(true), |m, s| m & s.of(plane).ge(Fx8::zero()));
        let near = ahead.of(plane);
        let mut hit = (within & near.le(Fx8::splat(*far))).bits();
        let (t, base, child) = (near.to_array(), stack.len(), children(cur as usize));
        while hit != 0 {
            let i = hit.trailing_zeros() as usize;
            hit &= hit - 1;
            stack.push((child[i], t[i]));
            soon(child[i]);
            stack.sink(base, |a, b| a.1 > b.1);
        }
    }
}
