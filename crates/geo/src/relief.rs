//! Changing a finished mesh: refining it where a function of the surface has
//! detail, moving the surface by that function, bending the whole shape.

use crate::mesh::{nearly, Mesh};
use crate::profile::CLOSEST;
use em_base::hash::Map;
use em_base::{par, v3, V3};
use std::array::from_fn;

/// Places on a surface in parallel lists, as relief functions see them.
#[derive(Default)]
pub struct Sites {
    pub p: Vec<V3>,
    pub n: Vec<V3>,
    pub uv: Vec<[f32; 2]>,
    /// Material slot.
    pub slot: Vec<u8>,
}

/// How closely a refined mesh follows a function, in centimetres.
struct Detail {
    /// Longest edge anywhere, so that no feature is overlooked.
    coarse: f32,
    /// Edges are not split below this length.
    fine: f32,
    /// Error left at the middle of an edge.
    error: f32,
}

impl Detail {
    /// These parts of the size of a thing, but no closer than the closest lens
    /// would show: a crumb needs no thousands of triangles.
    fn of(size: f32, [coarse, fine, error]: [f32; 3]) -> Detail {
        Detail { coarse: (size / coarse).max(0.024), fine: (size / fine).max(0.01), error: (size / error).max(CLOSEST) }
    }

    /// The same where the surface may be about so far from its place. Nobody can
    /// tell of a dent where exactly it should be.
    fn within(self, leeway: f32) -> Detail {
        Detail { coarse: self.coarse.max(32.0 * leeway), fine: self.fine.max(24.0 * leeway), error: self.error.max(3.0 * leeway) }
    }
}

/// Refining stops at this many triangles.
const LIMIT: usize = 1_500_000;

/// Every edge once, however many triangles share it. Edge `k` of a triangle
/// runs from corner `k` to the next.
struct Edges {
    ends: Vec<[u32; 2]>,
    of: Vec<[u32; 3]>,
}

/// These pairs of vertices, each of them once, in the order in which they come; and for
/// each that comes which of them it is.
fn once(pairs: impl ExactSizeIterator<Item = [u32; 2]> + Clone, vertices: usize) -> (Vec<[u32; 2]>, Vec<u32>) {
    let pairs = pairs.map(|[a, b]| [a.min(b), a.max(b)]);
    // One bucket per lower end; each holds only a handful of pairs.
    let mut first = vec![0u32; vertices + 1];
    pairs.clone().for_each(|p| first[p[0] as usize + 1] += 1);
    for i in 1..first.len() {
        first[i] += first[i - 1];
    }
    let mut end = first.clone();
    let mut known = vec![(0u32, 0u32); pairs.len()];
    let mut all = vec![];
    let number = |[a, b]: [u32; 2]| {
        let bucket = first[a as usize] as usize..end[a as usize] as usize;
        if let Some(e) = known[bucket.clone()].iter().find(|e| e.0 == b) {
            return e.1;
        }
        all.push([a, b]);
        known[bucket.end] = (b, all.len() as u32 - 1);
        end[a as usize] += 1;
        all.len() as u32 - 1
    };
    let which = pairs.map(number).collect();
    (all, which)
}

impl Edges {
    fn new(tri: &[[u32; 3]], vertices: usize) -> Edges {
        let sides = (0..tri.len() * 3).map(|s| [tri[s / 3][s % 3], tri[s / 3][(s + 1) % 3]]);
        let (ends, of) = once(sides, vertices);
        Edges { ends, of: of.chunks_exact(3).map(|e| [e[0], e[1], e[2]]).collect() }
    }

    /// What they are if all vertices are one that have the same number in `weld`.
    fn welded(&self, weld: &[u32]) -> Edges {
        let (ends, which) = once(self.ends.iter().map(|e| e.map(|i| weld[i as usize])), weld.len());
        Edges { ends, of: self.of.iter().map(|e| e.map(|k| which[k as usize])).collect() }
    }

