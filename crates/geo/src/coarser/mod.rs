//! Coarser meshes for things seen from afar.
//!
//! Small pieces are thinned and the rest grown so the whole keeps its area
//! and still casts the same shade. Larger pieces lose triangles by joining
//! corners that cost least, never turning a face over and guarding open edges.

mod join;

use crate::mesh::Mesh;
use std::sync::Mutex;
use em_base::{hash, par, V3};
use join::MinHeap;

/// No smaller piece is kept whole; those below this many times the new
/// triangle's area are thinned instead.
pub(super) const LEAST: f32 = 4.0;
/// A part stops losing triangles before it would lose more than this share of
/// its area.
pub(super) const KEPT: f32 = 0.4;
/// Weight of keeping open edges in place, against keeping surfaces flat.
pub(super) const OUTLINE: f64 = 4.0;
/// Slight bias towards shorter edges when everything else is equal.
pub(super) const SHORT: f64 = 1e-3;
const BATCH: usize = 16;
pub(super) const EXTRA: u32 = 1 << 31;
pub(super) type Tri = [u32; 3];

impl Mesh {
    /// As if made from triangles `k` times as wide and `k * k` times fewer.
    /// `lot` decides which of the small parts stay.
    pub fn coarser(&self, k: f32, lot: u64) -> Mesh {
        self.all_coarser(&[k], lot).swap_remove(0)
    }

