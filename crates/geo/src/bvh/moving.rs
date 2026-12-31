//! A tree over things that leave their place while the shutter is open.
//!
//! Boxes around all of the way of what falls would lie on top of each other,
//! and a ray that meets one would meet them all. Here every box goes along
//! with what is in it, and a ray meets it where it is at the time of the ray.

use super::{Bvh8, Lines, Node, Ray, Slabs, Wedge, LEAF, WIDE};
use em_base::{Aabb, Fx8};

#[derive(Clone, Default)]
pub struct Moving {
    /// As the shutter opens.
    open: Bvh8,
    /// What the boxes of the same nodes are when it closes.
    close: Vec<Node>,
    /// Around all of the way.
    pub bounds: Aabb,
}

/// Outside of everything. Infinity has no way to go.
const FAR: f32 = 1e30;

impl Moving {
    /// Over things, by payload, that are in a box between their two at every
    /// moment.
    pub fn new(things: &[(u32, [Aabb; 2])]) -> Moving {
        // What goes together is together at any time.
        let half: Vec<Aabb> = things.iter().map(|(_, [a, b])| Aabb::new(a.lo.mix(b.lo, 0.5), a.hi.mix(b.hi, 0.5))).collect();
        let tree = Bvh8::build(&half, 1, |k| k[0]);
        let [mut open, close] = [0, 1].map(|end| {
            let mut t = tree.refit(|k| things[k as usize].1[end]);
            t.nodes.iter_mut().flat_map(|n| n.b.as_flattened_mut()).for_each(|v| *v = v.clamp(-FAR, FAR));
            t
        });
        for n in &mut open.nodes {
            for i in (0..WIDE).filter(|&i| n.child[i] & LEAF != 0 && !n.child_box(i).is_empty()).collect::<Vec<_>>() {
                n.child[i] = LEAF | things[(n.child[i] & !LEAF) as usize].0;
            }
        }
        Moving { bounds: open.bounds.union(&close.bounds), open, close: close.nodes }
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Plane `k` of the boxes of a node at shutter time `s`.
    #[inline(always)]
    fn planes(&self, s: f32) -> impl Fn(usize, usize) -> Fx8 + '_ {
        let (gone, left) = (Fx8::splat(s), Fx8::splat(1.0 - s));
        move |n, k| Fx8::load(&self.open.nodes[n].b[k]).mul_add(left, Fx8::load(&self.close[n].b[k]) * gone)
    }

    /// As `Bvh8::walk`, at shutter time `s`.
    #[inline(always)]
    pub fn walk(&self, ray: &mut Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        if self.open.is_empty() {
            return 0;
        }
        let slabs = Slabs::new(ray);
        self.open.visit(&slabs, ray, self.planes(s), soon, leaf)
    }

    /// As `Bvh8::walk_slabs`, at shutter time `s`.
    #[inline(always)]
    pub(crate) fn walk_slabs(&self, slabs: &Slabs, ray: &mut Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        if self.open.is_empty() {
            return 0;
        }
        self.open.visit(slabs, ray, self.planes(s), soon, leaf)
    }

    /// As `Bvh8::any`, at shutter time `s`.
    #[inline(always)]
    pub fn any(&self, ray: &Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.open.is_empty() {
            return false;
        }
        let slabs = Slabs::new(ray);
        self.open.search(&slabs, ray, self.planes(s), soon, leaf)
    }

    /// As `Bvh8::any_slabs`, at shutter time `s`.
    #[inline(always)]
    pub(crate) fn any_slabs(&self, slabs: &Slabs, ray: &Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.open.is_empty() {
            return false;
        }
        self.open.search(slabs, ray, self.planes(s), soon, leaf)
    }

    /// As `Bvh8::walk_wedge`, at shutter time `s`.
    #[inline(always)]
    pub fn walk_wedge(&self, w: &Wedge, far: &mut f32, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut f32)) {
        self.open.pass(w, far, self.planes(s), soon, leaf);
    }

    /// As `Bvh8::between`, at any time while the shutter is open.
    #[inline(always)]
    pub fn between(&self, all: &Lines, leaf: impl FnMut(u32) -> bool) -> bool {
        let plane = |n: usize, k: usize| {
            let (open, close) = (Fx8::load(&self.open.nodes[n].b[k]), Fx8::load(&self.close[n].b[k]));
            if k % 2 == 0 { open.min(close) } else { open.max(close) }
        };
        self.open.touch(all, plane, leaf)
    }
}
