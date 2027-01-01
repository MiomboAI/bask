//! SAH binning, flat binary BVH arena and eight-wide box primitives.

use super::WIDE;
use em_base::{par, v3, Aabb, Fx8};

const LEAF_COST: f32 = 1.3;
const BINS: usize = 16;
const FEW: usize = 8;
pub(super) const LOST: f32 = 1e-5;
const INNER_LEAF: u32 = 1 << 31;
const ID_TAG: u32 = 0x4000_0000;


#[inline(always)]
pub(super) fn min_f(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline(always)]
pub(super) fn is_valid_box(b: &Aabb) -> bool {
    b.lo.x <= b.hi.x && b.lo.y <= b.hi.y && b.lo.z <= b.hi.z
}

/// Bounding box packed as `[lo.x, lo.y, lo.z, -hi.x, -hi.y, -hi.z, _, _]` in
/// one 8-wide SIMD register so box union is a single lane-wise `min`.
#[derive(Copy, Clone)]
pub(super) struct Box8(Fx8);

impl Box8 {
    #[inline(always)]
    pub(super) fn empty() -> Self {
        Box8(Fx8::splat(f32::INFINITY))
    }

    #[inline(always)]
    pub(super) fn union(self, o: Self) -> Self {
        Box8(self.0.min(o.0))
    }

    #[inline(always)]
    pub(super) fn grow_point(self, p: em_base::V3) -> Self {
        Box8(self.0.min(Fx8::from_array([p.x, p.y, p.z, -p.x, -p.y, -p.z, 0.0, 0.0])))
    }

    #[inline(always)]
    fn half_area(self) -> f32 {
        let a = self.0.to_array();
        let ex = -a[3] - a[0];
        let ey = -a[4] - a[1];
        let ez = -a[5] - a[2];
        ex * ey + ey * ez + ez * ex
    }

    #[inline(always)]
    pub(super) fn to_aabb(self) -> Aabb {
        let a = self.0.to_array();
        Aabb { lo: v3(a[0], a[1], a[2]), hi: v3(-a[3], -a[4], -a[5]) }
    }
}

/// 32-byte aligned primitive holding `[lo.x, lo.y, lo.z, -hi.x, -hi.y, -hi.z,
/// tagged_id, 0.0]` so binning loads a `Box8` in one aligned vector move and
/// swaps move a single register.
#[repr(align(32))]
#[derive(Copy, Clone)]
pub(super) struct Prim([f32; 8]);

impl Prim {
    pub(super) const ZERO: Prim = Prim([0.0; 8]);

    #[inline(always)]
    pub(super) fn new(b: &Aabb, id: u32) -> Prim {
        debug_assert!(id < 0x3f80_0000, "primitive id exceeds normal f32 tag range");
        Prim([b.lo.x, b.lo.y, b.lo.z, -b.hi.x, -b.hi.y, -b.hi.z, f32::from_bits(id ^ ID_TAG), 0.0])
    }

    #[inline(always)]
    pub(super) fn box8(&self) -> Box8 {
        Box8(Fx8::from_array(self.0))
    }

    #[inline(always)]
    pub(super) fn id(&self) -> u32 {
        self.0[6].to_bits() ^ ID_TAG
    }

    #[inline(always)]
    pub(super) fn is_valid(&self) -> bool {
        self.0[0] <= -self.0[3] && self.0[1] <= -self.0[4] && self.0[2] <= -self.0[5]
    }

    #[inline(always)]
    fn sum(&self, axis: usize) -> f32 {
        self.0[axis] - self.0[axis + 3]
    }

    #[inline(always)]
    fn centroid2(&self) -> em_base::V3 {
        v3(self.0[0] - self.0[3], self.0[1] - self.0[4], self.0[2] - self.0[5])
    }
}

/// Internal node of the binary tree, laid out densely in post-order: the right
/// subtree sits immediately before its parent (`idx - 1`), and the left subtree
/// immediately before that (`idx - 1 - right_nodes`), so subtrees built in
/// parallel can be concatenated without remapping indices.
#[derive(Copy, Clone)]
pub(super) struct Inner {
    pub(super) b: Aabb,
    /// Primitive slice `start..start + count` in `prims`.
    pub(super) start: u32,
    /// Primitive count in the lower 31 bits; `INNER_LEAF` when best as a leaf.
    pub(super) n: u32,
    /// Primitives in the left child.
    pub(super) left_n: u32,
    /// Internal nodes in the right subtree (`0` when the right child is a leaf).
    pub(super) right_nodes: u32,
    /// How many of up to `i + 1` wide-node slots the left child gets. 0: one
    /// slot less does as well.
    pub(super) first: [u8; WIDE],
}