    /// Build several coarser versions of the same mesh at once, sharing
    /// connectivity analysis and collapsing each connected part in a single
    /// pass through all requested triangle targets.
    pub fn all_coarser(&self, ks: &[f32], lot: u64) -> Vec<Mesh> {
        if ks.is_empty() {
            return vec![];
        }
        if self.tri.is_empty() || ks.iter().all(|&k| k <= 1.0) {
            return vec![self.clone(); ks.len()];
        }
        let area = |t: usize| 0.5 * self.face_normal(t, 0.0).len();
        let (at, unique, raw_parts) = parts(self);
        let part_areas: Vec<f32> = raw_parts.iter().map(|part| part.iter().map(|&t| area(t)).sum()).collect();
        let total_area: f32 = part_areas.iter().sum();

        // For each requested coarsening factor, select the exact same parts
        // and target areas as independent calls, then group requests by part.
        let mut per_part: Vec<Vec<(usize, usize, usize, f32)>> = vec![vec![]; raw_parts.len()];
        let mut level_counts = vec![0usize; ks.len()];
        for (m, &k) in ks.iter().enumerate() {
            if k <= 1.0 {
                continue;
            }
            let unit = (k * k * total_area / self.tri.len() as f32).max(1e-20);
            let least = LEAST * unit;
            let (mut small, mut large): (Vec<(usize, f32)>, Vec<(usize, f32)>) = (vec![], vec![]);
            for (p, &own) in part_areas.iter().enumerate() {
                if own < least {
                    small.push((p, own));
                } else {
                    large.push((p, own));
                }
            }
            let mut slot = 0usize;
            for &(p, own) in &large {
                per_part[p].push((m, slot, (own / unit) as usize, own));
                slot += 1;
            }
            let all: f32 = small.iter().map(|s| s.1).sum();
            let stay = ((all / least).round() as u32).max(large.is_empty() as u32);
            let (share, mut passed, mut sent) = (all / stay.max(1) as f32, 0.0, 0);
            for &(p, own) in &small {
                passed += own;
                if sent < stay && passed >= (sent as f32 + hash::unit(hash::combine64(lot, sent as u64) as u32)) * share {
                    sent += 1;
                    per_part[p].push((m, slot, LEAST as usize, share));
                    slot += 1;
                }
            }
            level_counts[m] = slot;
        }

        let active_parts: Vec<usize> = (0..raw_parts.len()).filter(|&p| !per_part[p].is_empty()).collect();
        let batches = active_parts.len().div_ceil(BATCH);
        let done: Vec<Mutex<Vec<(usize, usize, Part<'_>)>>> = (0..batches).map(|_| Mutex::new(vec![])).collect();
        par::for_each_init(
            batches,
            || Worker::new(unique),
            |w, b| {
                let these = &active_parts[b * BATCH..((b + 1) * BATCH).min(active_parts.len())];
                let mut batch = Vec::with_capacity(these.len());
                for &p_idx in these {
                    let reqs = &per_part[p_idx];
                    let part = Part::new(self, &raw_parts[p_idx], &at, w);
                    let built = part.fewer_many(reqs, w);
                    for ((m, slot, _, area), mut sub) in reqs.iter().copied().zip(built) {
                        sub = sub.covering(area, &mut w.used);
                        batch.push((m, slot, sub));
                    }
                }
                *done[b].lock().unwrap() = batch;
            },
        );

        let mut by_level: Vec<Vec<Option<Part<'_>>>> = level_counts.iter().map(|&n| (0..n).map(|_| None).collect()).collect();
        for m in done {
            for (level, slot, part) in m.into_inner().unwrap() {
                by_level[level][slot] = Some(part);
            }
        }

        let mut remap = vec![0u32; self.p.len()];
        let mut stamp = vec![0u32; self.p.len()];
        let mut gen = 0u32;
        ks.iter()
            .enumerate()
            .map(|(m, &k)| {
                if k <= 1.0 {
                    return self.clone();
                }
                let parts_m = &by_level[m];
                let total_tris: usize = parts_m.iter().map(|p| p.as_ref().map_or(0, |p| p.tri.len())).sum();
                let mut out = Mesh::default();
                out.tri.reserve(total_tris);
                out.p.reserve(total_tris);
                out.n.reserve(total_tris);
                out.uv.reserve(total_tris);
                if !self.slot.is_empty() {
                    out.slot.reserve(total_tris);
                }
                for p in parts_m.iter().flatten() {
                    gen = gen.wrapping_add(1);
                    if gen == 0 {
                        stamp.fill(0);
                        gen = 1;
                    }
                    p.append_to(&mut out, &mut stamp, &mut remap, gen);
                }
                out
            })
            .collect()
    }
}

/// Scratch buffers reused across all connected parts coarsened on one worker.
struct Worker {
    stamp: Vec<u32>,
    local: Vec<u32>,
    gen: u32,
    loss: Vec<Loss>,
    faces: Vec<Vec<u32>>,
    fa_scratch: Vec<u32>,
    side_first: Vec<u32>,
    side_cur: Vec<u32>,
    side_data: Vec<(u32, u32)>,
    heap: MinHeap,
    tris: Vec<Tri>,
    now: Vec<u32>,
    gone: Vec<bool>,
    /// Face normal and `0.01 * normal.len2()` cached per triangle during `join`.
    tri_normal: Vec<(V3, f32)>,
    around: Vec<u32>,
    around_stamp: Vec<u32>,
    around_gen: u32,
    used: Vec<u32>,
}

impl Worker {
    fn new(unique: usize) -> Worker {
        Worker {
            stamp: vec![0; unique],
            local: vec![0; unique],
            gen: 0,
            loss: vec![],
            faces: vec![],
            fa_scratch: vec![],
            side_first: vec![],
            side_cur: vec![],
            side_data: vec![],
            heap: MinHeap::new(),
            tris: vec![],
            now: vec![],
            gone: vec![],
            tri_normal: vec![],
            around: vec![],
            around_stamp: vec![],
            around_gen: 0,
            used: vec![],
        }
    }
}
/// Triangles that hang together by their edges, along with the welded vertex
/// index of every corner so parts need not re-hash positions.
pub(super) fn parts(m: &Mesh) -> (Vec<u32>, usize, Vec<Vec<usize>>) {
    let (at, unique) = welded(m);
    let nt = m.tri.len();
    let mut first = vec![0u32; unique + 1];
    for c in &m.tri {
        let [a, b, c] = c.map(|i| at[i as usize]);
        first[a.min(b) as usize + 1] += 1;
        first[b.min(c) as usize + 1] += 1;
        first[c.min(a) as usize + 1] += 1;
    }
    for i in 0..unique {
        first[i + 1] += first[i];
    }
    let mut end = first.clone();
    let mut known = vec![(0u32, 0u32); nt * 3];
    let mut root: Vec<u32> = (0..nt as u32).collect();
    pub(super) fn find(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    for (t, c) in m.tri.iter().enumerate() {
        let [a, b, c] = c.map(|i| at[i as usize]);
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let (lo, hi) = (u.min(v), u.max(v));
            let s = first[lo as usize] as usize;
            let e = end[lo as usize] as usize;
            if let Some(&(_, other)) = known[s..e].iter().find(|&&(k, _)| k == hi) {
                let (ra, rb) = (find(&mut root, t as u32), find(&mut root, other));
                root[ra.max(rb) as usize] = ra.min(rb);
            } else {
                known[e] = (hi, t as u32);
                end[lo as usize] = e as u32 + 1;
            }
        }
    }
    let mut remap = vec![u32::MAX; nt];
    let mut out: Vec<Vec<usize>> = vec![];
    for t in 0..nt {
        let r = find(&mut root, t as u32) as usize;
        let idx = if remap[r] == u32::MAX {
            let id = out.len() as u32;
            remap[r] = id;
            out.push(vec![]);
            id as usize
        } else {
            remap[r] as usize
        };
        out[idx].push(t);
    }
    (at, unique, out)
}

/// One number for all vertices in the same place, and how many places there are.
fn welded(m: &Mesh) -> (Vec<u32>, usize) {
    let n = m.p.len();
    let cap = (n * 2).next_power_of_two().max(16);
    let mask = cap - 1;
    let mut table = vec![u32::MAX; cap];
    let mut keys: Vec<[u32; 3]> = Vec::with_capacity(n);
    let mut at = Vec::with_capacity(n);
    for p in &m.p {
        let key = [(p.x + 0.0).to_bits(), (p.y + 0.0).to_bits(), (p.z + 0.0).to_bits()];
        let h = hash::combine64(key[0] as u64 | ((key[1] as u64) << 32), key[2] as u64);
        let mut slot = h as usize & mask;
        loop {
            let cur = table[slot];
            if cur == u32::MAX {
                let id = keys.len() as u32;
                keys.push(key);
                table[slot] = id;
                at.push(id);
                break;
            }
            if keys[cur as usize] == key {
                at.push(cur);
                break;
            }
            slot = (slot + 1) & mask;
        }
    }
    (at, keys.len())
}

/// Sum of the squared distances to some planes, by where one is.
#[derive(Copy, Clone, Default)]
pub(super) struct Loss([f64; 10]);

impl Loss {
    pub(super) fn plane(n: V3, p: V3, weight: f64) -> Loss {
        let [a, b, c, x, y, z] = [n.x, n.y, n.z, p.x, p.y, p.z].map(|v| v as f64);
        let d = -(a * x + b * y + c * z);
        Loss([a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d].map(|v| v * weight))
    }

