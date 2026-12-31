//! Shadow-specific 8-wide tree construction and child ordering.
//!
//! Shadow queries only test occlusion and never report traversal step counts, so
//! they are free to tighten bounding boxes with insertion-based restructuring
//! (Bittner et al. 2013) and place the largest occluders where `Bvh8::search`
//! visits them first.

use super::{Bvh8, Node, LEAF, WIDE};
use em_base::Aabb;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const LEAF_COST: f32 = 1.3;
const BINS: usize = 32;
const FEW: usize = 8;
const NONE: u32 = u32::MAX;
const REINSERT_ROUNDS: usize = 2;
const REINSERT_FRAC: f32 = 0.25;
const MAX_CANDIDATES: usize = 64;

#[derive(Copy, Clone)]
struct Prim {
    b: Aabb,
    id: u32,
}

#[derive(Clone)]
struct BinNode {
    b: Aabb,
    parent: u32,
    left: u32,
    right: u32,
    prim: u32,
    n: u32,
}

#[derive(Copy, Clone)]
struct Candidate {
    induced: f32,
    node: u32,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.induced.to_bits() == other.induced.to_bits() && self.node == other.node
    }
}
impl Eq for Candidate {}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap by induced area increase, deterministic tie-break by node index.
        other.induced.total_cmp(&self.induced).then_with(|| other.node.cmp(&self.node))
    }
}

#[derive(Clone)]
struct Collapse {
    leaf: bool,
    cost: [f32; WIDE],
    first: [u8; WIDE],
}

fn cost(b: &Aabb, n: usize, leaf_max: usize) -> f32 {
    b.half_area() * n.div_ceil(leaf_max) as f32
}

fn try_all(prims: &mut [Prim], leaf_max: usize) -> usize {
    let n = prims.len();
    let sort = |p: &mut [Prim], axis: usize| {
        p.sort_unstable_by(|a, b| (a.b.lo[axis] + a.b.hi[axis]).total_cmp(&(b.b.lo[axis] + b.b.hi[axis])).then_with(|| a.id.cmp(&b.id)))
    };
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
            let c = cost(&b, i, leaf_max) + right[i];
            if c < best.0 {
                best = (c, axis, i);
            }
        }
    }
    if best.1 != 2 {
        sort(prims, best.1);
    }
    best.2
}

