//! 8-wide bounding volume hierarchy: binned-SAH builder and traversal.
//!
//! The same tree indexes triangles inside a shape and shapes inside a world;
//! a leaf is just a `u32` payload handed to the caller's test.

use em_base::simd::Stack;
use em_base::{par, Aabb, Fx8, V3, V3x8};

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
    b: [[f32; 8]; 6],
    child: [u32; 8],
}

const LEAF: u32 = 1 << 31;
/// Room for pending nodes: seven per level of a very deep tree.
const STACK: usize = 256;

/// A ray prepared for testing against the boxes of a node.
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
        let inv = r.d.map(|d| 1.0 / if d.abs() < 1e-12 { 1e-12f32.copysign(d) } else { d });
        let near = [(inv.x < 0.0) as usize, 2 + (inv.y < 0.0) as usize, 4 + (inv.z < 0.0) as usize];
        Slabs { o: V3x8::splat(r.o), inv: V3x8::splat(inv), near, tmin: Fx8::splat(r.tmin) }
    }

    /// Children the ray crosses before `tmax`, one bit each, and the
    /// distances at which it enters them.
    #[inline(always)]
    fn cross(&self, n: &Node, tmax: f32) -> (u32, Fx8) {
        let [x, y, z] = self.near;
        let at = |x: usize, y: usize, z: usize| {
            (V3x8::new(Fx8::load(&n.b[x]), Fx8::load(&n.b[y]), Fx8::load(&n.b[z])) - self.o) * self.inv
        };
        let (a, b) = (at(x, y, z), at(x ^ 1, y ^ 1, z ^ 1));
        let near = a.max_comp().max(self.tmin);
        // Pads the far plane so rounding never drops a grazing box (Ize 2013).
        let far = b.x.min(b.y).min(b.z) * 1.000_000_5;
        (near.le(far.min(Fx8::splat(tmax))).bits(), near)
    }
}

#[derive(Clone, Default)]
pub struct Bvh8 {
    nodes: Vec<Node>,
    pub bounds: Aabb,
}

#[derive(Copy, Clone)]
struct Prim {
    b: Aabb,
    id: u32,
}

enum Tree {
    Leaf { b: Aabb, start: usize, n: usize },
    Inner { b: Aabb, kids: Box<(Tree, Tree)> },
}

impl Tree {
    fn bounds(&self) -> &Aabb {
        match self {
            Tree::Leaf { b, .. } | Tree::Inner { b, .. } => b,
        }
    }
}

const BINS: usize = 16;

/// Cost of testing `n` primitives relative to one node visit. Leaves hold up
/// to `LEAF_MAX` primitives tested together, so cost steps with packets.
fn leaf_cost(n: usize, leaf_max: usize) -> f32 {
    n.div_ceil(leaf_max) as f32
}

fn split(prims: &mut [Prim], start: usize, leaf_max: usize, depth: u32) -> Tree {
    let mut b = Aabb::EMPTY;
    let mut cb = Aabb::EMPTY;
    for p in prims.iter() {
        b = b.union(&p.b);
        cb.grow(p.b.center());
    }
    let n = prims.len();
    if n <= 1 {
        return Tree::Leaf { b, start, n };
    }
    let ext = cb.size();
    let mut best = (f32::INFINITY, 0usize, 0usize);
    for axis in 0..3 {
        if ext[axis] <= 1e-12 {
            continue;
        }
        let k = BINS as f32 * 0.9999 / ext[axis];
        let mut bin = [(Aabb::EMPTY, 0usize); BINS];
        for p in prims.iter() {
            let i = ((p.b.center()[axis] - cb.lo[axis]) * k) as usize;
            bin[i].0 = bin[i].0.union(&p.b);
            bin[i].1 += 1;
        }
        let mut right = [0.0f32; BINS];
        let (mut acc, mut cnt) = (Aabb::EMPTY, 0);
        for i in (1..BINS).rev() {
            acc = acc.union(&bin[i].0);
            cnt += bin[i].1;
            right[i] = acc.half_area() * leaf_cost(cnt, leaf_max);
        }
        let (mut acc, mut cnt) = (Aabb::EMPTY, 0);
        for i in 0..BINS - 1 {
            acc = acc.union(&bin[i].0);
            cnt += bin[i].1;
            let c = acc.half_area() * leaf_cost(cnt, leaf_max) + right[i + 1];
            if cnt > 0 && cnt < n && c < best.0 {
                best = (c, axis, i);
            }
        }
    }
    if n <= leaf_max && best.0 + b.half_area() * 0.5 >= b.half_area() * leaf_cost(n, leaf_max) {
        return Tree::Leaf { b, start, n };
    }
    let mid = if best.0.is_finite() {
        let (_, axis, cut) = best;
        let k = BINS as f32 * 0.9999 / ext[axis];
        let mut m = 0;
        for i in 0..n {
            if ((prims[i].b.center()[axis] - cb.lo[axis]) * k) as usize <= cut {
                prims.swap(i, m);
                m += 1;
            }
        }
        m
    } else {
        n / 2 // all centroids coincide
    };
    let (l, r) = prims.split_at_mut(mid);
    let kids = if n > 4096 && depth < 6 {
        par::join(|| split(l, start, leaf_max, depth + 1), || split(r, start + mid, leaf_max, depth + 1))
    } else {
        (split(l, start, leaf_max, depth + 1), split(r, start + mid, leaf_max, depth + 1))
    };
    Tree::Inner { b, kids: Box::new(kids) }
}