    /// The two triangles beside each edge, the second `NONE` at a border.
    fn faces(&self) -> Vec<[u32; 2]> {
        let mut faces = vec![[NONE; 2]; self.ends.len()];
        for (t, of) in self.of.iter().enumerate() {
            for &e in of {
                let f = &mut faces[e as usize];
                f[(f[0] != NONE) as usize] = t as u32;
            }
        }
        faces
    }
}

const NONE: u32 = u32::MAX;

/// A mesh being refined. Corners have one vertex per face; `weld` gives all
/// vertices at one place the same number, so that both sides of a crease are
/// split alike and no cracks appear.
struct Refiner<'m> {
    m: &'m mut Mesh,
    weld: Vec<u32>,
    slot: Vec<u8>,
}

impl Refiner<'_> {
    fn new(m: &mut Mesh) -> Refiner<'_> {
        let weld = m.welded(nearly);
        let mut slot = vec![0; m.p.len()];
        // Corners that are yet to come belong to none of them.
        m.springs = Default::default();
        for (t, tri) in m.tri.iter().enumerate() {
            tri.iter().for_each(|&i| slot[i as usize] = m.slot_of(t));
        }
        Refiner { m, weld, slot }
    }

    /// Evaluate `f` halfway between pairs of vertices; a vertex paired with
    /// itself stands for its own place.
    fn halfway<T: Send>(&self, pairs: &[[u32; 2]], f: &(impl Fn(&Sites) -> Vec<T> + Sync)) -> Vec<T> {
        const BLOCK: usize = 4096;
        let m = &*self.m;
        let blocks = par::map(pairs.len().div_ceil(BLOCK), |b| {
            let mut s = Sites::default();
            for &[i, j] in pairs.iter().skip(b * BLOCK).take(BLOCK) {
                let (i, j) = (i as usize, j as usize);
                s.p.push((m.p[i] + m.p[j]) * 0.5);
                s.n.push((m.n[i] + m.n[j]).norm());
                s.uv.push(from_fn(|c| (m.uv[i][c] + m.uv[j][c]) * 0.5));
                s.slot.push(self.slot[i]);
            }
            f(&s)
        });
        blocks.into_iter().flatten().collect()
    }

    /// Split the edges `wanted` picks (given their two ends) and whatever else
    /// keeps triangles well shaped, or will once they are relaxed. Returns the
    /// ends of each vertex this added.
    fn split(&mut self, relaxed: bool, wanted: impl FnOnce(&Self, &[[u32; 2]]) -> Vec<bool>) -> Vec<[u32; 2]> {
        let count = self.m.p.len();
        let edges = Edges::new(&self.m.tri, count);
        let shared = edges.welded(&self.weld);
        let mut cut = vec![false; shared.ends.len()];
        let mut own = wanted(self, &edges.ends);
        let strips = if relaxed { self.strips(&edges, &mut own) } else { vec![false; edges.of.len()] };
        for (e, s) in edges.of.iter().zip(&shared.of) {
            (0..3).for_each(|k| cut[s[k] as usize] |= own[e[k] as usize]);
        }
        // Halving a short side alone makes slivers: where a triangle is
        // split, its longest side is split as well.
        let longest: Vec<u32> = shared.of.iter().map(|e| self.longest(&shared, e)).collect();
        let mut spread = true;
        while spread {
            spread = false;
            for ((e, l), strip) in shared.of.iter().zip(&longest).zip(&strips) {
                if !strip && !cut[*l as usize] && e.iter().any(|&k| cut[k as usize]) {
                    cut[*l as usize] = true;
                    spread = true;
                }
            }
        }

        let mut middle = vec![NONE; edges.ends.len()];
        let mut meet = vec![NONE; shared.ends.len()];
        let mut added = vec![];
        for (e, s) in edges.of.iter().zip(&shared.of) {
            for k in 0..3 {
                let (own, all) = (e[k] as usize, s[k] as usize);
                if cut[all] && middle[own] == NONE {
                    let new = (count + added.len()) as u32;
                    middle[own] = new;
                    meet[all] = meet[all].min(new);
                    added.push(edges.ends[own]);
                    self.weld.push(meet[all]);
                }
            }
        }
        for &[i, j] in &added {
            let (i, j) = (i as usize, j as usize);
            let m = &mut *self.m;
            m.push((m.p[i] + m.p[j]) * 0.5, (m.n[i] + m.n[j]).norm(), from_fn(|c| (m.uv[i][c] + m.uv[j][c]) * 0.5));
            if !m.motion.is_empty() {
                m.motion.push((m.motion[i] + m.motion[j]) * 0.5);
            }
            self.slot.push(self.slot[i]);
        }
        let old = std::mem::take(&mut self.m.tri);
        let slots = std::mem::take(&mut self.m.slot);
        for (t, (v, e)) in old.iter().zip(&edges.of).enumerate() {
            let mid = e.map(|e| middle[e as usize]);
            let on = mid.map(|m| m != NONE);
            let before = self.m.tri.len();
            match on {
                [false, false, false] => self.m.tri.push(*v),
                [true, true, true] => {
                    let ([a, b, c], [x, y, z]) = (*v, mid);
                    self.m.tri.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]);
                }
                _ => {
                    // Rotate so that the first edge is split and, with two
                    // splits, the last one is not.
                    let k = (0..3).find(|&k| on[k] && !on[(k + 2) % 3]).unwrap();
                    let (a, b, c) = (v[k], v[(k + 1) % 3], v[(k + 2) % 3]);
                    let (x, y) = (mid[k], mid[(k + 1) % 3]);
                    if y != NONE {
                        self.m.tri.extend([[a, x, c], [x, b, y], [x, y, c]]);
                    } else {
                        self.m.tri.extend([[a, x, c], [x, b, c]]);
                    }
                }
            }
            if !slots.is_empty() {
                self.m.slot.resize(self.m.slot.len() + self.m.tri.len() - before, slots[t]);
            }
        }
        added
    }

    /// The longest side of a triangle, given its three edges.
    fn longest(&self, edges: &Edges, of: &[u32; 3]) -> u32 {
        let length = |e: u32| {
            let [a, b] = edges.ends[e as usize];
            (self.m.p[a as usize] - self.m.p[b as usize]).len2()
        };
        *of.iter().max_by(|a, b| length(**a).total_cmp(&length(**b)).then(b.cmp(a))).unwrap()
    }

    /// Per edge of the triangles `of` the two beside it when they form one flat
    /// piece, in a moving mesh from beginning to end.
    fn flat(&self, edges: &Edges, of: &[usize]) -> Vec<Option<[usize; 2]>> {
        let m = &*self.m;
        let faces = |s: &f32| -> Vec<V3> { of.iter().map(|&t| m.face_normal(t, *s).norm()).collect() };
        let times: &[f32] = if m.motion.is_empty() { &[0.0] } else { &[0.0, 1.0] };
        let face: Vec<Vec<V3>> = times.iter().map(faces).collect();
        let pair = |&[i, j]: &[u32; 2]| {
            let (i, j) = (i as usize, j as usize);
            let even = || face.iter().all(|n| n[i].dot(n[j]) > 0.99999);
            (j != NONE as usize && even() && m.slot_of(of[i]) == m.slot_of(of[j])).then(|| [of[i], of[j]])
        };
        edges.faces().iter().map(pair).collect()
    }

    /// Two flat triangles whose long sides are to be cut, but not their short
    /// ones, are a piece of a strip: cutting it across takes a vertex on each
    /// side and none on the diagonal between them. Takes the diagonals out of
    /// `cut` and tells which triangles are such.
    fn strips(&self, edges: &Edges, cut: &mut [bool]) -> Vec<bool> {
        let mut strips = vec![false; edges.of.len()];
        let slim: Vec<Option<u32>> = edges
            .of
            .iter()
            .map(|of| (of.iter().filter(|&&e| cut[e as usize]).count() == 2).then(|| self.longest(edges, of)))
            .collect();
        let all: Vec<usize> = (0..edges.of.len()).collect();
        for (e, pair) in self.flat(edges, &all).into_iter().enumerate() {
            if let Some([i, j]) = pair.filter(|p| p.iter().all(|&t| slim[t] == Some(e as u32))) {
                (strips[i], strips[j], cut[e]) = (true, true, false);
            }
        }
        strips
    }

    /// Turn the side two flat triangles share wherever that makes them rounder
    /// (Delaunay). Outlines are filled with slivers, and splitting slivers
    /// yields ever more of them.
    fn relax(&mut self) {
        // Where nothing has turned the last time nothing will, so only what has
        // turned and what lies beside it is looked at again.
        let mut near: Vec<usize> = (0..self.m.tri.len()).collect();
        let mut fresh = vec![true; near.len()];
        loop {
            let tri: Vec<[u32; 3]> = near.iter().map(|&t| self.m.tri[t]).collect();
            let edges = Edges::new(&tri, self.m.p.len());
            let flat = self.flat(&edges, &near);
            let m = &mut *self.m;
            let mut busy = vec![false; m.tri.len()];
            let mut turned = false;
            for (&[a, b], pair) in edges.ends.iter().zip(&flat) {
                let Some([i, j]) = pair.filter(|p| p.iter().any(|&t| fresh[t]) && !p.iter().any(|&t| busy[t])) else { continue };
                let across = |t: usize| *m.tri[t].iter().find(|&&v| v != a && v != b).unwrap_or(&a);
                let (c, d) = (across(i), across(j));
                let sides = |k: u32| {
                    let [a, b, k] = [a, b, k].map(|v| m.p[v as usize]);
                    (a - k, b - k)
                };
                let (at_c, at_d) = (sides(c), sides(d));
                let blunt = |s: &(V3, V3)| s.0.dot(s.1) < 0.0;
                let angle = |s: (V3, V3)| s.0.cross(s.1).len().atan2(s.0.dot(s.1));
                if (blunt(&at_c) || blunt(&at_d)) && angle(at_c) + angle(at_d) > std::f32::consts::PI + 1e-3 {
                    let k = m.tri[i].iter().position(|&v| v == a).unwrap();
                    let (a, b) = if m.tri[i][(k + 1) % 3] == b { (a, b) } else { (b, a) };
                    (m.tri[i], m.tri[j]) = ([a, d, c], [d, b, c]);
                    (busy[i], busy[j], turned) = (true, true, true);
                }
            }
            if !turned {
                break;
            }
            let mut met = vec![false; m.p.len()];
            m.tri.iter().zip(&busy).filter(|t| *t.1).for_each(|(t, _)| t.iter().for_each(|&v| met[v as usize] = true));
            near = (0..m.tri.len()).filter(|&t| m.tri[t].iter().filter(|&&v| met[v as usize]).count() > 1).collect();
            fresh = busy;
        }
    }

    /// Refine until straight edges follow `f`. Returns `f` at every vertex.
    fn follow(&mut self, d: Detail, f: &(impl Fn(&Sites) -> Vec<V3> + Sync)) -> Vec<V3> {
        let long = |r: &Self, e: &[u32; 2], l: f32| (r.m.p[e[0] as usize] - r.m.p[e[1] as usize]).len2() > l * l;
        self.relax();
        while self.m.tri.len() < LIMIT {
            if self.split(true, |r, ends| ends.iter().map(|e| long(r, e, d.coarse)).collect()).is_empty() {
                break;
            }
            self.relax();
        }
        let itself: Vec<[u32; 2]> = (0..self.m.p.len() as u32).map(|i| [i, i]).collect();
        let mut at = self.halfway(&itself, f);
        // Edges between older vertices have been found straight before.
        let mut fresh = 0;
        while self.m.tri.len() < LIMIT {
            let added = self.split(false, |r, ends| {
                let test: Vec<usize> =
                    (0..ends.len()).filter(|&i| ends[i][1] >= fresh && long(r, &ends[i], d.fine)).collect();
                let pairs: Vec<[u32; 2]> = test.iter().map(|&i| ends[i]).collect();
                let mid = r.halfway(&pairs, f);
                let bend = |k: usize| {
                    let [a, b] = pairs[k].map(|i| at[i as usize]);
                    (mid[k] - (a + b) * 0.5).len2()
                };
                let mut cut = vec![false; ends.len()];
                (0..test.len()).filter(|&k| bend(k) > d.error * d.error).for_each(|k| cut[test[k]] = true);
                cut
            });
            if added.is_empty() {
                break;
            }
            fresh = at.len() as u32;
            at.extend(self.halfway(&added, f));
        }
        at
    }
}

