//! Priority-queue edge collapse (`MinHeap`) and multi-target mesh thinning.

use super::{Loss, Part, Tri, Worker, KEPT, OUTLINE, SHORT};
use em_base::V3;
use std::cmp::Ordering;

#[derive(Copy, Clone)]
pub(super) struct Join {
    cost: f64,
    from: u32,
    to: u32,
    noted: [u32; 2],
}

impl Join {
    #[inline(always)]
    pub(super) fn new(cost: f64, from: u32, to: u32, noted: [u32; 2]) -> Join {
        Join { cost, from, to, noted }
    }

    /// Its cost, and after that its corners, as one whole number: a heap compares
    /// so often that it must not have to guess how each comparison ends.
    #[inline(always)]
    pub(super) fn rank(&self) -> u128 {
        // Sorts like `total_cmp`.
        let bits = self.cost.to_bits() as i64;
        let cost = (bits ^ ((bits >> 63) as u64 >> 1) as i64) as u64 ^ (1 << 63);
        (cost as u128) << 64 | (self.from as u128) << 32 | self.to as u128
    }

    #[inline(always)]
    pub(super) fn cheaper(&self, o: &Join) -> bool {
        self.rank() < o.rank()
    }
}

impl Ord for Join {
    fn cmp(&self, o: &Join) -> Ordering {
        // The cheapest is the greatest.
        o.rank().cmp(&self.rank())
    }
}
impl PartialOrd for Join {
    fn partial_cmp(&self, o: &Join) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for Join {
    fn eq(&self, o: &Join) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for Join {}

/// Four-way min-heap of candidate collapses: half the depth of a binary heap,
/// contiguous child groups, O(1) stale-tail discard and periodic live-only
/// compaction to keep invalidated entries from bloating the working set.
pub(super) struct MinHeap(Vec<Join>);

impl MinHeap {
    pub(super) fn new() -> MinHeap {
        MinHeap(vec![])
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    pub(super) fn push_raw(&mut self, j: Join) {
        self.0.push(j);
    }

    pub(super) fn push(&mut self, j: Join) {
        let mut idx = self.0.len();
        self.0.push(j);
        while idx > 0 {
            let parent = (idx - 1) >> 2;
            if j.cheaper(&self.0[parent]) {
                self.0[idx] = self.0[parent];
                idx = parent;
            } else {
                break;
            }
        }
        self.0[idx] = j;
    }

    pub(super) fn sift_down(&mut self, mut idx: usize) {
        let len = self.0.len();
        let item = self.0[idx];
        loop {
            let first = (idx << 2) + 1;
            if first >= len {
                break;
            }
            let best = if first + 4 <= len {
                let a = if self.0[first + 1].cheaper(&self.0[first]) { first + 1 } else { first };
                let b = if self.0[first + 3].cheaper(&self.0[first + 2]) { first + 3 } else { first + 2 };
                if self.0[b].cheaper(&self.0[a]) { b } else { a }
            } else {
                let mut b = first;
                for c in first + 1..len {
                    if self.0[c].cheaper(&self.0[b]) {
                        b = c;
                    }
                }
                b
            };
            if self.0[best].cheaper(&item) {
                self.0[idx] = self.0[best];
                idx = best;
            } else {
                break;
            }
        }
        self.0[idx] = item;
    }

    #[inline(never)]
    pub(super) fn rebuild(&mut self) {
        if self.0.len() > 1 {
            let last_parent = (self.0.len() - 2) >> 2;
            for i in (0..=last_parent).rev() {
                self.sift_down(i);
            }
        }
    }

    #[inline(never)]
    pub(super) fn compact(&mut self, now: &[u32]) {
        self.0.retain(|j| [now[j.from as usize], now[j.to as usize]] == j.noted);
        self.rebuild();
    }

    pub(super) fn pop_live(&mut self, now: &[u32]) -> Option<Join> {
        loop {
            let top = *self.0.first()?;
            let replacement = loop {
                let tail = self.0.pop()?;
                if self.0.is_empty() {
                    return ([now[top.from as usize], now[top.to as usize]] == top.noted).then_some(top);
                }
                if [now[tail.from as usize], now[tail.to as usize]] == tail.noted {
                    break tail;
                }
            };
            self.0[0] = replacement;
            self.sift_down(0);
            if [now[top.from as usize], now[top.to as usize]] == top.noted {
                return Some(top);
            }
        }
    }
}

pub(super) fn those_left(orig: &[(usize, Tri)], tris: &[Tri], gone: &[bool]) -> Vec<(usize, Tri)> {
    orig.iter()
        .zip(tris)
        .zip(gone)
        .filter(|((_, _), &gone)| !gone)
        .map(|(((id, _), &c), _)| (*id, c))
        .collect()
}

fn remove_face(faces: &mut Vec<u32>, t: u32) {
    if let Some(i) = faces.iter().position(|&x| x == t) {
        faces.swap_remove(i);
    }
}

impl Part<'_> {
    /// Simplify the same part for several targets `reqs` in a single collapse
    /// pass, capturing each request's exact triangle snapshot at its own marks.
    pub(super) fn fewer_many<'a>(self, reqs: &[(usize, usize, usize, f32)], w: &mut Worker) -> Vec<Part<'a>>
    where
        Self: 'a,
    {
        let nt = self.tri.len();
        let req_marks: Vec<Vec<usize>> = reqs
            .iter()
            .map(|&(_, _, want, _)| {
                let mut m: Vec<usize> = std::iter::successors(Some(want.max(1)), |x| Some(2 * x)).take_while(|x| *x < nt).collect();
                m.reverse();
                m
            })
            .collect();
        let mut all_marks: Vec<usize> = req_marks.iter().flat_map(|m| m.iter().copied()).collect();
        all_marks.sort_unstable();
        all_marks.reverse();
        all_marks.dedup();
        let mut best: Vec<Option<Vec<(usize, Tri)>>> = vec![None; reqs.len()];
        if !all_marks.is_empty() {
            let least = KEPT * self.area(&self.tri);
            let mut cursor = vec![0usize; reqs.len()];
            self.join(&all_marks, w, |left, ended, tris, gone, normals| {
                let mut hit = vec![];
                for (r, marks) in req_marks.iter().enumerate() {
                    let mut triggered = false;
                    while cursor[r] < marks.len() && left <= marks[cursor[r]] {
                        cursor[r] += 1;
                        triggered = true;
                    }
                    if ended && cursor[r] < marks.len() {
                        cursor[r] = marks.len();
                        triggered = true;
                    }
                    if triggered {
                        hit.push(r);
                    }
                }
                if hit.is_empty() {
                    return;
                }
                let area: f32 = normals.iter().zip(gone).filter(|(_, &g)| !g).map(|((n, _), _)| 0.5 * n.len()).sum();
                if area > least {
                    let snap = those_left(&self.tri, tris, gone);
                    let last = hit.len() - 1;
                    for &r in &hit[..last] {
                        best[r] = Some(snap.clone());
                    }
                    best[hit[last]] = Some(snap);
                }
            });
        }
        let Part { mesh, p, first_v, extra_v, tri } = self;
        best.into_iter()
            .map(|b| Part {
                mesh,
                p: p.clone(),
                first_v: first_v.clone(),
                extra_v: extra_v.clone(),
                tri: b.unwrap_or_else(|| tri.clone()),
            })
            .collect()
    }

    /// Simplify this part once and return the triangle snapshot for each
    /// target triangle count in `wants`, without cloning vertex buffers.
    /// Whether moving corner `a` to `b` turns any remaining incident triangle over.
    #[inline(always)]
    fn flips(&self, tris: &[Tri], tri_normal: &[(V3, f32)], faces: &[u32], a: u32, b: u32, pb: V3) -> bool {
        for &t in faces {
            let c = tris[t as usize];
            if c[0] == b || c[1] == b || c[2] == b {
                continue;
            }
            let (old, old_thresh) = tri_normal[t as usize];
            let new = if c[0] == a {
                (self.p[c[1] as usize] - pb).cross(self.p[c[2] as usize] - pb)
            } else if c[1] == a {
                let p0 = self.p[c[0] as usize];
                (pb - p0).cross(self.p[c[2] as usize] - p0)
            } else {
                let p0 = self.p[c[0] as usize];
                (self.p[c[1] as usize] - p0).cross(pb - p0)
            };
            let d = old.dot(new);
            if d <= 0.0 || d * d <= old_thresh * new.len2() {
                return true;
            }
        }
        false
    }


    /// Join corners, the cheapest first, and tell what is `left` as soon as
    /// there are no more triangles than each of the `marks`, falling numbers.
    #[inline(never)]
    pub(super) fn join(&self, marks: &[usize], w: &mut Worker, mut left_at: impl FnMut(usize, bool, &[Tri], &[bool], &[(V3, f32)])) {
        let Some(&want) = marks.last() else { return };
        let nv = self.p.len();
        let nt = self.tri.len();
        w.tris.clear();
        w.tris.extend(self.tri.iter().map(|&(_, c)| c));
        w.loss.clear();
        w.loss.resize(nv, Loss::default());
        if w.faces.len() < nv {
            w.faces.resize_with(nv, Vec::new);
        }
        for f in &mut w.faces[..nv] {
            f.clear();
        }
        w.side_first.clear();
        w.side_first.resize(nv + 1, 0);
        for &c in &w.tris {
            for k in 0..3 {
                let (a, b) = (c[k], c[(k + 1) % 3]);
                w.side_first[a.min(b) as usize + 1] += 1;
            }
        }
        for i in 0..nv {
            w.side_first[i + 1] += w.side_first[i];
        }
        w.side_cur.clear();
        w.side_cur.extend_from_slice(&w.side_first[..nv]);
        w.side_data.resize(nt * 3, (0, 0));
        w.tri_normal.clear();
        w.tri_normal.reserve(nt);
        for (t, &c) in w.tris.iter().enumerate() {
            let n = self.normal(c);
            let n2 = n.len2();
            w.tri_normal.push((n, 0.01 * n2));
            let n_len = n2.sqrt();
            let unit_n = if n_len > 0.0 { n * (1.0 / n_len) } else { V3::ZERO };
            let plane = Loss::plane(unit_n, self.p[c[0] as usize], n_len as f64);
            for k in 0..3 {
                w.loss[c[k] as usize].add(&plane);
                w.faces[c[k] as usize].push(t as u32);
                let (a, b) = (c[k], c[(k + 1) % 3]);
                let (lo, hi) = (a.min(b), a.max(b));
                let slot = w.side_cur[lo as usize] as usize;
                w.side_data[slot] = (hi, t as u32);
                w.side_cur[lo as usize] = slot as u32 + 1;
            }
        }
        for a in 0..nv {
            let (start, end) = (w.side_first[a] as usize, w.side_first[a + 1] as usize);
            if start == end {
                continue;
            }
            let bucket = &mut w.side_data[start..end];
            for i in 1..bucket.len() {
                let x = bucket[i];
                let mut j = i;
                while j > 0 && bucket[j - 1].0 > x.0 {
                    bucket[j] = bucket[j - 1];
                    j -= 1;
                }
                bucket[j] = x;
            }
            let mut i = 0;
            while i < bucket.len() {
                let b = bucket[i].0;
                let mut j = i + 1;
                while j < bucket.len() && bucket[j].0 == b {
                    j += 1;
                }
                if j - i == 1 {
                    let t = bucket[i].1;
                    // A sheet ends here.
                    let along = self.p[b as usize] - self.p[a];
                    let edge = Loss::plane(along.cross(w.tri_normal[t as usize].0).norm(), self.p[a], OUTLINE * along.len2() as f64);
                    w.loss[a].add(&edge);
                    w.loss[b as usize].add(&edge);
                }
                i = j;
            }
        }
        w.heap.clear();
        for a in 0..nv {
            let (start, end) = (w.side_first[a] as usize, w.side_first[a + 1] as usize);
            if start == end {
                continue;
            }
            let (a_u32, pa, loss_a) = (a as u32, self.p[a], w.loss[a]);
            let mut prev = u32::MAX;
            for &(b, _) in &w.side_data[start..end] {
                if b == prev {
                    continue;
                }
                prev = b;
                let pb = self.p[b as usize];
                let mut all = loss_a;
                all.add(&w.loss[b as usize]);
                let long2 = (pa - pb).len2() as f64;
                let penalty = long2 * long2;
                let cab = all.at(pb).max(0.0) + penalty * if self.flips(&w.tris, &w.tri_normal, &w.faces[a], a_u32, b, pb) { 1.0 } else { SHORT };
                let cba = all.at(pa).max(0.0) + penalty * if self.flips(&w.tris, &w.tri_normal, &w.faces[b as usize], b, a_u32, pa) { 1.0 } else { SHORT };
                let j_ab = Join::new(cab, a_u32, b, [0; 2]);
                let j_ba = Join::new(cba, b, a_u32, [0; 2]);
                w.heap.push_raw(if j_ab.cheaper(&j_ba) { j_ab } else { j_ba });
            }
        }
        w.heap.rebuild();
        w.now.clear();
        w.now.resize(nv, 0);
        w.gone.clear();
        w.gone.resize(nt, false);
        if w.around_stamp.len() < nv {
            w.around_stamp.resize(nv, 0);
        }
        let mut left = nt;
        let mut marks = marks.iter().copied().peekable();
        let mut pushes_since_compact = 0usize;
        while left > want {
            let Some(j) = w.heap.pop_live(&w.now) else { break };
            let (a, b) = (j.from as usize, j.to as usize);
            w.fa_scratch.clear();
            w.fa_scratch.extend_from_slice(&w.faces[a]);
            w.faces[a].clear();
            for i in 0..w.fa_scratch.len() {
                let t = w.fa_scratch[i];
                let c = &mut w.tris[t as usize];
                if c[0] == j.to || c[1] == j.to || c[2] == j.to {
                    w.gone[t as usize] = true;
                    left -= 1;
                    remove_face(&mut w.faces[b], t);
                    for &v in c.iter() {
                        if v != j.from && v != j.to {
                            remove_face(&mut w.faces[v as usize], t);
                        }
                    }
                } else {
                    for v in c.iter_mut() {
                        if *v == j.from {
                            *v = j.to;
                        }
                    }
                    let n = self.normal(*c);
                    w.tri_normal[t as usize] = (n, 0.01 * n.len2());
                    w.faces[b].push(t);
                }
            }
            let own = w.loss[a];
            w.loss[b].add(&own);
            (w.now[a], w.now[b]) = (u32::MAX, w.now[b] + 1);
            let mut at_a_mark = false;
            while marks.next_if(|m| left <= *m).is_some() {
                at_a_mark = true;
            }
            if at_a_mark {
                left_at(left, false, &w.tris, &w.gone, &w.tri_normal);
            }
            if left <= want {
                break;
            }
            w.around_gen = w.around_gen.wrapping_add(1);
            if w.around_gen == 0 {
                w.around_stamp[..nv].fill(0);
                w.around_gen = 1;
            }
            let agen = w.around_gen;
            w.around.clear();
            for &t in &w.faces[b] {
                for &u in &w.tris[t as usize] {
                    if u != j.to && w.around_stamp[u as usize] != agen {
                        w.around_stamp[u as usize] = agen;
                        w.around.push(u);
                    }
                }
            }
            let (now_b, pb, loss_b) = (w.now[b], self.p[b], w.loss[b]);
            for &v in &w.around {
                let pv = self.p[v as usize];
                let mut all = loss_b;
                all.add(&w.loss[v as usize]);
                let long2 = (pb - pv).len2() as f64;
                let penalty = long2 * long2;
                let cbv = all.at(pv).max(0.0) + penalty * if self.flips(&w.tris, &w.tri_normal, &w.faces[b], j.to, v, pv) { 1.0 } else { SHORT };
                let cvb = all.at(pb).max(0.0) + penalty * if self.flips(&w.tris, &w.tri_normal, &w.faces[v as usize], v, j.to, pb) { 1.0 } else { SHORT };
                let now_v = w.now[v as usize];
                let j_bv = Join::new(cbv, j.to, v, [now_b, now_v]);
                let j_vb = Join::new(cvb, v, j.to, [now_v, now_b]);
                w.heap.push(if j_bv.cheaper(&j_vb) { j_bv } else { j_vb });
            }
            pushes_since_compact += w.around.len();
            if w.heap.len() > (5 * left).max(512) && pushes_since_compact >= w.heap.len() / 2 {
                w.heap.compact(&w.now);
                pushes_since_compact = 0;
            }
        }
        if marks.peek().is_some() {
            left_at(left, true, &w.tris, &w.gone, &w.tri_normal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cheapest_is_joined_first() {
        let costs = [f64::NEG_INFINITY, -2.5, -0.0, 0.0, 1e-300, 1.0, 1.0 + f64::EPSILON, 3e8, f64::INFINITY];
        let all: Vec<Join> = costs.iter().flat_map(|&cost| [(0, 1), (0, 7), (3, 1)].map(|(from, to)| Join { cost, from, to, noted: [0; 2] })).collect();
        for (i, a) in all.iter().enumerate() {
            for (k, b) in all.iter().enumerate() {
                assert_eq!(a.cmp(b), k.cmp(&i), "{} {} {}, {} {} {}", a.cost, a.from, a.to, b.cost, b.from, b.to);
            }
        }
    }

    #[test]
    fn min_heap_matches_exact_order_and_compacts() {
        let mut h = MinHeap::new();
        let mut now = vec![0u32; 16];
        for (c, a, b, n) in [(2.5, 1, 2, [0, 0]), (0.0, 4, 1, [0, 0]), (0.0, 2, 5, [0, 0]), (1.0, 3, 4, [0, 0]), (1.0, 3, 2, [0, 0]), (5.0, 7, 8, [0, 0]), (0.5, 6, 7, [0, 0])] {
            h.push_raw(Join::new(c, a, b, n));
        }
        h.rebuild();
        now[4] = 1;
        h.push(Join::new(0.25, 4, 9, [1, 0]));
        h.compact(&now);
        assert_eq!(h.len(), 6);
        let mut got = vec![];
        while let Some(j) = h.pop_live(&now) {
            got.push((j.cost, j.from, j.to));
        }
        assert_eq!(got, vec![(0.0, 2, 5), (0.25, 4, 9), (0.5, 6, 7), (1.0, 3, 2), (2.5, 1, 2), (5.0, 7, 8)]);
    }
}
