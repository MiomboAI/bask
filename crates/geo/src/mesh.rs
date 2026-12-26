//! Indexed triangle meshes.

use crate::Spring;
use em_base::{Aabb, Xf, V3};
use std::collections::HashMap;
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

impl Mesh {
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
        const NONE: u32 = u32::MAX;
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
        let key = |p: V3| [p.x, p.y, p.z].map(|c| ((c * 1e4).round() + 0.0).to_bits());
        let mut group: HashMap<[u32; 3], Vec<(u32, u32)>> = HashMap::new();
        for (t, tri) in self.tri.iter().enumerate() {
            for k in 0..3 {
                group.entry(key(self.p[tri[k] as usize])).or_default().push((t as u32, k as u32));
            }
        }
        let face: Vec<V3> = (0..self.tri.len()).map(|t| self.face_normal(t, 0.0).norm()).collect();
        let cos = crease.cos();
        let mut corner = vec![V3::ZERO; self.tri.len() * 3];
        for g in group.values() {
            for &(t, k) in g {
                let f = face[t as usize];
                let mut n = V3::ZERO;
                for &(t2, k2) in g {
                    let f2 = face[t2 as usize];
                    if f.dot(f2) >= cos {
                        n += f2 * self.corner_angle(t2 as usize, k2 as usize);
                    }
                }
                corner[(t * 3 + k) as usize] = if n.len2() > 1e-20 { n.norm() } else { f };
            }
        }
        // Re-index: one vertex per distinct (old vertex, normal).
        let mut out = Mesh { slot: std::mem::take(&mut self.slot), ..Mesh::default() };
        let mut seen: HashMap<(u32, [i32; 3]), u32> = HashMap::new();
        for (t, tri) in self.tri.iter().enumerate() {
            let mut nt = [0; 3];
            for k in 0..3 {
                let (v, n) = (tri[k], corner[t * 3 + k]);
                let q = [n.x, n.y, n.z].map(|c| (c * 1024.0).round() as i32);
                nt[k] = *seen.entry((v, q)).or_insert_with(|| {
                    out.motion.extend(self.motion.get(v as usize));
                    out.push(self.p[v as usize], n, self.uv[v as usize])
                });
            }
            out.tri.push(nt);
        }
        *self = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;
    use em_base::v3;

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
