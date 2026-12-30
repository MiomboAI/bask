//! 8-wide bounding volume hierarchy.
//!
//! The same tree indexes triangles inside a shape and shapes inside a world;
//! a leaf is just a `u32` payload handed to the caller's test.

mod build;
mod bundle;
mod lines;
mod moving;
mod order;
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

/// One over a direction. Along an axis that it does not follow at all that is very large,
/// but still a number.
fn inverse(d: V3) -> V3 {
    d.map(|d| 1.0 / if d.abs() < 1e-12 { 1e-12f32.copysign(d) } else { d })
}

impl Ray {
    /// Whether it enters a box before `tmax`, by the very arithmetic of the trees. If so it
    /// also enters every box that has this one in it.
    pub fn crosses(&self, b: &Aabb) -> bool {
        let sides = [b.lo.x, b.hi.x, b.lo.y, b.hi.y, b.lo.z, b.hi.z];
        Slabs::new(self).cross(|k| Fx8::splat(sides[k]), self.tmax).0 != 0
    }

    /// Whether it does so even if each side of the box is off by up to a `hair`.
    pub fn surely_crosses(&self, b: &Aabb, hair: f32) -> bool {
        let inv = inverse(self.d);
        let (a, b, off) = ((b.lo - self.o) * inv, (b.hi - self.o) * inv, inv.map(f32::abs) * hair);
        let (from, to) = (a.min(b) + off, a.max(b) - off);
        // Two sides across the same axis are in the right order wherever they are.
        (0..3).all(|i| from[i] <= self.tmax && self.tmin <= to[i] && (0..3).all(|k| k == i || from[k] <= to[i]))
    }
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
struct Slabs {
    o: V3x8,
    inv: V3x8,
    /// Which of `Node::b` the ray meets first, per axis.
    near: [usize; 3],
    tmin: Fx8,
}

impl Slabs {
    #[inline(always)]
    fn new(r: &Ray) -> Slabs {
        let inv = inverse(r.d);
        let near = [(inv.x < 0.0) as usize, 2 + (inv.y < 0.0) as usize, 4 + (inv.z < 0.0) as usize];
        Slabs { o: V3x8::splat(r.o * inv), inv: V3x8::splat(inv), near, tmin: Fx8::splat(r.tmin) }
    }

    /// Children the ray crosses before `tmax`, one bit each, and the
    /// distances at which it enters them. `plane(k)` is `Node::b[k]`.
    #[inline(always)]
    fn cross(&self, plane: impl Fn(usize) -> Fx8, tmax: f32) -> (u32, Fx8) {
        let at = |far: usize| {
            let [x, y, z] = self.near.map(|k| plane(k ^ far));
            [x.mul_sub(self.inv.x, self.o.x), y.mul_sub(self.inv.y, self.o.y), z.mul_sub(self.inv.z, self.o.z)]
        };
        let (a, b) = (at(0), at(1));
        let near = a[0].max(a[1]).max(a[2]).max(self.tmin);
        // Pads the far plane so rounding never drops a grazing box (Ize 2013).
        let far = b[0].min(b[1]).min(b[2]) * 1.000_000_5;
        (near.le(far.min(Fx8::splat(tmax))).bits(), near)
    }
}

#[derive(Clone, Default)]
pub struct Bvh8 {
    nodes: Vec<Node>,
    pub bounds: Aabb,
}

impl Bvh8 {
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
        self.visit(ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// The same if plane `k` of the boxes in node `n` is at `plane(n, k)`.
    #[inline(always)]
    fn visit(&self, ray: &mut Ray, plane: impl Fn(usize, usize) -> Fx8, soon: impl Fn(u32), mut leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch(&self.nodes[c as usize]) };
        let slabs = Slabs::new(ray);
        let mut stack: Stack<(u32, f32), STACK> = Stack::default();
        let mut steps = 0;
        if !self.nodes.is_empty() {
            stack.push((0, ray.tmin));
        }
        while let Some((mut cur, near)) = stack.pop() {
            if near > ray.tmax {
                continue;
            }
            while cur & LEAF == 0 {
                steps += 1;
                let n = &self.nodes[cur as usize];
                let (mut hit, near) = slabs.cross(|k| plane(cur as usize, k), ray.tmax);
                if hit == 0 {
                    break;
                }
                let i = hit.trailing_zeros() as usize;
                hit &= hit - 1;
                if hit == 0 {
                    cur = n.child[i];
                    continue;
                }
                // Queue all children crossed, the nearest on top.
                let t = near.to_array();
                let base = stack.len();
                stack.push((n.child[i], t[i]));
                soon(n.child[i]);
                while hit != 0 {
                    let i = hit.trailing_zeros() as usize;
                    hit &= hit - 1;
                    stack.push((n.child[i], t[i]));
                    soon(n.child[i]);
                    stack.sink(base, |a, b| a.1 > b.1);
                }
                cur = stack.pop().map_or(LEAF, |e| e.0);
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
        self.search(ray, |n, k| Fx8::load(&self.nodes[n].b[k]), soon, leaf)
    }

    /// The same if plane `k` of the boxes in node `n` is at `plane(n, k)`.
    #[inline(always)]
    fn search(&self, ray: &Ray, plane: impl Fn(usize, usize) -> Fx8, soon: impl Fn(u32), mut leaf: impl FnMut(u32) -> bool) -> bool {
        let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch(&self.nodes[c as usize]) };
        let slabs = Slabs::new(ray);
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
            let n = &self.nodes[cur as usize];
            let mut hit = slabs.cross(|k| plane(cur as usize, k), ray.tmax).0;
            while hit != 0 {
                let c = n.child[hit.trailing_zeros() as usize];
                stack.push(c);
                soon(c);
                hit &= hit - 1;
            }
        }
        false
    }

