//! All lines from one box to another.
//!
//! Each of them is, at any share of its way, in the box that lies as far on the
//! way between the two. What none of these boxes touches is in no line's way: one
//! walk through a tree tells it of all of them together, where every ray would have
//! to walk by itself.

use super::{Bvh8, LEAF, STACK};
use em_base::simd::Stack;
use em_base::{Aabb, Fx8, Xf, V3};

#[derive(Copy, Clone, Debug)]
pub struct Lines {
    from: Aabb,
    to: Aabb,
}

/// What rounding may do to a ray, as a share of the numbers that it is made of.
const HAIR: f32 = 1e-5;

impl Lines {
    pub fn new(from: Aabb, to: Aabb) -> Lines {
        // An error of its direction grows with the way.
        let grown = |b: &Aabb, far: &Aabb| {
            let hair = V3::splat(HAIR * far.lo.map(f32::abs).max(far.hi.map(f32::abs)).max_comp());
            Aabb::new(b.lo - hair, b.hi + hair)
        };
        Lines { from: grown(&from, &from), to: grown(&to, &from.union(&to)) }
    }

    /// Where they are in a space to which `ways` lead, each at another time.
    pub fn through(&self, ways: &[Xf]) -> Lines {
        let there = |b: &Aabb| ways.iter().map(|xf| b.transformed(xf)).fold(Aabb::EMPTY, |a, b| a.union(&b));
        Lines { from: there(&self.from), to: there(&self.to) }
    }
}

/// Lines prepared for tests against the boxes of a node. They are in a box from
/// where their own near side has passed each of its planes until the far side has.
pub(super) struct Sides {
    /// By plane as in `Node::b`: where the side starts that meets it, one over how
    /// far that side gets, and whether lines are in the box after it or before.
    from: [Fx8; 6],
    per: [Fx8; 6],
    after: [bool; 6],
}

impl Sides {
    pub(super) fn new(l: &Lines) -> Sides {
        // The lower planes meet the upper sides, and the other way round.
        let side = |k: usize| if k % 2 == 0 { (l.from.hi[k / 2], l.to.hi[k / 2]) } else { (l.from.lo[k / 2], l.to.lo[k / 2]) };
        let way = |k: usize| {
            let (a, b) = side(k);
            if (b - a).abs() < 1e-12 { 1e-12 } else { b - a }
        };
        Sides {
            from: std::array::from_fn(|k| Fx8::splat(side(k).0)),
            per: std::array::from_fn(|k| Fx8::splat(1.0 / way(k))),
            after: std::array::from_fn(|k| (way(k) > 0.0) == (k % 2 == 0)),
        }
    }

    /// The boxes in which lines may be, one bit each. `plane(k)` is `Node::b[k]`.
    #[inline(always)]
    pub(super) fn cross(&self, plane: impl Fn(usize) -> Fx8) -> u32 {
        let (mut near, mut far) = (Fx8::splat(-HAIR), Fx8::splat(1.0 + HAIR));
        for k in 0..6 {
            let at = (plane(k) - self.from[k]) * self.per[k];
            if self.after[k] {
                near = near.max(at);
            } else {
                far = far.min(at);
            }
        }
        near.le(far + HAIR).bits()
    }
}

impl Bvh8 {
    /// Visit the leaves in whose boxes some of the lines may be, in no particular
    /// order, until `leaf` has had enough. Tells whether it had.
    #[inline(always)]
    pub fn between(&self, all: &Lines, leaf: impl FnMut(u32) -> bool) -> bool {
        self.touch(all, |n, k| Fx8::load(&self.nodes[n].b[k]), leaf)
    }

    /// The same if plane `k` of the boxes in node `n` is at `plane(n, k)`.
    #[inline(always)]
    pub(super) fn touch(&self, all: &Lines, plane: impl Fn(usize, usize) -> Fx8, mut leaf: impl FnMut(u32) -> bool) -> bool {
        let sides = Sides::new(all);
        let mut stack: Stack<u32, STACK> = Stack::default();
        if !self.nodes.is_empty() {
            stack.push(0);
        }
        while let Some(cur) = stack.pop() {
            if cur & LEAF != 0 {
                if leaf(cur & !LEAF) {
                    return true;
                }
                continue;
            }
            let mut hit = sides.cross(|k| plane(cur as usize, k));
            while hit != 0 {
                stack.push(self.nodes[cur as usize].child[hit.trailing_zeros() as usize]);
                hit &= hit - 1;
            }
        }
        false
    }
}