/// Solve `(sum of n n^T) x = sum of n h` for the point that lies at height
/// `h` over every plane `n`; directions no plane constrains stay at zero.
/// Double precision, because one or two planes leave the matrix all but
/// singular.
pub(crate) fn meet(planes: impl Iterator<Item = (V3, f32)>) -> V3 {
    let mut m = [[0f64; 3]; 3];
    let mut b = [0f64; 3];
    for (n, h) in planes {
        let n = [n.x, n.y, n.z].map(f64::from);
        for (row, x) in n.iter().enumerate() {
            (0..3).for_each(|k| m[row][k] += x * n[k]);
            b[row] += x * f64::from(h);
        }
    }
    let tiny = 1e-4 * (m[0][0] + m[1][1] + m[2][2]).max(1e-12);
    (0..3).for_each(|k| m[k][k] += tiny);
    let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    // The matrix is symmetric: its rows are also its columns.
    let [x, y, z] = m;
    let all = det(x, y, z);
    v3((det(b, y, z) / all) as f32, (det(x, b, z) / all) as f32, (det(x, y, b) / all) as f32)
}

impl Mesh {
    /// Move the surface outwards by `f` centimetres, refining it first where
    /// the relief has detail that `leeway`, also in centimetres, lets nobody
    /// miss.
    pub fn displace(&mut self, leeway: f32, f: impl Fn(&Sites) -> Vec<f32> + Sync) {
        let size = self.bounds().size().len();
        let mut r = Refiner::new(self);
        let detail = Detail::of(size, [56.0, 700.0, 4000.0]).within(leeway);
        let h = r.follow(detail, &|s: &Sites| f(s).into_iter().map(|h| v3(h, 0.0, 0.0)).collect());
        let weld = r.weld;
        // Faces that meet in an edge each move along their own normal; the
        // edge goes where all of them are satisfied. On a blade that would be
        // far away, so the way is limited like a mitre.
        let mut order: Vec<u32> = (0..weld.len() as u32).collect();
        order.sort_unstable_by_key(|&i| (weld[i as usize], i));
        let mut group: Map<(u32, [i32; 3]), u32> = Map::with_capacity_and_hasher(weld.len(), Default::default());
        let side: Vec<u32> = (0..weld.len())
            .map(|i| {
                let n = self.n[i];
                let flat = [n.x, n.y, n.z].map(|c| (c * 512.0).round() as i32);
                *group.entry((weld[i], flat)).or_insert(i as u32)
            })
            .collect();
        let before = self.facing(&side);
        for g in order.chunk_by(|a, b| weld[*a as usize] == weld[*b as usize]) {
            let shift = meet(g.iter().map(|&i| (self.n[i as usize], h[i as usize].x)));
            let most = 2.0 * g.iter().map(|&i| h[i as usize].x.abs()).fold(0.0, f32::max);
            let shift = shift * (most / shift.len().max(1e-9)).min(1.0);
            g.iter().for_each(|&i| self.p[i as usize] += shift);
        }
        // Faces that shared a normal before the move still share one. It turns
        // with them, and does not become theirs: what is round is made of few.
        let after = self.facing(&side);
        for (i, n) in self.n.iter_mut().enumerate() {
            let k = side[i] as usize;
            let turned = *n + after[k] - before[k];
            if turned.len2() > 1e-12 {
                *n = turned.norm();
            }
        }
    }