    pub(super) fn add(&mut self, o: &Loss) {
        self.0.iter_mut().zip(o.0).for_each(|(a, b)| *a += b);
    }

    pub(super) fn at(&self, p: V3) -> f64 {
        let ([x, y, z], q) = ([p.x, p.y, p.z].map(|v| v as f64), &self.0);
        let cross = q[1] * x * y + q[2] * x * z + q[3] * x + q[5] * y * z + q[6] * y + q[8] * z;
        q[0] * x * x + q[4] * y * y + q[7] * z * z + 2.0 * cross + q[9]
    }
}

#[derive(Clone)]
struct Part<'a> {
    pub(super) mesh: &'a Mesh,
    pub(super) p: Vec<V3>,
    pub(super) first_v: Vec<u32>,
    /// `(corner, vertex)` pairs sorted by `corner` for creased corners.
    pub(super) extra_v: Vec<(u32, u32)>,
    /// Which triangle of the mesh each was, and its corners.
    pub(super) tri: Vec<(usize, Tri)>,
}

impl Part<'_> {
    fn new<'a>(mesh: &'a Mesh, of: &[usize], at: &[u32], w: &mut Worker) -> Part<'a> {
        w.gen = w.gen.wrapping_add(1);
        if w.gen == 0 {
            w.stamp.fill(0);
            w.gen = 1;
        }
        let gen = w.gen;
        let est = of.len().min(mesh.p.len());
        let mut part = Part {
            mesh,
            p: Vec::with_capacity(est),
            first_v: Vec::with_capacity(est),
            extra_v: vec![],
            tri: Vec::with_capacity(of.len()),
        };
        for &t in of {
            let corner = mesh.tri[t].map(|v| {
                let g = at[v as usize] as usize;
                if w.stamp[g] == gen {
                    let id = w.local[g];
                    let first = part.first_v[id as usize] & !EXTRA;
                    if first != v {
                        part.first_v[id as usize] |= EXTRA;
                        part.extra_v.push((id, v));
                    }
                    id
                } else {
                    let id = part.p.len() as u32;
                    w.stamp[g] = gen;
                    w.local[g] = id;
                    part.p.push(mesh.p[v as usize]);
                    part.first_v.push(v);
                    id
                }
            });
            if corner[0] != corner[1] && corner[1] != corner[2] && corner[2] != corner[0] {
                part.tri.push((t, corner));
            }
        }
        if !part.extra_v.is_empty() {
            part.extra_v.sort_unstable();
            part.extra_v.dedup();
        }
        part
    }

    /// Twice its area along the normal of a triangle.
    #[inline(always)]
    fn normal(&self, c: Tri) -> V3 {
        let [a, b, c] = c.map(|i| self.p[i as usize]);
        (b - a).cross(c - a)
    }

    fn area(&self, tri: &[(usize, Tri)]) -> f32 {
        tri.iter().map(|t| 0.5 * self.normal(t.1).len()).sum()
    }

    /// Join corners until no more than `want` triangles are left, or two, four
    /// or more times as many if it would collapse with fewer.
    /// others.
    fn covering(mut self, area: f32, used: &mut Vec<u32>) -> Self {
        used.clear();
        used.extend(self.tri.iter().flat_map(|t| t.1));
        used.sort_unstable();
        used.dedup();
        // What is bent does not grow quite as told.
        for _ in 0..3 {
            self.grow(area / self.area(&self.tri).max(1e-20), 2.0 * area.sqrt(), used);
        }
        self
    }

    /// Pack the triangles incident to `center` contiguously for fast repeated
    /// fold-over tests across all neighbours of `center`.
    #[inline(always)]
    /// Cover `by` times the area: by width first, and by length as well once it
    /// is as wide as long. It does not grow beyond a size of `most`.
    fn grow(&mut self, by: f32, most: f32, used: &[u32]) {
        let p = |i: &u32| self.p[*i as usize];
        let middle = used.iter().map(p).fold(V3::ZERO, |m, q| m + q) / used.len().max(1) as f32;
        let farthest = |from: V3| used.iter().map(p).max_by(|a, b| (*a - from).len2().total_cmp(&(*b - from).len2())).unwrap_or(from);
        let end = farthest(middle);
        let along = farthest(end) - end;
        let (long, way) = (along.len(), along.norm());
        let wide = 2.0 * used.iter().map(p).map(|q| (q - middle).cross(way).len()).fold(0.0, f32::max);
        if long <= 0.0 || wide <= 0.0 {
            return;
        }
        let (across, length) = if wide * by <= long {
            (by, 1.0)
        } else {
            let both = (long * wide * by).sqrt();
            (both / wide, both / long)
        };
        let (across, length) = (across.min((most / wide).max(1.0)), length.min((most / long).max(1.0)));
        for &i in used {
            let d = self.p[i as usize] - middle;
            let up = way * d.dot(way);
            self.p[i as usize] = middle + up * length + (d - up) * across;
        }
    }

    /// Each corner takes the vertex whose normal suits its triangle best.
    fn append_to(&self, out: &mut Mesh, stamp: &mut [u32], remap: &mut [u32], gen: u32) {
        let m = self.mesh;
        for &(t, c) in &self.tri {
            let any_extra = c.iter().any(|&i| self.first_v[i as usize] & EXTRA != 0);
            let n = if any_extra { self.normal(c) } else { V3::ZERO };
            let corners = c.map(|i| {
                let raw = self.first_v[i as usize];
                let mut best_v = raw & !EXTRA;
                if raw & EXTRA != 0 {
                    let mut best_dot = m.n[best_v as usize].dot(n);
                    let start = self.extra_v.partition_point(|&(corner, _)| corner < i);
                    for &(corner, cand) in &self.extra_v[start..] {
                        if corner != i {
                            break;
                        }
                        let d = m.n[cand as usize].dot(n);
                        if d.total_cmp(&best_dot).is_ge() {
                            best_dot = d;
                            best_v = cand;
                        }
                    }
                }
                let v = best_v as usize;
                if stamp[v] == gen {
                    remap[v]
                } else {
                    let id = out.push(self.p[i as usize], m.n[v], m.uv[v]);
                    stamp[v] = gen;
                    remap[v] = id;
                    id
                }
            });
            out.tri.push(corners);
            if !m.slot.is_empty() {
                out.slot.push(m.slot_of(t));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;
    use em_base::{v3, Xf};

    fn area(m: &Mesh) -> f32 {
        m.measure(&Xf::ID).1
    }

    /// Fewer triangles by the square, and about as much to be seen.
    #[test]
    fn covers_as_much_with_less() {
        let ball = shapes::sphere(5.0, 32);
        let mut rod = shapes::rounded_box(v3(0.5, 40.0, 0.5), 0.2, 3);
        rod.append(&ball);
        for (name, m) in [("ball", &ball), ("rod and ball", &rod)] {
            for k in [2.0, 4.0, 8.0] {
                let c = m.coarser(k, 1);
                let fewer = m.tri.len() as f32 / c.tri.len() as f32;
                assert!((0.7 * k * k..1.5 * k * k).contains(&fewer), "{name} {k}: {} of {}", c.tri.len(), m.tri.len());
                let (a, b) = (area(m), area(&c));
                assert!((a - b).abs() < 0.08 * a, "{name} {k}: {a} {b}");
                let (a, b) = (m.bounds(), c.bounds());
                assert!((a.size() - b.size()).len() < 0.25 * a.size().len(), "{name} {k}: {a:?} {b:?}");
            }
        }
    }

    /// What is as thin as a line neither vanishes nor bursts.
    #[test]
    fn thin_things_stay_thin() {
        let mut flower = Mesh::default();
        for (size, at) in [(v3(0.12, 7.0, 0.12), 7.0), (v3(0.5, 0.01, 0.3), 14.0), (v3(1e-4, 3.0, 1e-4), 3.0), (v3(0.5, 0.5, 0.5), 14.0)] {
            let mut part = shapes::sphere(1.0, 16);
            part.transform(&(Xf::translate(v3(0.0, at, 0.0)) * Xf::scale(size)));
            flower.append(&part);
        }
        let whole = area(&flower);
        for k in [1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 16.0, 100.0] {
            let c = flower.coarser(k, 1);
            assert!((0.5..1.7).contains(&(area(&c) / whole)), "{k}: {} of {whole}", area(&c));
            let (a, b) = (flower.bounds(), c.bounds());
            let more = (a.lo - b.lo).max(b.hi - a.hi).max_comp();
            assert!(more < 2.0 * (k * k * LEAST * whole / flower.tri.len() as f32).sqrt(), "{k}: {b:?}");
        }
    }

    /// Of many leaves some stay, spread over the whole, and grow.
    #[test]
    fn leaves_are_left_out_evenly() {
        let mut leaf = Mesh::default();
        for k in 0..5 {
            for x in [-0.5, 0.5] {
                leaf.push(v3(x, k as f32, 0.1 * (k * k) as f32), V3::Z, [x, k as f32]);
            }
        }
        (0..4).for_each(|k| leaf.quad(2 * k, 2 * k + 1, 2 * k + 3, 2 * k + 2));
        let mut tree = Mesh::default();
        for i in 0..400 {
            let mut one = leaf.clone();
            one.transform(&(Xf::translate(v3((i % 20) as f32 * 9.0, (i / 20) as f32 * 9.0, 0.0)) * Xf::rotate(V3::Y, i as f32)));
            tree.append(&one);
        }
        let c = tree.coarser(4.0, 1);
        assert!((49..=51).contains(&(c.tri.len() / 4)), "every eighth leaf, of four triangles: {}", c.tri.len());
        assert!((area(&c) - area(&tree)).abs() < 0.03 * area(&tree));
        let mean = |m: &Mesh| m.p.iter().fold(V3::ZERO, |a, b| a + *b) / m.p.len() as f32;
        assert!((mean(&c) - mean(&tree)).len() < 6.0, "{:?} {:?}", mean(&c), mean(&tree));
        assert_eq!(c.p, tree.coarser(4.0, 1).p, "the same every time");
    }

    /// The middle of a sheet can go to its rim, and what is halfway along a side to a corner:
    /// nothing is lost. The other way round some of the sheet would go with it.
    #[test]
    fn a_sheet_loses_nothing_to_its_rim() {
        let mut sheet = Mesh::default();
        for k in 0..9 {
            sheet.push(v3((k % 3) as f32, 0.0, (k / 3) as f32), V3::Y, [0.0; 2]);
        }
        [0, 1, 3, 4].into_iter().for_each(|a| sheet.quad(a, a + 3, a + 4, a + 1));
        let (at, unique, raw) = parts(&sheet);
        let mut w = Worker::new(unique);
        let part = Part::new(&sheet, &raw[0], &at, &mut w);
        let reqs = [(0, 0, 6, 4.0), (0, 1, 4, 4.0), (0, 2, 2, 4.0)];
        for ((_, _, want, _), got) in reqs.into_iter().zip(part.fewer_many(&reqs, &mut w)) {
            assert!(got.tri.len() <= want, "{want}: {}", got.tri.len());
            assert_eq!(got.area(&got.tri), 4.0, "{want}");
        }
    }

    /// Corners are joined once for all of them, and each is what it would be by itself.
    #[test]
    fn several_at_once_are_what_each_is_alone() {
        let mut m = shapes::sphere(5.0, 24);
        m.append(&shapes::rounded_box(v3(0.5, 12.0, 0.5), 0.2, 3));
        for k in 0..60 {
            let mut crumb = shapes::sphere(0.3, 6);
            crumb.transform(&Xf::translate(v3((k % 8) as f32, 9.0, (k / 8) as f32)));
            m.append(&crumb);
        }
        m.slot = (0..m.tri.len()).map(|t| (t % 3) as u8).collect();
        let ks = [3.0, 1.0, 2.0, 11.0, 5.0, 3.0];
        for (k, c) in ks.iter().zip(m.all_coarser(&ks, 9)) {
            let alone = m.coarser(*k, 9);
            assert_eq!((c.p, c.n, c.uv, c.tri, c.slot), (alone.p, alone.n, alone.uv, alone.tri, alone.slot), "{k}");
        }
        assert_eq!(m.all_coarser(&[1.0, 0.5], 9).iter().map(|c| c.tri.len()).collect::<Vec<_>>(), [m.tri.len(); 2]);
    }
}