impl Inner {
    #[inline(always)]
    pub(super) fn count(&self) -> u32 {
        self.n & !INNER_LEAF
    }

    #[inline(always)]
    pub(super) fn is_leaf(&self) -> bool {
        self.n & INNER_LEAF != 0
    }
}

/// Handle to either an internal node in the flat arena or a small primitive
/// leaf slice that stays directly in `prims`.
#[derive(Copy, Clone)]
pub(super) enum Part {
    Inner(u32),
    Leaf(u32, u32),
}

impl Part {
    #[inline(always)]
    pub(super) fn is_leaf(self, arena: &[Inner]) -> bool {
        match self {
            Part::Inner(i) => arena[i as usize].is_leaf(),
            Part::Leaf(..) => true,
        }
    }
}

#[inline(always)]
pub(super) fn children(idx: u32, node: &Inner, stop: u32) -> (Part, Part) {
    let left = if node.left_n <= stop { Part::Leaf(node.start, node.left_n) } else { Part::Inner(idx - 1 - node.right_nodes) };
    let right_n = node.count() - node.left_n;
    let right = if right_n <= stop { Part::Leaf(node.start + node.left_n, right_n) } else { Part::Inner(idx - 1) };
    (left, right)
}

/// The parts that become children of a wide node when `part` may take up to
/// `i + 1` of them.
pub(super) fn hang(arena: &[Inner], part: Part, mut i: usize, stop: u32, out: &mut [Part; WIDE], len: &mut usize) {
    if let Part::Inner(idx) = part {
        let node = &arena[idx as usize];
        while i > 0 && node.first[i] == 0 {
            i -= 1;
        }
        if i > 0 {
            let k = node.first[i] as usize;
            let (l, r) = children(idx, node, stop);
            hang(arena, l, k - 1, stop, out, len);
            hang(arena, r, i - k, stop, out, len);
            return;
        }
    }
    out[*len] = part;
    *len += 1;
}

/// Twice-centroid bounds of `prims`, avoiding the midpoint multiply.
pub(super) fn centroid_bounds(prims: &[Prim]) -> Box8 {
    let mut cb = Box8::empty();
    for p in prims {
        cb = cb.grow_point(p.centroid2());
    }
    cb
}

