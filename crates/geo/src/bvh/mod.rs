//! 8-wide bounding volume hierarchy.
//!
//! The same tree indexes triangles inside a shape and shapes inside a world;
//! a leaf is just a `u32` payload handed to the caller's test.

mod bin;
mod build;
mod bundle;
mod lines;
mod moving;
mod order;
mod shadow;
mod sure;
mod wedge;

use em_base::simd::{fetch, Stack};
use em_base::{Aabb, Fx8, V3, V3x8};

pub use bundle::Rays;
pub use lines::Lines;
pub use moving::Moving;
pub use wedge::Wedge;

/// Children of a node.
const WIDE: usize = 8;

#[derive(Copy, Clone, Debug)]
pub struct Ray {
    pub o: V3,
    pub d: V3,
    pub tmin: f32,
    pub tmax: f32,
}

/// Child boxes in structure-of-arrays form: lo.x, hi.x, lo.y, hi.y, lo.z, hi.z.
#[derive(Clone)]
#[repr(C, align(32))]
struct Node {
    b: [[f32; WIDE]; 6],
    child: [u32; WIDE],
}

const LEAF: u32 = 1 << 31;
/// Room for pending nodes: seven per level of a very deep tree.
const STACK: usize = 256;

/// A ray prepared for testing against the boxes of a node: it passes the plane
/// `x = b` at distance `b * inv.x - o.x`.
pub(crate) struct Slabs {
    o: V3x8,
    inv: V3x8,
    /// Which of `Node::b` the ray meets first, per axis.
    near: [usize; 3],
    tmin: Fx8,
}

impl Slabs {
    #[inline(always)]
    pub fn new(r: &Ray) -> Slabs {
        let inv = r.d.map(|d| 1.0 / if d.abs() < 1e-12 { 1e-12f32.copysign(d) } else { d });
        let near = [
            r.d.x.is_sign_negative() as usize,
            2 + r.d.y.is_sign_negative() as usize,
            4 + r.d.z.is_sign_negative() as usize,
        ];
        Slabs { o: V3x8::splat(r.o * inv), inv: V3x8::splat(inv), near, tmin: Fx8::splat(r.tmin) }
    }

    /// Scalar AABB overlap check using the ray's precomputed inverse direction.
    #[inline(always)]
    pub(super) fn hits_bounds(&self, b: &Aabb, tmin: f32, tmax: f32) -> bool {
        let inv = self.inv.lane(0);
        let o = self.o.lane(0);
        let t0 = b.lo * inv - o;
        let t1 = b.hi * inv - o;
        let near = t0.min(t1).max_comp().max(tmin);
        let f = t0.max(t1);
        let far = f.x.min(f.y).min(f.z) * 1.000_000_5;
        near <= far.min(tmax)
    }

    /// Children the ray crosses before `tmax`, one bit each, and the
    /// distances at which it enters them. `plane(k)` is `Node::b[k]`.
    #[inline(always)]
    pub fn cross(&self, plane: impl Fn(usize) -> Fx8, tmax: Fx8) -> (u32, Fx8) {
        let [nx, ny, nz] = self.near;
        let ax = plane(nx).mul_sub(self.inv.x, self.o.x);
        let ay = plane(ny).mul_sub(self.inv.y, self.o.y);
        let az = plane(nz).mul_sub(self.inv.z, self.o.z);
        let bx = plane(nx ^ 1).mul_sub(self.inv.x, self.o.x);
        let by = plane(ny ^ 1).mul_sub(self.inv.y, self.o.y);
        let bz = plane(nz ^ 1).mul_sub(self.inv.z, self.o.z);
        let near = ax.max(ay).max(az).max(self.tmin);
        // Pads the far plane so rounding never drops a grazing box (Ize 2013).
        let far = bx.min(by).min(bz) * 1.000_000_5;
        (near.le(far.min(tmax)).bits(), near)
    }
}

