//! Building the tree.
//!
//! First a binary tree is split down to single primitives by the surface area
//! heuristic. Then every part of it learns the cheapest way to hang under a
//! wide node: as one child or as several, primitives gathered in leaves or not
//! (Ylitie, Karras and Laine 2017).

use super::{Bvh8, Node, LEAF, WIDE};
use em_base::{par, v3, Aabb, Fx8};
use std::array::from_fn;

/// What a ray spends on a leaf it reaches, against what it spends on a node.
const LEAF_COST: f32 = 1.3;
const BINS: usize = 16;
/// Up to so many primitives every split is tried.
const FEW: usize = 8;
/// A smaller part than this of all costs may be lost when they are added up.
const LOST: f32 = 1e-5;

/// A box in one register: its lower ends with the other sign and its upper
/// ones, so that of two boxes the larger numbers make the one around both. The
/// lane behind the lower ends carries the number of a primitive.
#[derive(Copy, Clone)]
struct Slab(Fx8);

/// Makes any such number one that costs no more to reckon with than others.
const ORDINARY: u32 = 1 << 30;

impl Slab {
    fn new(b: &Aabb, id: u32) -> Slab {
        Slab(Fx8::from_array([-b.lo.x, -b.lo.y, -b.lo.z, f32::from_bits(id | ORDINARY), b.hi.x, b.hi.y, b.hi.z, 0.0]))
    }

    #[inline(always)]
    fn none() -> Slab {
        Slab(Fx8::splat(f32::NEG_INFINITY))
    }

    #[inline(always)]
    fn with(self, o: Slab) -> Slab {
        Slab(self.0.max(o.0))
    }

    fn id(self) -> u32 {
        self.0.to_array()[3].to_bits() & !ORDINARY
    }

    fn aabb(self) -> Aabb {
        let e = self.0.to_array();
        Aabb::new(v3(-e[0], -e[1], -e[2]), v3(e[4], e[5], e[6]))
    }

    #[inline(always)]
    fn half_area(self) -> f32 {
        let e = self.0.to_array();
        let (x, y, z) = (e[4] + e[0], e[5] + e[1], e[6] + e[2]);
        if x < 0.0 { 0.0 } else { x * y + y * z + z * x }
    }

    /// Its middle, as a box without size.
    #[inline(always)]
    fn middle(self) -> Slab {
        Slab((self.0 - self.0.turned(4)) * 0.5)
    }
}

/// Part of the binary tree.
#[derive(Copy, Clone)]
struct Tree {
    b: Aabb,
    /// The primitives in it.
    start: u32,
    n: u32,
    /// Where its halves are kept, if it has any.
    halves: [u32; 2],
    /// Best as a leaf, if it is to be a single child.
    leaf: bool,
    /// Least cost if it takes up to `i + 1` children of a wide node, and how
    /// many of them its first half gets. 0: one child less does as well.
    cost: [f32; WIDE],
    first: [u8; WIDE],
}

impl Tree {
    fn single(p: Slab, start: u32) -> Tree {
        let b = p.aabb();
        Tree { b, start, n: 1, halves: [0; 2], leaf: true, cost: [b.half_area() * LEAF_COST; WIDE], first: [0; WIDE] }
    }

    fn join(l: &Tree, r: &Tree, halves: [u32; 2], leaf_max: usize) -> Tree {
        let (b, n) = (l.b.union(&r.b), l.n + r.n);
        // Cheapest way for the halves to share `i + 1` children.
        let share = |i: usize| {
            let by = |k: usize| (l.cost[k - 1] + r.cost[i - k], k as u8);
            (1..=i).map(by).fold((f32::INFINITY, 0), |a, b| if b.0 < a.0 { b } else { a })
        };
        let most = WIDE.min(n as usize);
        let all = share(most - 1);
        let whole = if n as usize <= leaf_max { b.half_area() * LEAF_COST } else { f32::INFINITY };
        let mut cost = [whole.min(b.half_area() + all.0); WIDE];
        let mut first = [0; WIDE];
        for i in 1..WIDE {
            let s = if i + 1 < most { share(i) } else { all };
            (cost[i], first[i]) = if s.0 < cost[i - 1] { s } else { (cost[i - 1], 0) };
        }
        first[0] = all.1;
        Tree { b, start: l.start, n, halves, leaf: whole <= cost[0], cost, first }
    }
}

