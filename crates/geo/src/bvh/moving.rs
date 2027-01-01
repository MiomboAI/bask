//! A tree over things that leave their place while the shutter is open.
//!
//! Boxes around all of the way of what falls would lie on top of each other,
//! and a ray that meets one would meet them all. Here every box goes along
//! with what is in it, and a ray meets it where it is at the time of the ray.

use super::lines::Sides;
use super::wedge::pass_nodes;
use super::{Bvh8, Lines, Ray, Slabs, Wedge, LEAF, STACK, WIDE};
use em_base::simd::{fetch, Stack};
use em_base::{Aabb, Fx8};

/// Open and close planes of an 8-wide node stored together so one lookup and
/// prefetch brings both endpoints into cache without duplicate child arrays.
#[derive(Clone)]
#[repr(C, align(32))]
struct MovingNode {
    open: [[f32; WIDE]; 6],
    close: [[f32; WIDE]; 6],
    child: [u32; WIDE],
}

#[derive(Clone, Default)]
pub struct Moving {
    nodes: Vec<MovingNode>,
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
        let tree = Bvh8::build_from(
            things.len(),
            |i| {
                let [a, b] = things[i].1;
                Aabb::new(a.lo.mix(b.lo, 0.5), a.hi.mix(b.hi, 0.5))
            },
            1,
            |k| k[0],
        );
        let [mut open, close] = [0, 1].map(|end| {
            let mut t = tree.refit(|k| things[k as usize].1[end]);
            t.nodes.iter_mut().flat_map(|n| n.b.as_flattened_mut()).for_each(|v| *v = v.clamp(-FAR, FAR));
            t
        });
        for n in &mut open.nodes {
            for i in 0..WIDE {
                if n.child[i] & LEAF != 0 && !n.child_box(i).is_empty() {
                    n.child[i] = LEAF | things[(n.child[i] & !LEAF) as usize].0;
                }
            }
        }
        let nodes = open
            .nodes
            .into_iter()
            .zip(close.nodes)
            .map(|(o, c)| MovingNode { open: o.b, close: c.b, child: o.child })
            .collect();
        Moving { bounds: open.bounds.union(&close.bounds), nodes }
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// As `Bvh8::walk`, at shutter time `s`.
    #[inline(always)]
    pub fn walk(&self, ray: &mut Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        if self.nodes.is_empty() {
            return 0;
        }
        let slabs = Slabs::new(ray);
        self.visit(&slabs, ray, s, soon, leaf)
    }

    /// As `Bvh8::walk_slabs`, at shutter time `s`.
    #[inline(always)]
    pub(crate) fn walk_slabs(&self, slabs: &Slabs, ray: &mut Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        if self.nodes.is_empty() {
            return 0;
        }
        self.visit(slabs, ray, s, soon, leaf)
    }