fn bin_split(prims: &mut [Prim], leaf_max: usize) -> usize {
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
        return n / 2;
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

fn build_binary(prims: &mut [Prim], leaf_max: usize, nodes: &mut Vec<BinNode>, parent: u32) -> u32 {
    let idx = nodes.len() as u32;
    if prims.len() == 1 {
        nodes.push(BinNode { b: prims[0].b, parent, left: NONE, right: NONE, prim: prims[0].id, n: 1 });
        return idx;
    }
    let mid = match prims.len() {
        2 => 1,
        3..=FEW => try_all(prims, leaf_max),
        _ => bin_split(prims, leaf_max),
    };
    nodes.push(BinNode { b: Aabb::EMPTY, parent, left: NONE, right: NONE, prim: NONE, n: prims.len() as u32 });
    let (l, r) = prims.split_at_mut(mid);
    let li = build_binary(l, leaf_max, nodes, idx);
    let ri = build_binary(r, leaf_max, nodes, idx);
    nodes[idx as usize].left = li;
    nodes[idx as usize].right = ri;
    nodes[idx as usize].b = nodes[li as usize].b.union(&nodes[ri as usize].b);
    idx
}

/// Remove the largest-area subtrees in turn and reinsert each where it reduces
/// total bounding-box surface area most.
fn reinsert(nodes: &mut [BinNode], root: &mut u32) {
    let n = nodes.len();
    if n < 5 {
        return;
    }
    let mut heap: BinaryHeap<Candidate> = BinaryHeap::with_capacity(MAX_CANDIDATES * 2);
    let mut order: Vec<u32> = (0..n as u32).collect();
    let limit = ((n as f32 * REINSERT_FRAC) as usize).max(1).min(n);
    for _ in 0..REINSERT_ROUNDS {
        order.sort_unstable_by(|&a, &b| nodes[b as usize].b.half_area().total_cmp(&nodes[a as usize].b.half_area()).then_with(|| a.cmp(&b)));
        for &u in &order[..limit] {
            let p = nodes[u as usize].parent;
            if p == NONE {
                continue;
            }
            let gp = nodes[p as usize].parent;
            if gp == NONE {
                continue;
            }
            let sib = if nodes[p as usize].left == u { nodes[p as usize].right } else { nodes[p as usize].left };
            let old_p_area = nodes[p as usize].b.half_area();
            if nodes[gp as usize].left == p {
                nodes[gp as usize].left = sib;
            } else {
                nodes[gp as usize].right = sib;
            }
            nodes[sib as usize].parent = gp;
            let mut cur = gp;
            let mut removed_delta = old_p_area;
            while cur != NONE {
                let old_a = nodes[cur as usize].b.half_area();
                let (l, r) = (nodes[cur as usize].left as usize, nodes[cur as usize].right as usize);
                nodes[cur as usize].b = nodes[l].b.union(&nodes[r].b);
                nodes[cur as usize].n = nodes[l].n + nodes[r].n;
                removed_delta += old_a - nodes[cur as usize].b.half_area();
                cur = nodes[cur as usize].parent;
            }
            let ub = nodes[u as usize].b;
            let u_area = ub.half_area();
            let (mut best_cost, mut best_v) = (removed_delta, sib);
            heap.clear();
            heap.push(Candidate { induced: 0.0, node: *root });
            let mut visited = 0;
            while let Some(Candidate { induced, node: v }) = heap.pop() {
                if induced + u_area >= best_cost {
                    break;
                }
                visited += 1;
                if visited > MAX_CANDIDATES {
                    break;
                }
                let merged = nodes[v as usize].b.union(&ub).half_area();
                let total = induced + merged;
                if total < best_cost {
                    best_cost = total;
                    best_v = v;
                }
                let child_ind = induced + (merged - nodes[v as usize].b.half_area());
                if child_ind + u_area < best_cost && nodes[v as usize].left != NONE {
                    heap.push(Candidate { induced: child_ind, node: nodes[v as usize].left });
                    heap.push(Candidate { induced: child_ind, node: nodes[v as usize].right });
                }
            }
            let vp = nodes[best_v as usize].parent;
            nodes[p as usize].parent = vp;
            nodes[p as usize].left = best_v;
            nodes[p as usize].right = u;
            nodes[p as usize].b = nodes[best_v as usize].b.union(&ub);
            nodes[p as usize].n = nodes[best_v as usize].n + nodes[u as usize].n;
            nodes[best_v as usize].parent = p;
            nodes[u as usize].parent = p;
            if vp == NONE {
                *root = p;
            } else {
                if nodes[vp as usize].left == best_v {
                    nodes[vp as usize].left = p;
                } else {
                    nodes[vp as usize].right = p;
                }
                let mut cur = vp;
                while cur != NONE {
                    let (l, r) = (nodes[cur as usize].left as usize, nodes[cur as usize].right as usize);
                    nodes[cur as usize].b = nodes[l].b.union(&nodes[r].b);
                    nodes[cur as usize].n = nodes[l].n + nodes[r].n;
                    cur = nodes[cur as usize].parent;
                }
            }
        }
    }
}

fn collapse_dp(nodes: &[BinNode], idx: u32, leaf_max: usize, dp: &mut [Collapse]) {
    let nd = &nodes[idx as usize];
    if nd.left == NONE {
        dp[idx as usize] = Collapse { leaf: true, cost: [nd.b.half_area() * LEAF_COST; WIDE], first: [0; WIDE] };
        return;
    }
    collapse_dp(nodes, nd.left, leaf_max, dp);
    collapse_dp(nodes, nd.right, leaf_max, dp);
    let (l, r) = (&dp[nd.left as usize], &dp[nd.right as usize]);
    let share = |i: usize| {
        (1..=i)
            .map(|k| (l.cost[k - 1] + r.cost[i - k], k as u8))
            .fold((f32::INFINITY, 0), |a, b| if b.0 < a.0 { b } else { a })
    };
    let most = (nd.n as usize).min(WIDE);
    let all = share(most - 1);
    let whole = if nd.n as usize <= leaf_max { nd.b.half_area() * LEAF_COST } else { f32::INFINITY };
    let mut cost = [whole.min(nd.b.half_area() + all.0); WIDE];
    let mut first = [0u8; WIDE];
    for i in 1..WIDE {
        let s = if i + 1 < most { share(i) } else { all };
        (cost[i], first[i]) = if s.0 < cost[i - 1] { s } else { (cost[i - 1], 0) };
    }
    first[0] = all.1;
    dp[idx as usize] = Collapse { leaf: whole <= cost[0], cost, first };
}

fn hang(nodes: &[BinNode], dp: &[Collapse], idx: u32, mut i: usize, out: &mut Vec<u32>) {
    while i > 0 && dp[idx as usize].first[i] == 0 {
        i -= 1;
    }
    if nodes[idx as usize].left != NONE && i > 0 {
        let k = dp[idx as usize].first[i] as usize;
        hang(nodes, dp, nodes[idx as usize].left, k - 1, out);
        hang(nodes, dp, nodes[idx as usize].right, i - k, out);
    } else {
        out.push(idx);
    }
}

fn collect_prims(nodes: &[BinNode], idx: u32, out: &mut Vec<u32>) {
    let nd = &nodes[idx as usize];
    if nd.left == NONE {
        out.push(nd.prim);
    } else {
        collect_prims(nodes, nd.left, out);
        collect_prims(nodes, nd.right, out);
    }
}

fn widen_shadow(
    nodes: &[BinNode],
    dp: &[Collapse],
    idx: u32,
    out: &mut Bvh8,
    pack: &mut dyn FnMut(&[u32]) -> u32,
    scratch: &mut Vec<u32>,
) -> u32 {
    let mut kids = Vec::with_capacity(WIDE);
    if nodes[idx as usize].left != NONE && !dp[idx as usize].leaf {
        let k = dp[idx as usize].first[0] as usize;
        hang(nodes, dp, nodes[idx as usize].left, k - 1, &mut kids);
        hang(nodes, dp, nodes[idx as usize].right, WIDE - 1 - k, &mut kids);
    } else {
        kids.push(idx);
    }
    // `Bvh8::search` descends into the lowest hit slot immediately and pops the
    // rest from a LIFO stack (highest slot next). Placing the largest child in
    // slot 0 and the remainder in ascending area order visits largest occluders
    // first with no runtime sorting cost.
    kids.sort_unstable_by(|&a, &b| nodes[b as usize].b.half_area().total_cmp(&nodes[a as usize].b.half_area()).then_with(|| a.cmp(&b)));
    if kids.len() > 2 {
        kids[1..].reverse();
    }
    let at = out.nodes.len();
    let (inf, ninf) = ([f32::INFINITY; WIDE], [f32::NEG_INFINITY; WIDE]);
    out.nodes.push(Node { b: [inf, ninf, inf, ninf, inf, ninf], child: [LEAF; WIDE] });
    for (i, t) in kids.into_iter().enumerate() {
        let c = if dp[t as usize].leaf {
            scratch.clear();
            collect_prims(nodes, t, scratch);
            LEAF | pack(scratch)
        } else {
            widen_shadow(nodes, dp, t, out, pack, scratch)
        };
        out.nodes[at].set(i, &nodes[t as usize].b);
        out.nodes[at].child[i] = c;
    }
    at as u32
}

impl Bvh8 {
    /// Build a shadow-only tree over `boxes`, tightening the hierarchy with
    /// insertion-based restructuring and ordering children so large occluders
    /// are tested first.
    pub(crate) fn build_shadow(boxes: &[Aabb], leaf_max: usize, mut pack: impl FnMut(&[u32]) -> u32) -> Bvh8 {
        let mut prims: Vec<Prim> = boxes.iter().enumerate().filter(|(_, b)| !b.is_empty()).map(|(i, &b)| Prim { b, id: i as u32 }).collect();
        if prims.is_empty() {
            return Bvh8::default();
        }
        let mut bin_nodes = Vec::with_capacity(prims.len() * 2);
        let mut root = build_binary(&mut prims, leaf_max, &mut bin_nodes, NONE);
        reinsert(&mut bin_nodes, &mut root);
        let mut dp = vec![Collapse { leaf: false, cost: [0.0; WIDE], first: [0; WIDE] }; bin_nodes.len()];
        collapse_dp(&bin_nodes, root, leaf_max, &mut dp);
        let mut out = Bvh8 { nodes: Vec::with_capacity(boxes.len() / 4 + 1), bounds: bin_nodes[root as usize].b };
        let mut scratch = Vec::with_capacity(leaf_max);
        widen_shadow(&bin_nodes, &dp, root, &mut out, &mut pack, &mut scratch);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bvh::Ray;
    use em_base::{hash::Rng, v3};

    /// Shadow trees built with insertion and child reordering match exact `Bvh8::any`
    /// results on every ray and reduce surface-area cost on mixed-scale scenes.
    #[test]
    fn shadow_bvh_matches_exact_and_lowers_cost() {
        let mut rng = Rng::new(2026);
        let mut boxes = Vec::new();
        for i in 0..25 {
            let c = v3(rng.range(-100.0, 100.0), rng.range(0.0, 80.0), rng.range(-100.0, 100.0));
            let h = if i % 2 == 0 { v3(80.0, 1.0, 80.0) } else { v3(1.0, 50.0, 80.0) };
            boxes.push(Aabb::new(c - h, c + h));
        }
        for _ in 0..800 {
            let c = v3(rng.range(-50.0, 50.0), rng.range(20.0, 60.0), rng.range(-50.0, 50.0));
            let h = v3(rng.range(0.5, 3.0), rng.range(0.5, 3.0), rng.range(0.5, 3.0));
            boxes.push(Aabb::new(c - h, c + h));
        }
        let base = Bvh8::build(&boxes, 1, |leaf| leaf[0]);
        let shadow = Bvh8::build_shadow(&boxes, 1, |leaf| leaf[0]);
        assert!(shadow.cost() < base.cost(), "shadow cost {} vs base {}", shadow.cost(), base.cost());
        let (mut hits, mut misses) = (0, 0);
        for _ in 0..3000 {
            let o = v3(rng.range(-120.0, 120.0), rng.range(-20.0, 100.0), rng.range(-120.0, 120.0));
            let d = v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)).norm();
            let r = Ray { o, d, tmin: 0.0, tmax: rng.range(10.0, 200.0) };
            let test_box = |id: u32| {
                let b = boxes[id as usize];
                let inv = d.map(|c| 1.0 / if c.abs() < 1e-12 { 1e-12f32.copysign(c) } else { c });
                let (t0, t1) = ((b.lo - o) * inv, (b.hi - o) * inv);
                let near = t0.min(t1).max_comp().max(r.tmin);
                let f = t0.max(t1);
                near <= f.x.min(f.y).min(f.z).min(r.tmax)
            };
            let want = base.any(&r, |_| {}, test_box);
            assert_eq!(shadow.any(&r, |_| {}, test_box), want);
            if want { hits += 1; } else { misses += 1; }
        }
        assert!(hits > 300 && misses > 300, "hits={hits}, misses={misses}");
    }
}