/// Build the binary tree densely in post-order in `arena`, returning the
/// node's bounds and its minimum SAH cost for `1..=WIDE` wide-node slots.
pub(super) fn split(
    prims: &mut [Prim],
    cb: Box8,
    start: u32,
    leaf_max: usize,
    stop: usize,
    depth: u32,
    arena: &mut Vec<Inner>,
) -> (Box8, [f32; WIDE]) {
    let n = prims.len();
    if n <= stop {
        let mut b = prims[0].box8();
        for p in &prims[1..] {
            b = b.union(p.box8());
        }
        let area = b.half_area();
        return (b, [area * LEAF_COST; WIDE]);
    }
    if n == 2 {
        let (lb, rb) = (prims[0].box8(), prims[1].box8());
        let b = lb.union(rb);
        let area = b.half_area();
        let all = (lb.half_area() + rb.half_area()) * LEAF_COST;
        let whole = if leaf_max >= 2 { area * LEAF_COST } else { f32::INFINITY };
        let c0 = min_f(whole, area + all);
        let split_two = all < c0;
        let c1 = if split_two { all } else { c0 };
        let mut first = [0u8; WIDE];
        first[0] = 1;
        first[1] = split_two as u8;
        let tag = if whole <= c0 { INNER_LEAF } else { 0 };
        arena.push(Inner { b: b.to_aabb(), start, n: 2 | tag, left_n: 1, right_nodes: 0, first });
        return (b, [c0, c1, c1, c1, c1, c1, c1, c1]);
    }
    let (mid, l_cb, r_cb) = if n <= FEW {
        (try_all(prims, leaf_max), Box8::empty(), Box8::empty())
    } else {
        bin(prims, cb, leaf_max)
    };
    let (l_prims, r_prims) = prims.split_at_mut(mid);
    let ((lb, lc), (rb, rc), right_nodes) = if n > 4096 && depth < 6 && par::threads() > 1 {
        let r_cap = if r_prims.len() <= stop { 0 } else if stop <= 1 { r_prims.len() - 1 } else { r_prims.len() / (stop / 2).max(1) + 16 };
        let mut r_arena = Vec::with_capacity(r_cap);
        let (l_res, r_res) = par::join(
            || split(l_prims, l_cb, start, leaf_max, stop, depth + 1, arena),
            || split(r_prims, r_cb, start + mid as u32, leaf_max, stop, depth + 1, &mut r_arena),
        );
        let r_len = r_arena.len() as u32;
        arena.extend_from_slice(&r_arena);
        (l_res, r_res, r_len)
    } else {
        let l_res = split(l_prims, l_cb, start, leaf_max, stop, depth + 1, arena);
        let before_r = arena.len();
        let r_res = split(r_prims, r_cb, start + mid as u32, leaf_max, stop, depth + 1, arena);
        (l_res, r_res, (arena.len() - before_r) as u32)
    };
    let b = lb.union(rb);
    // Cheapest way for the halves to share `i + 1` children.
    let share = |i: usize| {
        let mut best = (f32::INFINITY, 0u8);
        for k in 1..=i {
            let c = lc[k - 1] + rc[i - k];
            if c < best.0 {
                best = (c, k as u8);
            }
        }
        best
    };
    let most = n.min(WIDE);
    let all = share(most - 1);
    let area = b.half_area();
    let whole = if n <= leaf_max { area * LEAF_COST } else { f32::INFINITY };
    let mut cost = [min_f(whole, area + all.0); WIDE];
    let mut first = [0u8; WIDE];
    for i in 1..most - 1 {
        let s = share(i);
        if s.0 < cost[i - 1] {
            (cost[i], first[i]) = s;
        } else {
            cost[i] = cost[i - 1];
        }
    }
    let last = most - 1;
    if all.0 < cost[last - 1] {
        (cost[last], first[last]) = all;
    } else {
        cost[last] = cost[last - 1];
    }
    for j in most..WIDE {
        cost[j] = cost[last];
    }
    first[0] = all.1;
    let tag = if whole <= cost[0] { INNER_LEAF } else { 0 };
    arena.push(Inner { b: b.to_aabb(), start, n: (n as u32) | tag, left_n: mid as u32, right_nodes, first });
    (b, cost)
}

#[inline(always)]
fn cost_area(half_area: f32, n: usize, leaf_max: usize) -> f32 {
    let leaves = match leaf_max {
        1 => n,
        8 => (n + 7) >> 3,
        4 => (n + 3) >> 2,
        _ => n.div_ceil(leaf_max),
    };
    half_area * leaves as f32
}

/// Order a few primitives so that the best place to cut lies where returned.
fn try_all(prims: &mut [Prim], leaf_max: usize) -> usize {
    let n = prims.len();
    let one_leaf = leaf_max >= n;
    let mut best_cost = f32::INFINITY;
    let mut best_idx = [0u8; FEW];
    for i in 0..n {
        best_idx[i] = i as u8;
    }
    let mut best_cut = n / 2;
    let mut order = [(0.0f32, 0u8); FEW];
    for axis in 0..3 {
        for i in 0..n {
            let key = prims[i].sum(axis);
            let mut j = i;
            while j > 0 && key < order[j - 1].0 {
                order[j] = order[j - 1];
                j -= 1;
            }
            order[j] = (key, i as u8);
        }
        let mut right = [0.0; FEW];
        let mut b = Box8::empty();
        for i in (1..n).rev() {
            b = b.union(prims[order[i].1 as usize].box8());
            let ha = b.half_area();
            right[i] = if one_leaf { ha } else { cost_area(ha, n - i, leaf_max) };
        }
        b = Box8::empty();
        let mut improved = false;
        for i in 1..n {
            b = b.union(prims[order[i - 1].1 as usize].box8());
            let ha = b.half_area();
            let c = (if one_leaf { ha } else { cost_area(ha, i, leaf_max) }) + right[i];
            if c < best_cost {
                best_cost = c;
                best_cut = i;
                improved = true;
            }
        }
        if improved {
            for k in 0..n {
                best_idx[k] = order[k].1;
            }
        }
    }
    let copy: [Prim; FEW] = std::array::from_fn(|i| if i < n { prims[i] } else { prims[0] });
    for i in 0..n {
        prims[i] = copy[best_idx[i] as usize];
    }
    best_cut
}