    /// Where the faces around each vertex look on average, for those that are
    /// the first of their `side`.
    fn facing(&self, side: &[u32]) -> Vec<V3> {
        let mut sum = vec![V3::ZERO; self.p.len()];
        for (t, tri) in self.tri.iter().enumerate() {
            let n = self.face_normal(t, 0.0).norm();
            for (v, angle) in tri.iter().zip(self.angles(t)) {
                sum[side[*v as usize] as usize] += n * angle;
            }
        }
        sum.iter_mut().filter(|s| s.len2() > 1e-12).for_each(|s| *s = s.norm());
        sum
    }

    /// Bend the shape as a whole, to within `leeway`. `f` gives the new place
    /// of a point and how it changes along x, y and z.
    pub fn warp(&mut self, leeway: f32, f: impl Fn(&Sites) -> Vec<[V3; 4]> + Sync) {
        self.reshape(f, Detail::of(self.bounds().size().len(), [32.0, 400.0, 2000.0]).within(leeway));
    }

    /// The same for what has creases. An edge that runs across one makes it
    /// look sawn, so those are short, but half a millimetre will do.
    pub fn fold(&mut self, leeway: f32, f: impl Fn(&Sites) -> Vec<[V3; 4]> + Sync) {
        let detail = Detail::of(self.bounds().size().len(), [32.0, 900.0, 8000.0]);
        self.reshape(f, Detail { fine: detail.fine.max(0.04), error: detail.error.max(0.0025), ..detail }.within(leeway));
    }