/// The binary tree with all its parts. There is one fewer of those that have
/// halves than there are primitives: the one that is cut before primitive `k`
/// is kept at `k - 1`.
struct Binary<'a> {
    prims: &'a [Slab],
    parts: &'a [Tree],
}

impl Binary<'_> {
    fn part(&self, k: u32) -> Tree {
        let at = k & !LEAF;
        if k & LEAF != 0 { Tree::single(self.prims[at as usize], at) } else { self.parts[at as usize] }
    }

    /// The parts that become children of a wide node when `t` may take up to
    /// `i + 1` of them.
    fn hang(&self, t: Tree, mut i: usize, out: &mut Vec<Tree>) {
        while i > 0 && t.first[i] == 0 {
            i -= 1;
        }
        if t.n > 1 && i > 0 {
            let k = t.first[i] as usize;
            self.hang(self.part(t.halves[0]), k - 1, out);
            self.hang(self.part(t.halves[1]), i - k, out);
        } else {
            out.push(t);
        }
    }
}

/// The tree over `prims`, the first of which is number `start` of all and whose
/// middles lie in `middles`, and where it is kept. `parts` takes those that it
/// is made of.
fn split(prims: &mut [Slab], middles: Slab, parts: &mut [Tree], start: usize, leaf_max: usize, depth: u32) -> (Tree, u32) {
    let (mid, [first, last]) = match prims.len() {
        1 => return (Tree::single(prims[0], start as u32), LEAF | start as u32),
        2 => (1, [middles; 2]),
        3..=FEW => (try_all(prims, leaf_max), [middles; 2]),
        _ => bin(prims, middles, leaf_max),
    };
    let ((l, r), (below, above)) = (prims.split_at_mut(mid), parts.split_at_mut(mid));
    let (below, own) = below.split_at_mut(mid - 1);
    let left = |l: &mut [Slab], below: &mut [Tree]| split(l, first, below, start, leaf_max, depth + 1);
    let right = |r: &mut [Slab], above: &mut [Tree]| split(r, last, above, start + mid, leaf_max, depth + 1);
    let ((a, i), (b, k)) = if l.len() + r.len() > 4096 && depth < 6 {
        par::join(|| left(l, below), || right(r, above))
    } else {
        (left(l, below), right(r, above))
    };
    own[0] = Tree::join(&a, &b, [i, k], leaf_max);
    (own[0], (start + mid - 1) as u32)
}

/// What `n` primitives in `b` will cost, with leaves as full as they can be:
/// a cut that fills them spares tests.
#[inline(always)]
fn cost(b: Slab, n: usize, leaf_max: usize) -> f32 {
    b.half_area() * (n as u32).div_ceil(leaf_max as u32) as f32
}

/// Order a few primitives so that the best place to cut lies where returned.
fn try_all(prims: &mut [Slab], leaf_max: usize) -> usize {
    let n = prims.len();
    let mut some = [Slab::none(); FEW];
    some[..n].copy_from_slice(prims);
    let middles = some.map(|p| p.middle().0.to_array());
    let mut order: [usize; FEW] = from_fn(|i| i);
    let sort = |order: &mut [usize], axis: usize| {
        for i in 1..n {
            let (this, mut k) = (order[i], i);
            while k > 0 && middles[this][axis + 4].total_cmp(&middles[order[k - 1]][axis + 4]).is_lt() {
                order[k] = order[k - 1];
                k -= 1;
            }
            order[k] = this;
        }
    };
    let mut best = (f32::INFINITY, 0, n / 2);
    for axis in 0..3 {
        sort(&mut order, axis);
        let mut right = [0.0; FEW];
        let mut b = Slab::none();
        for i in (1..n).rev() {
            b = b.with(some[order[i]]);
            right[i] = cost(b, n - i, leaf_max);
        }
        b = Slab::none();
        for i in 1..n {
            b = b.with(some[order[i - 1]]);
            let cost = cost(b, i, leaf_max) + right[i];
            if cost < best.0 {
                best = (cost, axis, i);
            }
        }
    }
    if best.1 != 2 {
        sort(&mut order, best.1);
    }
    prims.iter_mut().zip(order).for_each(|(p, i)| *p = some[i]);
    best.2
}