    #[inline(always)]
    fn visit(&self, slabs: &Slabs, ray: &mut Ray, s: f32, soon: impl Fn(u32), mut leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        let (gone, left) = (Fx8::splat(s), Fx8::splat(1.0 - s));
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
                let (mut hit, near) = slabs.cross(|k| Fx8::load(&n.open[k]).mul_add(left, Fx8::load(&n.close[k]) * gone), Fx8::splat(ray.tmax));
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

    /// As `Bvh8::any`, at shutter time `s`.
    #[inline(always)]
    pub fn any(&self, ray: &Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let slabs = Slabs::new(ray);
        self.search(&slabs, ray, s, soon, leaf)
    }

    /// As `Bvh8::any_slabs`, at shutter time `s`.
    #[inline(always)]
    pub(crate) fn any_slabs(&self, slabs: &Slabs, ray: &Ray, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32) -> bool) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        self.search(slabs, ray, s, soon, leaf)
    }

    #[inline(always)]
    fn search(&self, slabs: &Slabs, ray: &Ray, s: f32, soon: impl Fn(u32), mut leaf: impl FnMut(u32) -> bool) -> bool {
        if !slabs.hits_bounds(&self.bounds, ray.tmin, ray.tmax) {
            return false;
        }
        let (gone, left) = (Fx8::splat(s), Fx8::splat(1.0 - s));
        let soon = |c: u32| if c & LEAF != 0 { soon(c & !LEAF) } else { fetch(&self.nodes[c as usize]) };
        let mut stack: Stack<u32, STACK> = Stack::default();
        stack.push(0);
        while let Some(mut cur) = stack.pop() {
            while cur & LEAF == 0 {
                let n = &self.nodes[cur as usize];
                let (mut hit, near) = slabs.cross(|k| Fx8::load(&n.open[k]).mul_add(left, Fx8::load(&n.close[k]) * gone), Fx8::splat(ray.tmax));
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

    /// As `Bvh8::walk_wedge`, at shutter time `s`.
    #[inline(always)]
    pub fn walk_wedge(&self, w: &Wedge, far: &mut f32, s: f32, soon: impl Fn(u32), leaf: impl FnMut(u32, &mut f32)) {
        let (gone, left) = (Fx8::splat(s), Fx8::splat(1.0 - s));
        pass_nodes(
            self.nodes.len(),
            &self.bounds,
            w,
            far,
            |n, k| Fx8::load(&self.nodes[n].open[k]).mul_add(left, Fx8::load(&self.nodes[n].close[k]) * gone),
            |n| &self.nodes[n].child,
            |n| fetch(&self.nodes[n]),
            soon,
            leaf,
        );
    }

    /// As `Bvh8::between`, at any time while the shutter is open.
    #[inline(always)]
    pub fn between(&self, all: &Lines, mut leaf: impl FnMut(u32) -> bool) -> bool {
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
            let n = &self.nodes[cur as usize];
            let mut hit = sides.cross(|k| {
                let (open, close) = (Fx8::load(&n.open[k]), Fx8::load(&n.close[k]));
                if k % 2 == 0 { open.min(close) } else { open.max(close) }
            });
            while hit != 0 {
                stack.push(n.child[hit.trailing_zeros() as usize]);
                hit &= hit - 1;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3, V3};

    /// Interleaved `MovingNode` walk and shadow queries (including the outer
    /// bounds early-exit) agree with brute-force interpolated box tests across
    /// shutter times.
    #[test]
    fn moving_queries_match_interpolated_boxes() {
        let mut rng = Rng::new(77);
        let things: Vec<(u32, [Aabb; 2])> = (0..120)
            .map(|i| {
                let a = v3(rng.range(-10.0, 10.0), rng.range(-10.0, 10.0), rng.range(-10.0, 10.0));
                let b = a + v3(rng.range(-6.0, 6.0), rng.range(-6.0, 6.0), rng.range(-6.0, 6.0));
                let half = v3(0.4, 0.5, 0.3);
                (i * 3 + 1, [Aabb::new(a - half, a + half), Aabb::new(b - half, b + half)])
            })
            .collect();
        let mv = Moving::new(&things);
        let hit_box = |b: &Aabb, r: &Ray| -> Option<f32> {
            let inv = r.d.map(|d| 1.0 / if d.abs() < 1e-12 { 1e-12f32.copysign(d) } else { d });
            let (t0, t1) = ((b.lo - r.o) * inv, (b.hi - r.o) * inv);
            let near = t0.min(t1).max_comp().max(r.tmin);
            let f = t0.max(t1);
            let far = f.x.min(f.y).min(f.z);
            (near <= far.min(r.tmax)).then_some(near)
        };
        let (mut hits, mut misses) = (0, 0);
        for case in 0..1000 {
            let s = (case % 11) as f32 * 0.1;
            let o = if case % 4 == 0 {
                // Deliberately outside `mv.bounds` to exercise the bounds early exit.
                v3(50.0, 50.0, 50.0)
            } else {
                v3(rng.range(-18.0, 18.0), rng.range(-18.0, 18.0), rng.range(-18.0, 18.0))
            };
            let d = if case % 4 == 0 {
                V3::X
            } else {
                (v3(rng.range(-10.0, 10.0), rng.range(-10.0, 10.0), rng.range(-10.0, 10.0)) - o).norm()
            };
            let ray = Ray { o, d, tmin: 0.0, tmax: 60.0 };
            let mut want = f32::INFINITY;
            for &(id, [open, close]) in &things {
                let b = Aabb::new(open.lo.mix(close.lo, s), open.hi.mix(close.hi, s));
                if let Some(t) = hit_box(&b, &ray) {
                    let _ = id;
                    want = want.min(t);
                }
            }
            let mut r = ray;
            let mut got = f32::INFINITY;
            mv.walk(&mut r, s, |_| {}, |id, r| {
                let [open, close] = things[((id - 1) / 3) as usize].1;
                let b = Aabb::new(open.lo.mix(close.lo, s), open.hi.mix(close.hi, s));
                if let Some(t) = hit_box(&b, r) {
                    r.tmax = t;
                    got = t;
                }
            });
            assert_eq!(got.is_finite(), want.is_finite(), "case {case}");
            if want.is_finite() {
                assert!((got - want).abs() < 1e-4, "case {case}: {got} vs {want}");
                hits += 1;
            } else {
                misses += 1;
            }
            let blocked = mv.any(&ray, s, |_| {}, |id| {
                let [open, close] = things[((id - 1) / 3) as usize].1;
                let b = Aabb::new(open.lo.mix(close.lo, s), open.hi.mix(close.hi, s));
                hit_box(&b, &ray).is_some()
            });
            assert_eq!(blocked, want.is_finite(), "any case {case}");
        }
        assert!(hits > 100 && misses > 200, "hits={hits}, misses={misses}");
    }
}