impl Bvh8 {
    /// Build over `boxes`. `leaf_max` is how many primitives one leaf test
    /// handles; `pack` turns a leaf's primitive ids into its payload (31 bits).
    pub fn build(boxes: &[Aabb], leaf_max: usize, mut pack: impl FnMut(&[u32]) -> u32) -> Bvh8 {
        let mut prims: Vec<Prim> = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
            .map(|(i, &b)| Prim { b, id: i as u32 })
            .collect();
        if prims.is_empty() {
            return Bvh8::default();
        }
        let tree = split(&mut prims, 0, leaf_max, 0);
        let ids: Vec<u32> = prims.iter().map(|p| p.id).collect();
        let mut out = Bvh8 { nodes: Vec::with_capacity(boxes.len() / 4 + 1), bounds: *tree.bounds() };
        out.flatten(&tree, &mut |start, n| pack(&ids[start..start + n]));
        out
    }

    fn flatten(&mut self, root: &Tree, pack: &mut dyn FnMut(usize, usize) -> u32) -> u32 {
        // Widen by repeatedly opening the largest inner child.
        let mut kids: Vec<&Tree> = vec![root];
        while kids.len() < 8 {
            let open = kids
                .iter()
                .enumerate()
                .filter(|(_, t)| matches!(t, Tree::Inner { .. }))
                .max_by(|a, b| a.1.bounds().half_area().total_cmp(&b.1.bounds().half_area()))
                .map(|(i, _)| i);
            let Some(i) = open else { break };
            if let Tree::Inner { kids: k, .. } = kids.swap_remove(i) {
                kids.push(&k.0);
                kids.push(&k.1);
            }
        }
        let at = self.nodes.len();
        let (inf, ninf) = ([f32::INFINITY; 8], [f32::NEG_INFINITY; 8]);
        self.nodes.push(Node { b: [inf, ninf, inf, ninf, inf, ninf], child: [LEAF; 8] });
        for (i, t) in kids.iter().enumerate() {
            let b = t.bounds();
            let c = match t {
                Tree::Leaf { start, n, .. } => LEAF | pack(*start, *n),
                Tree::Inner { .. } => self.flatten(t, pack),
            };
            let node = &mut self.nodes[at];
            for axis in 0..3 {
                node.b[axis * 2][i] = b.lo[axis];
                node.b[axis * 2 + 1][i] = b.hi[axis];
            }
            node.child[i] = c;
        }
        at as u32
    }

    /// Visit the leaves a ray crosses, nearest first. `leaf` shortens
    /// `ray.tmax` when it finds a hit, which prunes what lies behind.
    #[inline(always)]
    pub fn walk(&self, ray: &mut Ray, mut leaf: impl FnMut(u32, &mut Ray)) {
        let slabs = Slabs::new(ray);
        let mut stack: Stack<(u32, f32), STACK> = Stack::default();
        if !self.nodes.is_empty() {
            stack.push((0, ray.tmin));
        }
        while let Some((mut cur, near)) = stack.pop() {
            if near > ray.tmax {
                continue;
            }
            while cur & LEAF == 0 {
                let n = &self.nodes[cur as usize];
                let (mut hit, near) = slabs.cross(n, ray.tmax);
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
                while hit != 0 {
                    let i = hit.trailing_zeros() as usize;
                    hit &= hit - 1;
                    stack.push((n.child[i], t[i]));
                    stack.sink(base, |a, b| a.1 > b.1);
                }
                cur = stack.pop().map_or(LEAF, |e| e.0);
            }
            if cur & LEAF != 0 {
                leaf(cur & !LEAF, ray);
            }
        }
    }

    /// Does `leaf` hold for any leaf the ray crosses? Visits them in no
    /// particular order, which is cheaper than sorting.
    #[inline(always)]
    pub fn any(&self, ray: &Ray, mut leaf: impl FnMut(u32) -> bool) -> bool {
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
            let mut hit = slabs.cross(n, ray.tmax).0;
            while hit != 0 {
                stack.push(n.child[hit.trailing_zeros() as usize]);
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

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
}
