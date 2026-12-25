//! Indexed triangle meshes.

use em_base::{Aabb, Xf, V3};
use std::collections::HashMap;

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
}

impl Mesh {
    pub fn bounds(&self) -> Aabb {
        let mut b = Aabb::EMPTY;
        self.p.iter().for_each(|&p| b.grow(p));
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

    pub fn slot_of(&self, t: usize) -> u8 {
        self.slot.get(t).copied().unwrap_or(0)
    }

    pub fn transform(&mut self, m: &Xf) {
        let inv = m.inverse();
        self.p.iter_mut().for_each(|p| *p = m.point(*p));
        self.n.iter_mut().for_each(|n| *n = inv.normal_by_inverse(*n).norm());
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
        self.p.extend_from_slice(&o.p);
        self.n.extend_from_slice(&o.n);
        self.uv.extend_from_slice(&o.uv);
        self.tri.extend(o.tri.iter().map(|t| t.map(|i| i + base)));
    }

    pub fn face_normal(&self, t: usize) -> V3 {
        let [a, b, c] = self.tri[t].map(|i| self.p[i as usize]);
        (b - a).cross(c - a)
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
        let face: Vec<V3> = (0..self.tri.len()).map(|t| self.face_normal(t).norm()).collect();
        let weight = |t: usize, k: usize| {
            let q = self.tri[t].map(|i| self.p[i as usize]);
            let (a, b) = ((q[(k + 1) % 3] - q[k]).norm(), (q[(k + 2) % 3] - q[k]).norm());
            a.dot(b).clamp(-1.0, 1.0).acos()
        };
        let cos = crease.cos();
        let mut corner = vec![V3::ZERO; self.tri.len() * 3];
        for g in group.values() {
            for &(t, k) in g {
                let f = face[t as usize];
                let mut n = V3::ZERO;
                for &(t2, k2) in g {
                    let f2 = face[t2 as usize];
                    if f.dot(f2) >= cos {
                        n += f2 * weight(t2 as usize, k2 as usize);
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
                nt[k] = *seen
                    .entry((v, q))
                    .or_insert_with(|| out.push(self.p[v as usize], n, self.uv[v as usize]));
            }
            out.tri.push(nt);
        }
        *self = out;
    }
}
