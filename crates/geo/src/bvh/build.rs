//! Building the tree.
//!
//! First a binary tree is split down to single primitives by the surface area
//! heuristic. Then every part of it learns the cheapest way to hang under a
//! wide node: as one child or as several, primitives gathered in leaves or not
//! (Ylitie, Karras and Laine 2017).

use super::{Bvh8, Node, LEAF, WIDE};
use em_base::{par, v3, Aabb};

/// What a ray spends on a leaf it reaches, against what it spends on a node.
const LEAF_COST: f32 = 1.3;
const BINS: usize = 16;
/// Up to so many primitives every split is tried.
const FEW: usize = 8;
/// A smaller part than this of all costs may be lost when they are added up.
const LOST: f32 = 1e-5;

#[derive(Copy, Clone)]
struct Prim {
    b: Aabb,
    id: u32,
}

/// Part of the binary tree.
struct Tree {
    b: Aabb,
    /// The primitives in it.
    start: usize,
    n: usize,
    kids: Option<Box<(Tree, Tree)>>,
    /// Best as a leaf, if it is to be a single child.
    leaf: bool,
    /// Least cost if it takes up to `i + 1` children of a wide node, and how
    /// many of them its first half gets. 0: one child less does as well.
    cost: [f32; WIDE],
    first: [u8; WIDE],
}

impl Tree {
    fn single(p: &Prim, start: usize) -> Tree {
        Tree { b: p.b, start, n: 1, kids: None, leaf: true, cost: [p.b.half_area() * LEAF_COST; WIDE], first: [0; WIDE] }
    }

    fn join(l: Tree, r: Tree, leaf_max: usize) -> Tree {
        let (b, n) = (l.b.union(&r.b), l.n + r.n);
        // Cheapest way for the halves to share `i + 1` children.
        let share = |i: usize| {
            let by = |k: usize| (l.cost[k - 1] + r.cost[i - k], k as u8);
            (1..=i).map(by).fold((f32::INFINITY, 0), |a, b| if b.0 < a.0 { b } else { a })
        };
        let most = n.min(WIDE);
        let all = share(most - 1);
        let whole = if n <= leaf_max { b.half_area() * LEAF_COST } else { f32::INFINITY };
        let mut cost = [whole.min(b.half_area() + all.0); WIDE];
        let mut first = [0; WIDE];
        for i in 1..WIDE {
            let s = if i + 1 < most { share(i) } else { all };
            (cost[i], first[i]) = if s.0 < cost[i - 1] { s } else { (cost[i - 1], 0) };
        }
        first[0] = all.1;
        Tree { b, start: l.start, n, leaf: whole <= cost[0], cost, first, kids: Some(Box::new((l, r))) }
    }

    /// The parts that become children of a wide node when this one may take up
    /// to `i + 1` of them.
    fn hang<'a>(&'a self, mut i: usize, out: &mut Vec<&'a Tree>) {
        while i > 0 && self.first[i] == 0 {
            i -= 1;
        }
        match &self.kids {
            Some(kids) if i > 0 => {
                let k = self.first[i] as usize;
                kids.0.hang(k - 1, out);
                kids.1.hang(i - k, out);
            }
            _ => out.push(self),
        }
    }
}

fn split(prims: &mut [Prim], start: usize, leaf_max: usize, depth: u32) -> Tree {
    if let [one] = prims {
        return Tree::single(one, start);
    }
    let mid = match prims.len() {
        2 => 1,
        3..=FEW => try_all(prims, leaf_max),
        _ => bin(prims, leaf_max),
    };
    let (l, r) = prims.split_at_mut(mid);
    let (l, r) = if l.len() + r.len() > 4096 && depth < 6 {
        par::join(|| split(l, start, leaf_max, depth + 1), || split(r, start + mid, leaf_max, depth + 1))
    } else {
        (split(l, start, leaf_max, depth + 1), split(r, start + mid, leaf_max, depth + 1))
    };
    Tree::join(l, r, leaf_max)
}

/// What `n` primitives in `b` will cost, with leaves as full as they can be:
/// a cut that fills them spares tests.
fn cost(b: &Aabb, n: usize, leaf_max: usize) -> f32 {
    b.half_area() * n.div_ceil(leaf_max) as f32
}

