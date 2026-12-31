//! Indexed triangle meshes.

use crate::Spring;
use em_base::hash::{self, Map};
use em_base::{Aabb, Xf, V3};
use std::array::from_fn;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub p: Vec<V3>,
    /// Shading normals, one per vertex.
    pub n: Vec<V3>,
    /// Surface coordinates in centimetres where the generator can manage it.
    pub uv: Vec<[f32; 2]>,
    pub tri: Vec<[u32; 3]>,
    /// Material slot per triangle; empty means slot 0 everywhere.
    pub slot: Vec<u8>,
    /// How far each vertex travels while the shutter is open, starting from
    /// `p`: one entry per vertex, or empty for a mesh that keeps its shape.
    pub motion: Vec<V3>,
    /// What in it gives way to the wind. Lost when it is cut or refined.
    pub springs: Arc<Vec<Spring>>,
}

const NONE: u32 = u32::MAX;

/// What is in the very same place.
pub(crate) fn exactly(p: V3) -> [u32; 3] {
    [p.x, p.y, p.z].map(|c| (c + 0.0).to_bits())
}

/// What is in the same place but for rounding.
pub(crate) fn nearly(p: V3) -> [u32; 3] {
    exactly(p.map(|c| (c * 1e4).round()))
}

impl Mesh {
    /// The most triangles that one shape has: what grows piece by piece ends
    /// there.
    pub const MOST: usize = 4_000_000;

    pub fn is_full(&self) -> bool {
        self.tri.len() >= Mesh::MOST
    }

    /// For every vertex the number of the first one in the same place.
    pub(crate) fn welded(&self, place: impl Fn(V3) -> [u32; 3]) -> Vec<u32> {
        let mut seen: Map<[u32; 3], u32> = Map::with_capacity_and_hasher(self.p.len(), Default::default());
        self.p.iter().zip(0..).map(|(p, i)| *seen.entry(place(*p)).or_insert(i)).collect()
    }

    /// Stands for one that would come to more than that.
    pub fn full() -> Mesh {
        Mesh { tri: vec![[0; 3]; Mesh::MOST], ..Mesh::default() }
    }

    /// Extent over the whole shutter interval.
    pub fn bounds(&self) -> Aabb {
        let mut b = Aabb::EMPTY;
        self.p.iter().for_each(|&p| b.grow(p));
        self.p.iter().zip(&self.motion).for_each(|(&p, &m)| b.grow(p + m));
        b
    }

    pub fn push(&mut self, p: V3, n: V3, uv: [f32; 2]) -> u32 {
        self.p.push(p);
        self.n.push(n);
        self.uv.push(uv);
        self.p.len() as u32 - 1
    }