    /// Visit every leaf whose box comes within `reach` of `p` along each axis.
    #[inline(always)]
    pub fn near(&self, p: V3, reach: f32, mut leaf: impl FnMut(u32)) {
        let (lo, hi) = (p - V3::splat(reach), p + V3::splat(reach));
        let b = &self.bounds;
        if self.nodes.is_empty() || hi.min(b.lo) != b.lo || lo.max(b.hi) != b.hi {
            return;
        }
        let (lo, hi) = (V3x8::splat(lo), V3x8::splat(hi));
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
    use em_base::{hash::Rng, v3};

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
            (Ray { o, d: (to - o).norm(), tmin: 0.0, tmax: (to - o).len() + (k % 2) as f32 }, b)
        };
        (0..4000).map(one).collect()
    }

    fn grown(b: &Aabb, by: V3) -> Aabb {
        Aabb::new(b.lo - by, b.hi + by)
    }

    #[test]
    fn a_ray_crosses_what_a_tree_says_it_does() {
        let mut crossed = 0;
        for (r, b) in close_calls() {
            let comes = |b: &Aabb| {
                let mut came = false;
                Bvh8::by_place(&[*b]).walk(&mut r.clone(), |_| (), |_, _| came = true);
                came
            };
            assert_eq!(r.crosses(&b), comes(&b), "{r:?} {b:?}");
            if r.crosses(&b) {
                crossed += 1;
                assert!(comes(&grown(&b, v3(0.0, 0.3, 1e-6))), "a larger one is crossed too: {r:?} {b:?}");
            }
        }
        assert!((1000..3500).contains(&crossed), "{crossed}");
    }

    #[test]
    fn a_ray_is_sure_of_a_box_wherever_its_sides_are() {
        const HAIR: f32 = 1e-3;
        let mut rng = Rng::new(8);
        let (mut sure, mut flat) = (0, 0);
        for (r, b) in close_calls().into_iter().filter(|(r, b)| r.surely_crosses(b, HAIR)) {
            sure += 1;
            flat += (b.size().map(|s| (s == 0.0) as u32 as f32).max_comp() > 0.0) as u32;
            for _ in 0..8 {
                let mut off = || v3(rng.range(-HAIR, HAIR), rng.range(-HAIR, HAIR), rng.range(-HAIR, HAIR)) * 0.99;
                let (p, q) = (b.lo + off(), b.hi + off());
                assert!(r.crosses(&Aabb::new(p.min(q), p.max(q))), "{r:?} {b:?}");
            }
        }
        assert!(sure > 1000 && flat > 200, "{sure} {flat}");
        // Along a side, less than a hair within it, the next box might be missed.
        let (r, b) = (Ray { o: v3(0.9995, 9.0, 0.5), d: -V3::Y, tmin: 0.0, tmax: 99.0 }, Aabb::new(V3::ZERO, V3::splat(1.0)));
        assert!(r.crosses(&b) && !r.surely_crosses(&b, HAIR) && r.surely_crosses(&b, HAIR * 0.1));
    }
}