#[derive(Clone, Default)]
pub struct Bvh8 {
    nodes: Vec<Node>,
    pub bounds: Aabb,
}

impl Bvh8 {
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    #[inline(always)]
    pub(crate) fn node_count(&self) -> usize {
        self.nodes.len()
    }
    /// Boxes that hold everything between them: those two nodes down, or as far
    /// as there are any.
    pub fn parts(&self) -> Vec<Aabb> {
        let below = |k: usize| self.nodes.get(k).into_iter().flat_map(|n| (0..WIDE).map(|i| (n.child[i], n.child_box(i)))).filter(|(_, b)| !b.is_empty());
        let finer = |(c, b): (u32, Aabb)| if c & LEAF != 0 { vec![b] } else { below(c as usize).map(|k| k.1).collect() };
        below(0).flat_map(finer).collect()
    }

    /// Visit the leaves a ray crosses, nearest first. `leaf` shortens
    /// `ray.tmax` when it finds a hit, which prunes what lies behind. Tells
    /// how many nodes and leaves there were on the way.
    #[inline(always)]
    pub fn walk(&self, ray: &mut Ray, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        if self.nodes.is_empty() {
            return 0;
        }
        let slabs = Slabs::new(ray);
        self.visit(&slabs, ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// The same with precomputed ray slabs shared across trees.
    #[inline(always)]
    pub(crate) fn walk_slabs(&self, slabs: &Slabs, ray: &mut Ray, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        if self.nodes.is_empty() {
            return 0;
        }
        self.visit(slabs, ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// The same if plane `k` of the boxes in node `n` is at `plane(n, k)`.
    #[inline(always)]
    fn visit(&self, slabs: &Slabs, ray: &mut Ray, plane: impl Fn(usize, usize) -> Fx8, soon: impl Fn(u32), mut leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch(&self.nodes[c as usize]) };
        let mut stack: Stack<(u32, f32), STACK> = Stack::default();
        let mut steps = 0;
        stack.push((0, ray.tmin));
        while let Some((mut cur, near)) = stack.pop() {
            if near > ray.tmax {
                continue;
            }
            while cur & LEAF == 0 {
                steps += 1;
                let n = &self.nodes[cur as usize];
                let (mut hit, near) = slabs.cross(|k| plane(cur as usize, k), Fx8::splat(ray.tmax));
                if hit == 0 {
                    break;
                }
                let i = hit.trailing_zeros() as usize;
                hit &= hit - 1;
                if hit == 0 {
                    cur = n.child[i];
                    continue;
                }
                // Descend directly into the nearest crossed child and queue the
                // rest, nearest on top. Ties favour the higher slot, matching
                // `stack.sink` on equal distances.
                let t = near.to_array();
                let base = stack.len();
                let mut best_c = n.child[i];
                let mut best_t = t[i];
                while hit != 0 {
                    let j = hit.trailing_zeros() as usize;
                    hit &= hit - 1;
                    let (c, tj) = (n.child[j], t[j]);
                    let (push_c, push_t) = if tj <= best_t {
                        let prev = (best_c, best_t);
                        best_c = c;
                        best_t = tj;
                        prev
                    } else {
                        (c, tj)
                    };
                    stack.push((push_c, push_t));
                    soon(push_c);
                    if stack.len() > base + 1 {
                        stack.sink(base, |a, b| a.1 > b.1);
                    }
                }
                cur = best_c;
            }
            if cur & LEAF != 0 {
                steps += 1;
                leaf(cur & !LEAF, ray);
            }
        }
        steps
    }

    /// Does `leaf` hold for any leaf the ray crosses? Visits them in no
    /// particular order, which is cheaper than sorting.
    #[inline(always)]
    pub fn any(&self, ray: &Ray, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let slabs = Slabs::new(ray);
        self.search(&slabs, ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// The same with precomputed ray slabs shared across trees.
    #[inline(always)]
    pub(crate) fn any_slabs(&self, slabs: &Slabs, ray: &Ray, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        self.search(slabs, ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// The same if plane `k` of the boxes in node `n` is at `plane(n, k)`.
    #[inline(always)]
    fn search(&self, slabs: &Slabs, ray: &Ray, plane: impl Fn(usize, usize) -> Fx8, soon: impl Fn(u32), mut leaf: impl FnMut(u32) -> bool) -> bool {
        let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch(&self.nodes[c as usize]) };
        let mut stack: Stack<u32, STACK> = Stack::default();
        stack.push(0);
        while let Some(mut cur) = stack.pop() {
            // Keep node descent in an inner loop so slab registers stay live across nodes.
            while cur & LEAF == 0 {
                let n = &self.nodes[cur as usize];
                let mut hit = slabs.cross(|k| plane(cur as usize, k), Fx8::splat(ray.tmax)).0;
                if hit == 0 {
                    break;
                }
                let i = hit.trailing_zeros() as usize;
                hit &= hit - 1;
                cur = n.child[i];
                while hit != 0 {
                    let c = n.child[hit.trailing_zeros() as usize];
                    hit &= hit - 1;
                    stack.push(c);
                    soon(c);
                }
            }
            if cur & LEAF != 0 && leaf(cur & !LEAF) {
                return true;
            }
        }
        false
    }

    /// As `any`, but descends into the nearest crossed child at each node while
    /// queuing the rest unsorted. Helps deep or dense trees where nearby
    /// occluders terminate shadow rays early.
    #[inline(always)]
    pub(crate) fn any_near(&self, ray: &Ray, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let slabs = Slabs::new(ray);
        self.search_near(&slabs, ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// As `any_near` with precomputed ray slabs shared across trees.
    #[inline(always)]
    pub(crate) fn any_near_slabs(&self, slabs: &Slabs, ray: &Ray, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        self.search_near(slabs, ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// Nearest-child-first occlusion walk without stack sorting.
    #[inline(always)]
    fn search_near(&self, slabs: &Slabs, ray: &Ray, plane: impl Fn(usize, usize) -> Fx8, soon: impl Fn(u32), mut leaf: impl FnMut(u32) -> bool) -> bool {
        let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch(&self.nodes[c as usize]) };
        let mut stack: Stack<u32, STACK> = Stack::default();
        stack.push(0);
        while let Some(mut cur) = stack.pop() {
            while cur & LEAF == 0 {
                let n = &self.nodes[cur as usize];
                let (mut hit, near) = slabs.cross(|k| plane(cur as usize, k), Fx8::splat(ray.tmax));
                if hit == 0 {
                    break;
                }
                let i = hit.trailing_zeros() as usize;
                hit &= hit - 1;
                if hit == 0 {
                    cur = n.child[i];
                    continue;
                }
                let t = near.to_array();
                let mut best_c = n.child[i];
                let mut best_t = t[i];
                while hit != 0 {
                    let j = hit.trailing_zeros() as usize;
                    hit &= hit - 1;
                    let (c, tj) = (n.child[j], t[j]);
                    let push_c = if tj < best_t {
                        let prev = best_c;
                        best_c = c;
                        best_t = tj;
                        prev
                    } else {
                        c
                    };
                    stack.push(push_c);
                    soon(push_c);
                }
                cur = best_c;
            }
            if cur & LEAF != 0 && leaf(cur & !LEAF) {
                return true;
            }
        }
        false
    }

    /// Visit the leaves whose boxes come closer to `p` than `far`, squared, the
    /// nearest first. `leaf` shortens that when it finds something, which leaves
    /// out what lies behind.
    #[inline(always)]
    pub fn nearest(&self, p: V3, far: &mut f32, mut leaf: impl FnMut(u32, &mut f32)) {
        let at = V3x8::splat(p);
        let mut stack: Stack<(u32, f32), STACK> = Stack::default();
        if !self.nodes.is_empty() {
            stack.push((0, 0.0));
        }
        while let Some((cur, near)) = stack.pop() {
            if near > *far {
                continue;
            }
            if cur & LEAF != 0 {
                leaf(cur & !LEAF, far);
                continue;
            }
            let n = &self.nodes[cur as usize];
            let off = |p: Fx8, k: usize| (Fx8::load(&n.b[k]) - p).max(p - Fx8::load(&n.b[k + 1])).max(Fx8::zero());
            let (x, y, z) = (off(at.x, 0), off(at.y, 2), off(at.z, 4));
            let away = x * x + y * y + z * z;
            let mut hit = away.lt(Fx8::splat(*far)).bits();
            let (away, base) = (away.to_array(), stack.len());
            while hit != 0 {
                let i = hit.trailing_zeros() as usize;
                hit &= hit - 1;
                stack.push((n.child[i], away[i]));
                stack.sink(base, |a, b| a.1 > b.1);
            }
        }
    }

    /// Visit every leaf whose box comes within `reach` of `p` along each axis.
    #[inline(always)]
    pub fn near(&self, p: V3, reach: f32, leaf: impl FnMut(u32)) {
        self.touching(&Aabb::new(p - V3::splat(reach), p + V3::splat(reach)), leaf);
    }

    /// Visit every leaf whose box touches this one.
    #[inline(always)]
    pub fn touching(&self, room: &Aabb, mut leaf: impl FnMut(u32)) {
        let b = &self.bounds;
        if self.nodes.is_empty() || room.hi.min(b.lo) != b.lo || room.lo.max(b.hi) != b.hi {
            return;
        }
        let (lo, hi) = (V3x8::splat(room.lo), V3x8::splat(room.hi));
        let mut stack = [0u32; 128];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let n = &self.nodes[stack[top] as usize];
            let within = |lo: Fx8, hi: Fx8, k: usize| Fx8::load(&n.b[k]).le(hi) & lo.le(Fx8::load(&n.b[k + 1]));
            let mut m = (within(lo.x, hi.x, 0) & within(lo.y, hi.y, 2) & within(lo.z, hi.z, 4)).bits();
            while m != 0 {
                let c = n.child[m.trailing_zeros() as usize];
                m &= m - 1;
                if c & LEAF != 0 {
                    leaf(c & !LEAF);
                } else {
                    stack[top] = c;
                    top += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash, v3};

    #[test]
    fn the_nearest_box_is_found_from_anywhere() {
        let at = |k: u32| v3(hash::unit(hash::combine(k, 0)), hash::unit(hash::combine(k, 1)), hash::unit(hash::combine(k, 2)));
        let boxes: Vec<Aabb> = (0..300).map(|k| Aabb::new(at(k), at(k) + at(k + 900) * 0.05)).collect();
        let away = |b: &Aabb, p: V3| (b.lo - p).max(p - b.hi).max(V3::ZERO).len2();
        let tree = Bvh8::build(&boxes, 1, |ids| ids[0]);
        for p in (0..200).map(|k| at(k + 5000) * 2.0 - V3::splat(0.5)) {
            let nearest = |mut far: f32| {
                let (mut found, mut seen) = (None, 0);
                tree.nearest(p, &mut far, |k, far| {
                    seen += 1;
                    if away(&boxes[k as usize], p) < *far {
                        (*far, found) = (away(&boxes[k as usize], p), Some(k as usize));
                    }
                });
                (found.map(|k| away(&boxes[k], p)), seen)
            };
            let least = boxes.iter().map(|b| away(b, p)).fold(f32::MAX, f32::min);
            assert_eq!(nearest(f32::MAX.sqrt()).0, Some(least));
            assert!(nearest(f32::MAX.sqrt()).1 < 12, "what lies behind is left out");
            assert_eq!(nearest(least * 0.99).0, None);
        }
    }
}