    pub fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri.push([a, b, c]);
        self.tri.push([a, c, d]);
    }

    /// The same corners joined in the same way as in `o`, wherever they are?
    pub fn is_built_like(&self, o: &Mesh) -> bool {
        self.p.len() == o.p.len() && self.tri == o.tri
    }

    /// A number for all there is to it: for one that differs anywhere it is
    /// another number.
    pub fn key(&self) -> u64 {
        let all = [&self.p, &self.n, &self.motion].into_iter().flatten().flat_map(|v| [v.x, v.y, v.z]);
        let all = all.chain(self.uv.iter().flatten().copied()).chain(self.springs.iter().flat_map(Spring::numbers)).map(f32::to_bits);
        let all = all.chain(self.tri.iter().flatten().copied()).chain(self.slot.iter().map(|s| *s as u32));
        all.fold(self.p.len() as u64, |key, n| hash::combine64(key, n as u64))
    }

    pub fn slot_of(&self, t: usize) -> u8 {
        self.slot.get(t).copied().unwrap_or(0)
    }

    pub fn transform(&mut self, m: &Xf) {
        let inv = m.inverse();
        self.p.iter_mut().for_each(|p| *p = m.point(*p));
        self.motion.iter_mut().for_each(|v| *v = m.vector(*v));
        self.n.iter_mut().for_each(|n| *n = inv.normal_by_inverse(*n).norm());
        if !self.springs.is_empty() {
            self.springs = Arc::new(self.springs.iter().map(|s| s.transformed(m)).collect());
        }
        if m.det() < 0.0 {
            self.tri.iter_mut().for_each(|t| t.swap(1, 2));
        }
    }

    pub fn append(&mut self, o: &Mesh) {
        if !(self.slot.is_empty() && o.slot.is_empty()) {
            self.slot.resize(self.tri.len(), 0);
            self.slot.extend((0..o.tri.len()).map(|t| o.slot_of(t)));
        }
        let base = self.p.len() as u32;
        if !(self.motion.is_empty() && o.motion.is_empty()) {
            self.motion.resize(self.p.len(), V3::ZERO);
            self.motion.extend_from_slice(&o.motion);
            self.motion.resize(self.p.len() + o.p.len(), V3::ZERO);
        }
        if !o.springs.is_empty() {
            let before = self.springs.len() as u32;
            Arc::make_mut(&mut self.springs).extend(o.springs.iter().map(|s| s.after(base, before)));
        }
        self.p.extend_from_slice(&o.p);
        self.n.extend_from_slice(&o.n);
        self.uv.extend_from_slice(&o.uv);
        self.tri.extend(o.tri.iter().map(|t| t.map(|i| i + base)));
    }

    /// The triangles that `keep` picks by their numbers, and their corners.
    pub fn part(&self, keep: impl Fn(usize) -> bool) -> Mesh {
        let mut to = vec![NONE; self.p.len()];
        let mut out = Mesh::default();
        for t in (0..self.tri.len()).filter(|&t| keep(t)) {
            let tri = self.tri[t].map(|i| {
                let k = i as usize;
                if to[k] == NONE {
                    to[k] = out.push(self.p[k], self.n[k], self.uv[k]);
                    out.motion.extend(self.motion.get(k));
                }
                to[k]
            });
            out.tri.push(tri);
            out.slot.extend(self.slot.get(t));
        }
        out
    }

    /// Corners of triangle `t` at shutter time `s` in [0, 1].
    #[inline(always)]
    pub fn corners(&self, t: usize, s: f32) -> [V3; 3] {
        self.tri[t].map(|i| match self.motion.get(i as usize) {
            Some(&m) => self.p[i as usize] + m * s,
            None => self.p[i as usize],
        })
    }

    /// Normal of triangle `t` at shutter time `s`, as long as twice its area.
    pub fn face_normal(&self, t: usize, s: f32) -> V3 {
        let [a, b, c] = self.corners(t, s);
        (b - a).cross(c - a)
    }

    /// Volume it encloses, if it is closed, and surface, as large as `m`
    /// makes it.
    pub fn measure(&self, m: &Xf) -> (f32, f32) {
        let (mut volume, mut area) = (0.0f64, 0.0f64);
        for t in 0..self.tri.len() {
            let [a, b, c] = self.corners(t, 0.0).map(|p| m.vector(p));
            volume += (a.dot(b.cross(c)) / 6.0) as f64;
            area += (0.5 * (b - a).cross(c - a).len()) as f64;
        }
        (volume.abs() as f32, area as f32)
    }

    /// Angle at corner `k` of a triangle: its say in the normal there.
    pub fn corner_angle(&self, t: usize, k: usize) -> f32 {
        let q = self.tri[t].map(|i| self.p[i as usize]);
        let (a, b) = ((q[(k + 1) % 3] - q[k]).norm(), (q[(k + 2) % 3] - q[k]).norm());
        a.dot(b).clamp(-1.0, 1.0).acos()
    }

    /// Recompute vertex normals, splitting vertices where neighbouring faces
    /// meet at more than `crease` radians. Coincident vertices are treated as
    /// one, so generators need not weld.
    pub fn smooth(&mut self, crease: f32) {
        let weld = self.welded(nearly);
        // The corners in each place one after the other.
        let place = |c: usize| weld[self.tri[c / 3][c % 3] as usize] as usize;
        let corners = 0..self.tri.len() * 3;
        let mut start = vec![0u32; self.p.len() + 1];
        corners.clone().for_each(|c| start[place(c) + 1] += 1);
        (1..start.len()).for_each(|i| start[i] += start[i - 1]);
        let (mut end, mut all) = (start.clone(), vec![0u32; corners.len()]);
        for c in corners.clone() {
            let at = &mut end[place(c)];
            all[*at as usize] = c as u32;
            *at += 1;
        }
        let face: Vec<V3> = (0..self.tri.len()).map(|t| self.face_normal(t, 0.0).norm()).collect();
        // What each of them has to say about the normals around it.
        let say: Vec<V3> = corners.map(|c| face[c / 3] * self.corner_angle(c / 3, c % 3)).collect();
        let cos = crease.cos();
        let mut normal = vec![V3::ZERO; all.len()];
        for g in start.windows(2).map(|w| &all[w[0] as usize..w[1] as usize]) {
            for &c in g {
                let f = face[c as usize / 3];
                let mut n = V3::ZERO;
                for &other in g {
                    if f.dot(face[other as usize / 3]) >= cos {
                        n += say[other as usize];
                    }
                }
                normal[c as usize] = if n.len2() > 1e-20 { n.norm() } else { f };
            }
        }
        // Re-index: one vertex per distinct (old vertex, normal).
        let mut out = Mesh { slot: std::mem::take(&mut self.slot), ..Mesh::default() };
        // The last that was made of each old vertex, and the one made of the same before it.
        let (mut last, mut before): (Vec<u32>, Vec<(u32, [i32; 3])>) = (vec![NONE; self.p.len()], vec![]);
        for (t, tri) in self.tri.iter().enumerate() {
            let new = from_fn(|k| {
                let (v, n) = (tri[k] as usize, normal[t * 3 + k]);
                let q = [n.x, n.y, n.z].map(|c| (c * 1024.0).round() as i32);
                let mut i = last[v];
                while i != NONE && before[i as usize].1 != q {
                    i = before[i as usize].0;
                }
                if i == NONE {
                    i = out.push(self.p[v], n, self.uv[v]);
                    out.motion.extend(self.motion.get(v));
                    before.push((last[v], q));
                    last[v] = i;
                }
                i
            });
            out.tri.push(new);
        }
        *self = out;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::shapes;
    use em_base::v3;
    use std::collections::HashMap;

    /// Every corner gets the normal of the faces around it that it goes on into, however
    /// many vertices there are in its place, and corners share a vertex where they share that.
    #[test]
    fn normals_are_those_of_all_faces_that_go_on_into_each_other() {
        const CREASE: f32 = 0.6;
        let mut m = shapes::lathe(&[(0.0, 0.0), (1.0, 0.0), (1.2, 2.0), (1.0, 2.6), (0.0, 2.7)], 14);
        m.append(&shapes::rounded_box(v3(2.0, 1.0, 1.5), 0.2, 2));
        m.motion = m.p.iter().map(|p| v3(p.y, 0.0, 1.0)).collect();
        m.slot = (0..m.tri.len()).map(|t| (t % 5) as u8).collect();
        let old = m.clone();
        m.smooth(CREASE);
        assert_eq!((m.tri.len(), &m.slot, m.motion.len()), (old.tri.len(), &old.slot, m.p.len()));
        let corners = || (0..old.tri.len()).flat_map(|t| (0..3).map(move |k| (t, k)));
        let face = |t: usize| old.face_normal(t, 0.0).norm();
        let mut made = std::collections::BTreeSet::new();
        for (t, k) in corners() {
            let (v, was) = (m.tri[t][k] as usize, old.tri[t][k] as usize);
            assert_eq!((m.p[v], m.uv[v], m.motion[v]), (old.p[was], old.uv[was], old.motion[was]));
            let mut n = V3::ZERO;
            for (t2, k2) in corners().filter(|&(t2, k2)| (old.p[old.tri[t2][k2] as usize] - old.p[was]).len() < 1e-5) {
                if face(t).dot(face(t2)) >= CREASE.cos() {
                    n += face(t2) * old.corner_angle(t2, k2);
                }
            }
            assert!((m.n[v] - n.norm()).len() < 2e-3, "corner {k} of {t}");
            made.insert((was, exactly(m.n[v].map(|c| (c * 1024.0).round()))));
        }
        assert_eq!(made.len(), m.p.len(), "one vertex for each place and normal");
    }

    /// Volume by the divergence theorem, positive where faces point outwards.
    pub(crate) fn volume(m: &Mesh) -> f32 {
        let one = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| m.p[i as usize]);
            a.dot(b.cross(c)) as f64 / 6.0
        };
        m.tri.iter().map(one).sum::<f64>() as f32
    }

    /// Whether every edge, matched by where it lies, is used as often one way as
    /// the other.
    pub(crate) fn closed(m: &Mesh) -> bool {
        let key = |p: V3| [p.x, p.y, p.z].map(|c| (c * 1e3).round() as i32);
        let mut edges: HashMap<([i32; 3], [i32; 3]), i32> = HashMap::new();
        for t in &m.tri {
            for k in 0..3 {
                let (a, b) = (key(m.p[t[k] as usize]), key(m.p[t[(k + 1) % 3] as usize]));
                if a != b {
                    *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
                }
            }
        }
        edges.values().all(|&c| c == 0)
    }

    #[test]
    fn a_mesh_is_known_by_all_there_is_to_it() {
        let mut m = shapes::sphere(1.0, 8);
        m.slot = vec![0; m.tri.len()];
        assert_eq!(m.clone().key(), m.key());
        let changes: [fn(&mut Mesh); 7] = [
            |m| m.p[3].x += 0.1,
            |m| m.n[3].y += 0.1,
            |m| m.uv[3][0] += 0.1,
            |m| m.tri[3].swap(1, 2),
            |m| m.slot[3] = 1,
            |m| m.motion = vec![V3::Y; m.p.len()],
            |m| m.springs = Arc::new(vec![Spring { on: None, at: V3::ZERO, dir: V3::Y, len: 1.0, soft: 1.0, corners: 0..9 }]),
        ];
        for (i, change) in changes.iter().enumerate() {
            let mut other = m.clone();
            change(&mut other);
            assert_ne!(other.key(), m.key(), "{i}");
        }
    }

    /// Editing a deforming mesh gives the same triangles, at the end of the
    /// shutter interval as at its start, as editing the two poses by hand.
    #[test]
    fn motion_follows_its_vertices() {
        let bend = |p: V3| v3(p.y * 0.3, -0.1 * p.x, p.x * p.z);
        let mut m = shapes::rounded_box(v3(2.0, 1.0, 1.5), 0.2, 2);
        m.motion = m.p.iter().map(|&p| bend(p)).collect();
        let mut end = m.clone();
        end.p = m.p.iter().map(|&p| p + bend(p)).collect();
        end.motion.clear();
        let still = shapes::sphere(0.5, 8);
        let turn = Xf::translate(v3(1.0, 2.0, 3.0)) * Xf::rotate(V3::Y, 0.7) * Xf::scale(v3(1.0, 2.0, 0.5));
        for x in [&mut m, &mut end] {
            x.append(&still);
            x.transform(&turn);
        }
        assert_eq!(m.motion.len(), m.p.len());
        let same = |a: &Mesh, b: &Mesh| {
            assert_eq!(a.tri.len(), b.tri.len());
            for t in 0..a.tri.len() {
                let (p, q) = (a.corners(t, 1.0), b.corners(t, 0.0));
                (0..3).for_each(|k| assert!((p[k] - q[k]).len() < 1e-4, "triangle {t}"));
            }
        };
        same(&m, &end);
        assert!((m.bounds().union(&end.bounds()).size() - m.bounds().size()).len() < 1e-4);
        // Splitting vertices at creases keeps the order of triangles.
        m.smooth(0.7);
        same(&m, &end);
        // Edge midpoints move like the edges they split.
        let coarse = end.p.len();
        m.displace(|s| vec![0.0; s.p.len()]);
        assert!(m.tri.len() > coarse && m.motion.len() == m.p.len());
        let area = |m: &Mesh, s: f32| (0..m.tri.len()).map(|t| m.face_normal(t, s).len()).sum::<f32>();
        assert!((area(&m, 1.0) / area(&end, 0.0) - 1.0).abs() < 1e-3);
    }
}