    fn reshape(&mut self, f: impl Fn(&Sites) -> Vec<[V3; 4]> + Sync, detail: Detail) {
        let mut r = Refiner::new(self);
        r.follow(detail, &|s: &Sites| f(s).into_iter().map(|w| w[0]).collect());
        let itself: Vec<[u32; 2]> = (0..r.m.p.len() as u32).map(|i| [i, i]).collect();
        let bent = r.halfway(&itself, &f);
        for (i, [p, x, y, z]) in bent.into_iter().enumerate() {
            let n = self.n[i];
            self.p[i] = p;
            self.n[i] = (y.cross(z) * n.x + z.cross(x) * n.y + x.cross(y) * n.z).norm();
            if let Some(m) = self.motion.get_mut(i) {
                *m = x * m.x + y * m.y + z * m.z;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::closed;
    use crate::shapes;
    use std::f32::consts::TAU;

    /// Edges are numbered as the triangles come by them, also those that are the same only
    /// when both sides of a crease are one.
    #[test]
    fn welded_edges_are_those_of_welded_triangles() {
        let mut m = shapes::rounded_box(v3(2.0, 3.0, 1.0), 0.0, 3);
        m.append(&shapes::lathe(&[(0.0, 0.0), (1.0, 0.0), (1.2, 2.0)], 16));
        let (weld, count) = (m.welded(nearly), m.p.len());
        let edges = Edges::new(&m.tri, count);
        for (t, of) in m.tri.iter().zip(&edges.of) {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                assert_eq!(edges.ends[of[k] as usize], [a.min(b), a.max(b)]);
            }
        }
        let all: std::collections::HashSet<[u32; 2]> = edges.ends.iter().copied().collect();
        assert_eq!(all.len(), edges.ends.len(), "each of them once");
        let one = Edges::new(&m.tri.iter().map(|t| t.map(|i| weld[i as usize])).collect::<Vec<_>>(), count);
        let welded = edges.welded(&weld);
        assert_eq!((&welded.ends, &welded.of), (&one.ends, &one.of));
        assert!(one.ends.len() < edges.ends.len(), "it has creases");
    }

    /// What is round looks round with a relief on it, too, however few its sides.
    #[test]
    fn a_relief_keeps_what_the_surface_was_like() {
        let ball = shapes::sphere(3.0, 24);
        let mut m = ball.clone();
        m.displace(0.0, |s| s.p.iter().map(|p| 0.002 * (p.x * 9.0).sin()).collect());
        assert!(m.p.len() > ball.p.len());
        // A tenth of the turn between two sides, and what the waves add to it.
        let off = m.p.iter().zip(&m.n).map(|(p, n)| p.norm().dot(*n).min(1.0).acos()).fold(0.0, f32::max);
        assert!(off < 0.05, "{off} radians off");
    }

    #[test]
    fn displacement_keeps_a_box_closed_and_refines_only_where_needed() {
        let relief = |s: &Sites| -> Vec<f32> {
            s.p.iter().map(|p| if p.x > 0.0 { (p.x * 40.0).sin() * 0.03 * p.x } else { 0.0 }).collect()
        };
        let mut m = shapes::rounded_box(v3(2.0, 2.0, 2.0), 0.0, 1);
        m.displace(0.0, relief);
        assert!(closed(&m));
        let mut flat = shapes::rounded_box(v3(2.0, 2.0, 2.0), 0.0, 1);
        flat.displace(0.0, |s| vec![0.0; s.p.len()]);
        assert!(m.tri.len() * 2 > flat.tri.len() * 3, "{} vs {}", m.tri.len(), flat.tri.len());
    }

    /// An outline is filled with slivers. When they have been relaxed, no two
    /// that lie flat side by side would be rounder the other way.
    #[test]
    fn nothing_is_left_that_would_be_rounder_turned() {
        let comb: Vec<(f32, f32)> = (0..60).map(|i| (i as f32 * 0.1, if i % 2 == 0 { 0.0 } else { 1.0 + 0.4 * (i as f32).sin() })).collect();
        let outline: Vec<(f32, f32)> = comb.into_iter().chain([(6.0, -1.0), (0.0, -1.0)]).collect();
        let mut m = shapes::extrude(&outline, &[], 0.2, 0.0);
        let mut r = Refiner::new(&mut m);
        let blunt = |r: &Refiner| {
            let (edges, all) = (Edges::new(&r.m.tri, r.m.p.len()), (0..r.m.tri.len()).collect::<Vec<_>>());
            let flat = r.flat(&edges, &all);
            let turned = |(&[a, b], pair): (&[u32; 2], &Option<[usize; 2]>)| {
                let angle = |t: usize| {
                    let k = *r.m.tri[t].iter().find(|&&v| v != a && v != b).unwrap();
                    let [a, b, k] = [a, b, k].map(|v| r.m.p[v as usize]);
                    (a - k).norm().dot((b - k).norm()).acos()
                };
                pair.is_some_and(|p| p.map(angle).iter().sum::<f32>() > std::f32::consts::PI + 2e-3)
            };
            edges.ends.iter().zip(&flat).filter(|e| turned(*e)).count()
        };
        assert!(blunt(&r) > 3, "{}", blunt(&r));
        r.relax();
        assert_eq!(blunt(&r), 0);
    }

    #[test]
    fn a_displaced_box_keeps_its_corners() {
        let mut m = shapes::rounded_box(v3(2.0, 2.0, 2.0), 0.0, 1);
        m.displace(0.0, |s| vec![0.1; s.p.len()]);
        assert!((m.bounds().size() - v3(2.2, 2.2, 2.2)).len() < 1e-3);
        for t in 0..m.tri.len() {
            let f = m.face_normal(t, 0.0).norm();
            assert!(m.tri[t].iter().all(|&i| f.dot(m.n[i as usize]) > 0.999));
        }
    }

    #[test]
    fn relief_on_a_lathe_goes_no_deeper_than_asked() {
        let outline = [[0.0, 0.0], [4.9, 0.0], [5.75, 0.22], [6.02, 0.5], [5.88, 0.78], [5.0, 1.59], [0.0, 1.6]];
        let outline: Vec<(f32, f32)> = crate::profile::spline(&outline, 12).into_iter().map(|[r, y]| (r, y)).collect();
        let mut m = shapes::lathe(&outline, 96);
        m.displace(0.0, |s| vec![0.1; s.p.len()]);
        let off = |p: &V3| {
            let q = v3(p.x.hypot(p.z), p.y, 0.0);
            let side = |s: &[(f32, f32)]| {
                let (a, b) = (v3(s[0].0, s[0].1, 0.0), v3(s[1].0, s[1].1, 0.0));
                let t = ((q - a).dot(b - a) / (b - a).len2()).clamp(0.0, 1.0);
                (a + (b - a) * t - q).len()
            };
            outline.windows(2).map(side).fold(9.0, f32::min)
        };
        let worst = m.p.iter().max_by(|a, b| (off(a) - 0.1).abs().total_cmp(&(off(b) - 0.1).abs())).unwrap();
        assert!((off(worst) - 0.1).abs() < 0.01, "{worst:?} is {} away", off(worst));
    }

    #[test]
    fn a_long_outline_is_refined_into_round_triangles() {
        let outline: Vec<(f32, f32)> = (0..80).map(|i| (TAU * i as f32 / 80.0).sin_cos()).map(|(s, c)| (c * 0.3, s * 1.5)).collect();
        let mut m = shapes::extrude(&outline, &[], 0.03, 0.0);
        let area = |m: &Mesh| (0..m.tri.len()).map(|t| m.face_normal(t, 0.0).len()).sum::<f32>();
        let before = area(&m);
        m.displace(0.0, |s| vec![0.0; s.p.len()]);
        assert!(closed(&m) && (area(&m) / before - 1.0).abs() < 1e-3);
        assert!(m.tri.len() < 13_000, "{} triangles", m.tri.len());
    }

    #[test]
    fn thin_strips_are_cut_across_and_not_lengthwise() {
        // A roll of cloth: its course has far more corners than its length.
        let course: Vec<(f32, f32)> = (0..200).map(|i| (i as f32 * 0.05, 0.4 * (i as f32 * 0.1).sin())).collect();
        let mut m = shapes::band(&course, 10.0, 0.1);
        m.warp(0.0, |s| s.p.iter().map(|&p| [p, V3::X, V3::Y, V3::Z]).collect());
        assert!(closed(&m) && m.tri.len() < 40_000, "{} triangles", m.tri.len());
    }

    #[test]
    fn warping_bends_places_and_normals_together() {
        // A flat strip rolled into an arc of radius 2.
        let mut m = shapes::plane(3.0, 1.0);
        m.warp(0.0, |s| {
            let bend = |p: &V3| {
                let (sn, cs) = (p.x / 2.0).sin_cos();
                [v3(sn * (2.0 + p.y), cs * (2.0 + p.y), p.z), v3(cs, -sn, 0.0), v3(sn, cs, 0.0), V3::Z]
            };
            s.p.iter().map(bend).collect()
        });
        assert!(m.tri.len() > 40);
        for (p, n) in m.p.iter().zip(&m.n) {
            assert!((p.x.hypot(p.y) - 2.0).abs() < 1e-4 && n.dot(v3(p.x, p.y, 0.0).norm()) > 0.9999);
        }
    }
}