/// Order a few primitives so that the best place to cut lies where returned.
fn try_all(prims: &mut [Prim], leaf_max: usize) -> usize {
    let n = prims.len();
    let sort = |p: &mut [Prim], axis: usize| p.sort_unstable_by(|a, b| (a.b.lo[axis] + a.b.hi[axis]).total_cmp(&(b.b.lo[axis] + b.b.hi[axis])));
    let mut best = (f32::INFINITY, 0, n / 2);
    for axis in 0..3 {
        sort(prims, axis);
        let mut right = [0.0; FEW];
        let mut b = Aabb::EMPTY;
        for i in (1..n).rev() {
            b = b.union(&prims[i].b);
            right[i] = cost(&b, n - i, leaf_max);
        }
        b = Aabb::EMPTY;
        for i in 1..n {
            b = b.union(&prims[i - 1].b);
            let cost = cost(&b, i, leaf_max) + right[i];
            if cost < best.0 {
                best = (cost, axis, i);
            }
        }
    }
    if best.1 != 2 {
        sort(prims, best.1);
    }
    best.2
}

/// Cut many primitives at one of a few evenly spaced places.
fn bin(prims: &mut [Prim], leaf_max: usize) -> usize {
    let n = prims.len();
    let mut cb = Aabb::EMPTY;
    prims.iter().for_each(|p| cb.grow(p.b.center()));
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
            right[i] = cost(&acc, cnt, leaf_max);
        }
        let (mut acc, mut cnt) = (Aabb::EMPTY, 0);
        for i in 0..BINS - 1 {
            acc = acc.union(&bin[i].0);
            cnt += bin[i].1;
            let c = cost(&acc, cnt, leaf_max) + right[i + 1];
            if cnt > 0 && cnt < n && c < best.0 {
                best = (c, axis, i);
            }
        }
    }
    if best.0.is_infinite() {
        return n / 2; // all centroids coincide
    }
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
}

impl Node {
    /// Without children: their boxes are turned inside out.
    pub(super) const EMPTY: Node = {
        let (inf, ninf) = ([f32::INFINITY; WIDE], [f32::NEG_INFINITY; WIDE]);
        Node { b: [inf, ninf, inf, ninf, inf, ninf], child: [LEAF; WIDE] }
    };

    /// Turned inside out where there is no child.
    pub(super) fn child_box(&self, i: usize) -> Aabb {
        let at = |side: usize| self.b[side][i];
        Aabb::new(v3(at(0), at(2), at(4)), v3(at(1), at(3), at(5)))
    }

    pub(super) fn set(&mut self, i: usize, b: &Aabb) {
        for axis in 0..3 {
            self.b[axis * 2][i] = b.lo[axis];
            self.b[axis * 2 + 1][i] = b.hi[axis];
        }
    }
}

impl Bvh8 {
    /// Build over `boxes`. `leaf_max` is how many primitives one leaf test
    /// handles; `pack` turns a leaf's primitive ids into its payload (31 bits).
    pub fn build(boxes: &[Aabb], leaf_max: usize, mut pack: impl FnMut(&[u32]) -> u32) -> Bvh8 {
        let prims = boxes.iter().enumerate().filter(|(_, b)| !b.is_empty());
        let mut prims: Vec<Prim> = prims.map(|(i, &b)| Prim { b, id: i as u32 }).collect();
        if prims.is_empty() {
            return Bvh8::default();
        }
        let tree = split(&mut prims, 0, leaf_max, 0);
        let ids: Vec<u32> = prims.iter().map(|p| p.id).collect();
        let mut out = Bvh8 { nodes: Vec::with_capacity(boxes.len() / 4 + 1), bounds: tree.b };
        out.widen(&tree, &mut |t| pack(&ids[t.start..t.start + t.n]));
        out
    }