/// Cut many primitives, whose middles lie in `middles`, at one of a few evenly
/// spaced places. Tells where the middles of both halves lie.
fn bin(prims: &mut [Slab], middles: Slab, leaf_max: usize) -> (usize, [Slab; 2]) {
    let n = prims.len();
    let (lo, ext) = (middles.aabb().lo, middles.aabb().size());
    let k: [f32; 3] = from_fn(|a| if ext[a] <= 1e-12 { 0.0 } else { BINS as f32 * 0.9999 / ext[a] });
    let from = Fx8::from_array([0.0, 0.0, 0.0, 0.0, lo.x, lo.y, lo.z, 0.0]);
    let scale = Fx8::from_array([0.0, 0.0, 0.0, 0.0, k[0], k[1], k[2], 0.0]);
    // Which bin it falls into on each axis.
    let place = |middle: Slab| -> [usize; 3] {
        let i = ((middle.0 - from) * scale).to_int().to_array();
        [i[4], i[5], i[6]].map(|i| i as usize % BINS)
    };
    let mut bins = [[(Slab::none(), 0u32); BINS]; 3];
    for p in prims.iter() {
        for (bin, i) in bins.iter_mut().zip(place(p.middle())) {
            bin[i] = (bin[i].0.with(*p), bin[i].1 + 1);
        }
    }
    let mut best = (f32::INFINITY, 0usize, 0usize);
    for axis in (0..3).filter(|&a| k[a] > 0.0) {
        // A cut behind an empty bin is no other than the one before it.
        let mut right = [0.0f32; BINS];
        let (mut acc, mut cnt) = (Slab::none(), 0);
        for (i, (b, some)) in bins[axis].iter().enumerate().skip(1).rev().filter(|(_, b)| b.1 > 0) {
            acc = acc.with(*b);
            cnt += *some as usize;
            right[i] = cost(acc, cnt, leaf_max);
        }
        for i in (1..BINS - 1).rev().filter(|&i| bins[axis][i].1 == 0) {
            right[i] = right[i + 1];
        }
        let (mut acc, mut cnt) = (Slab::none(), 0);
        for (i, (b, some)) in bins[axis].iter().enumerate().take(BINS - 1).filter(|(_, b)| b.1 > 0) {
            acc = acc.with(*b);
            cnt += *some as usize;
            let c = cost(acc, cnt, leaf_max) + right[i + 1];
            if cnt < n && c < best.0 {
                best = (c, axis, i);
            }
        }
    }
    if best.0.is_infinite() {
        return (n / 2, [middles; 2]); // all of them coincide
    }
    let (_, axis, cut) = best;
    let (mut m, mut halves) = (0, [Slab::none(); 2]);
    for i in 0..n {
        let middle = prims[i].middle();
        let above = place(middle)[axis] > cut;
        halves[above as usize] = halves[above as usize].with(middle);
        if !above {
            prims.swap(i, m);
            m += 1;
        }
    }
    (m, halves)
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
        let mut prims: Vec<Slab> = prims.map(|(i, b)| Slab::new(b, i as u32)).collect();
        if prims.is_empty() {
            return Bvh8::default();
        }
        let mut parts = vec![Tree::single(prims[0], 0); prims.len() - 1];
        let middles = prims.iter().fold(Slab::none(), |all, p| all.with(p.middle()));
        let tree = split(&mut prims, middles, &mut parts, 0, leaf_max, 0).0;
        let ids: Vec<u32> = prims.iter().map(|p| p.id()).collect();
        let mut out = Bvh8 { nodes: Vec::with_capacity(boxes.len() / 4 + 1), bounds: tree.b };
        let all = Binary { prims: &prims, parts: &parts };
        out.widen(&all, tree, &mut |t| pack(&ids[t.start as usize..(t.start + t.n) as usize]));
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
    fn widen(&mut self, all: &Binary, tree: Tree, pack: &mut dyn FnMut(&Tree) -> u32) -> u32 {
        let mut kids = Vec::with_capacity(WIDE);
        if tree.n > 1 && !tree.leaf {
            let k = tree.first[0] as usize;
            all.hang(all.part(tree.halves[0]), k - 1, &mut kids);
            all.hang(all.part(tree.halves[1]), WIDE - 1 - k, &mut kids);
        } else {
            kids.push(tree);
        }
        let at = self.nodes.len();
        self.nodes.push(Node::EMPTY);
        for (i, t) in kids.into_iter().enumerate() {
            let c = if t.leaf { LEAF | pack(&t) } else { self.widen(all, t, pack) };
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