/// Cut many primitives at one of a few evenly spaced places, binning all three
/// axes in one SIMD pass and computing needed halves' centroid bounds while
/// partitioning.
fn bin(prims: &mut [Prim], cb: Box8, leaf_max: usize) -> (usize, Box8, Box8) {
    let n = prims.len();
    let cba = cb.0.to_array();
    let ext = [-cba[3] - cba[0], -cba[4] - cba[1], -cba[5] - cba[2]];
    let active = [ext[0] > 2e-12, ext[1] > 2e-12, ext[2] > 2e-12];
    if !active[0] && !active[1] && !active[2] {
        let mid = n / 2;
        return (mid, cb, cb);
    }
    let kx = if active[0] { BINS as f32 * 0.9999 / ext[0] } else { 0.0 };
    let ky = if active[1] { BINS as f32 * 0.9999 / ext[1] } else { 0.0 };
    let kz = if active[2] { BINS as f32 * 0.9999 / ext[2] } else { 0.0 };
    let bx = -cba[0] * kx;
    let by = -cba[1] * ky;
    let bz = -cba[2] * kz;
    let (vkx, vky, vkz) = (Fx8::splat(kx), Fx8::splat(ky), Fx8::splat(kz));
    let (vbx, vby, vbz) = (Fx8::splat(bx), Fx8::splat(by), Fx8::splat(bz));
    let zero = Fx8::zero();
    let max_bin = Fx8::splat((BINS - 1) as f32);

    let mut bin_box = [[Box8::empty(); BINS]; 3];
    let mut bin_cnt = [[0u32; BINS]; 3];
    let chunks = prims.chunks_exact(8);
    let rem = chunks.remainder();
    for c in chunks {
        let cx = Fx8::from_array([
            c[0].sum(0), c[1].sum(0), c[2].sum(0), c[3].sum(0),
            c[4].sum(0), c[5].sum(0), c[6].sum(0), c[7].sum(0),
        ]);
        let cy = Fx8::from_array([
            c[0].sum(1), c[1].sum(1), c[2].sum(1), c[3].sum(1),
            c[4].sum(1), c[5].sum(1), c[6].sum(1), c[7].sum(1),
        ]);
        let cz = Fx8::from_array([
            c[0].sum(2), c[1].sum(2), c[2].sum(2), c[3].sum(2),
            c[4].sum(2), c[5].sum(2), c[6].sum(2), c[7].sum(2),
        ]);
        let ix = cx.mul_add(vkx, vbx).max(zero).min(max_bin).to_int().to_array();
        let iy = cy.mul_add(vky, vby).max(zero).min(max_bin).to_int().to_array();
        let iz = cz.mul_add(vkz, vbz).max(zero).min(max_bin).to_int().to_array();
        for j in 0..8 {
            let pb = c[j].box8();
            let x = (ix[j] as usize) & (BINS - 1);
            let y = (iy[j] as usize) & (BINS - 1);
            let z = (iz[j] as usize) & (BINS - 1);
            bin_box[0][x] = bin_box[0][x].union(pb);
            bin_cnt[0][x] += 1;
            bin_box[1][y] = bin_box[1][y].union(pb);
            bin_cnt[1][y] += 1;
            bin_box[2][z] = bin_box[2][z].union(pb);
            bin_cnt[2][z] += 1;
        }
    }
    if !rem.is_empty() {
        let last = rem.len() - 1;
        let cx = Fx8::from_array(std::array::from_fn(|l| rem[l.min(last)].sum(0)));
        let cy = Fx8::from_array(std::array::from_fn(|l| rem[l.min(last)].sum(1)));
        let cz = Fx8::from_array(std::array::from_fn(|l| rem[l.min(last)].sum(2)));
        let ix = cx.mul_add(vkx, vbx).max(zero).min(max_bin).to_int().to_array();
        let iy = cy.mul_add(vky, vby).max(zero).min(max_bin).to_int().to_array();
        let iz = cz.mul_add(vkz, vbz).max(zero).min(max_bin).to_int().to_array();
        for j in 0..rem.len() {
            let pb = rem[j].box8();
            let x = (ix[j] as usize) & (BINS - 1);
            let y = (iy[j] as usize) & (BINS - 1);
            let z = (iz[j] as usize) & (BINS - 1);
            bin_box[0][x] = bin_box[0][x].union(pb);
            bin_cnt[0][x] += 1;
            bin_box[1][y] = bin_box[1][y].union(pb);
            bin_cnt[1][y] += 1;
            bin_box[2][z] = bin_box[2][z].union(pb);
            bin_cnt[2][z] += 1;
        }
    }

    let mut best = (f32::INFINITY, 0usize, 0usize, 0usize);
    for axis in 0..3 {
        if !active[axis] {
            continue;
        }
        let boxes = &bin_box[axis];
        let cnts = &bin_cnt[axis];
        let mut right = [0.0f32; BINS];
        let (mut acc, mut cnt, mut prev) = (Box8::empty(), 0usize, 0.0f32);
        for i in (1..BINS).rev() {
            let n_i = cnts[i] as usize;
            if n_i > 0 {
                acc = acc.union(boxes[i]);
                cnt += n_i;
                prev = cost_area(acc.half_area(), cnt, leaf_max);
            }
            right[i] = prev;
        }
        let (mut acc, mut cnt) = (Box8::empty(), 0usize);
        for i in 0..BINS - 1 {
            let n_i = cnts[i] as usize;
            if n_i > 0 {
                acc = acc.union(boxes[i]);
                cnt += n_i;
                if cnt < n {
                    let c = cost_area(acc.half_area(), cnt, leaf_max) + right[i + 1];
                    if c < best.0 {
                        best = (c, axis, i, cnt);
                    }
                }
            }
        }
    }
    if best.0.is_infinite() {
        let mid = n / 2;
        return (mid, centroid_bounds(&prims[..mid]), centroid_bounds(&prims[mid..]));
    }
    let (_, axis, cut, left_est) = best;
    let ka = [kx, ky, kz][axis];
    let thresh = cba[axis] + (cut + 1) as f32 / ka;
    let need_l = left_est > FEW;
    let need_r = n - left_est > FEW;
    let (mut l, mut r) = (0usize, n);
    if !need_l && !need_r {
        while l < r {
            if prims[l].sum(axis) < thresh {
                l += 1;
                continue;
            }
            loop {
                r -= 1;
                if r == l {
                    break;
                }
                if prims[r].sum(axis) < thresh {
                    prims.swap(l, r);
                    l += 1;
                    break;
                }
            }
        }
        if l == 0 || l == n {
            let mid = n / 2;
            return (mid, centroid_bounds(&prims[..mid]), centroid_bounds(&prims[mid..]));
        }
        let l_cb = if l > FEW { centroid_bounds(&prims[..l]) } else { Box8::empty() };
        let r_cb = if n - l > FEW { centroid_bounds(&prims[l..]) } else { Box8::empty() };
        return (l, l_cb, r_cb);
    }
    let (mut l_cb, mut r_cb) = (Box8::empty(), Box8::empty());
    while l < r {
        let cl = prims[l].centroid2();
        if cl[axis] < thresh {
            l_cb = l_cb.grow_point(cl);
            l += 1;
            continue;
        }
        loop {
            r -= 1;
            if r == l {
                r_cb = r_cb.grow_point(cl);
                break;
            }
            let cr = prims[r].centroid2();
            if cr[axis] < thresh {
                r_cb = r_cb.grow_point(cl);
                l_cb = l_cb.grow_point(cr);
                prims.swap(l, r);
                l += 1;
                break;
            }
            r_cb = r_cb.grow_point(cr);
        }
    }
    if l == 0 || l == n {
        let mid = n / 2;
        return (mid, centroid_bounds(&prims[..mid]), centroid_bounds(&prims[mid..]));
    }
    (l, l_cb, r_cb)
}