    /// The same tree around primitives that have moved: `leaf` tells the box
    /// of a payload. It stays a good tree while neighbours stay neighbours.
    pub fn refit(&self, leaf: impl Fn(u32) -> Aabb) -> Bvh8 {
        let mut nodes = self.nodes.clone();
        let mut around = vec![Aabb::EMPTY; nodes.len()];
        // Nodes come before what hangs below them.
        for (k, node) in nodes.iter_mut().enumerate().rev() {
            for i in 0..WIDE {
                // Places left empty have a box turned inside out.
                if node.b[0][i] > node.b[1][i] {
                    continue;
                }
                let c = node.child[i];
                let b = if c & LEAF != 0 { leaf(c & !LEAF) } else { around[c as usize] };
                node.set(i, &b);
                around[k] = around[k].union(&b);
            }
        }
        Bvh8 { nodes, bounds: around.first().copied().unwrap_or(Aabb::EMPTY) }
    }

    /// How many boxes a ray meets on average that meets the whole.
    pub fn cost(&self) -> f32 {
        let all: f32 = self.nodes.iter().map(|n| (0..WIDE).map(|i| n.child_box(i).half_area()).sum::<f32>()).sum();
        all / self.bounds.half_area().max(f32::MIN_POSITIVE)
    }

    /// Whether a tree over boxes one by one surely has them all right under its root, if half
    /// the area of each is at least and at most what it says here.
    ///
    /// Up to eight fit under one node. Another node in between costs extra, at least as much as
    /// the second smallest of them is large, so there is none. Only next to something very much
    /// larger that is lost in the rounding, and then there may be one.
    pub fn is_flat(sizes: impl Iterator<Item = [f32; 2]>) -> bool {
        let (mut least, mut all) = (vec![], 0.0);
        // One too many tells enough.
        for [at_least, at_most] in sizes.take(WIDE + 1) {
            least.push(at_least);
            all += at_most;
        }
        least.sort_by(f32::total_cmp);
        least.len() < 2 || least.len() <= WIDE && least[1] > all * LOST
    }

    /// Add the wide node that stands for `tree`, and all below it.
    fn widen(&mut self, tree: &Tree, pack: &mut dyn FnMut(&Tree) -> u32) -> u32 {
        let mut kids = Vec::with_capacity(WIDE);
        match &tree.kids {
            Some(halves) if !tree.leaf => {
                let k = tree.first[0] as usize;
                halves.0.hang(k - 1, &mut kids);
                halves.1.hang(WIDE - 1 - k, &mut kids);
            }
            _ => kids.push(tree),
        }
        let at = self.nodes.len();
        self.nodes.push(Node::EMPTY);
        for (i, t) in kids.into_iter().enumerate() {
            let c = if t.leaf { LEAF | pack(t) } else { self.widen(t, pack) };
            self.nodes[at].set(i, &t.b);
            self.nodes[at].child[i] = c;
        }
        at as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, V3};

    #[test]
    fn few_boxes_hang_side_by_side_unless_one_is_very_much_larger() {
        let mut rng = Rng::new(5);
        let (mut flat, mut deep) = ([0; 2], 0);
        for k in 0..20_000 {
            // From crumbs of a hundredth to a sea of a million.
            let any = |rng: &mut Rng, by: f32| v3(rng.range(-by, by), rng.range(-by, by), rng.range(-by, by));
            let boxes: Vec<Aabb> = (0..2 + k % 7)
                .map(|_| {
                    let (at, size) = (any(&mut rng, 50.0), V3::splat(10f32.powf(rng.range(-2.0, if k % 2 == 0 { 6.0 } else { 1.0 }))));
                    Aabb::new(at, at + (size * any(&mut rng, 1.0)).map(f32::abs))
                })
                .collect();
            let nodes = Bvh8::build(&boxes, 1, |b| b[0]).nodes.len();
            if Bvh8::is_flat(boxes.iter().map(|b| [b.half_area(); 2])) {
                assert_eq!(nodes, 1, "{boxes:?}");
                flat[k % 2] += 1;
            } else {
                deep += (nodes > 1) as u32;
            }
        }
        assert!(flat[0] > 1000 && flat[1] > 5000 && deep > 20, "{flat:?} {deep}");
        let mut seen = 0;
        assert!(!Bvh8::is_flat((0..100).map(|_| [1.0; 2]).inspect(|_| seen += 1)));
        assert_eq!(seen, WIDE + 1, "it looks at no more of them than it has to");
    }
}
