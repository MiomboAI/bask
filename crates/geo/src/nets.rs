//! Meshes from implicit functions (surface nets) and displacement.

use crate::mesh::Mesh;
use crate::shapes::CREASE;
use em_base::{par, v3, Aabb, V3};
use std::collections::HashMap;

/// Mesh of the surface where `f` changes sign inside `b`, negative inside.
/// `f` evaluates many points at once. Vertices are moved onto the exact
/// surface, so `res` sets the smallest feature, not the smoothness.
pub fn surface(b: Aabb, res: f32, f: &(impl Fn(&[V3]) -> Vec<f32> + Sync)) -> Mesh {
    let s = b.size();
    let n = [s.x, s.y, s.z].map(|l| ((l / res).ceil() as usize).clamp(2, 1024));
    let h = v3(s.x / n[0] as f32, s.y / n[1] as f32, s.z / n[2] as f32);
    let (px, py) = (n[0] + 1, n[1] + 1);
    let slices = par::map(n[2] + 1, |k| {
        let pts: Vec<V3> = (0..px * py)
            .map(|i| b.lo + v3((i % px) as f32 * h.x, (i / px) as f32 * h.y, k as f32 * h.z))
            .collect();
        f(&pts)
    });
    let at = |i: usize, j: usize, k: usize| slices[k][j * px + i];
    // One vertex per cell the surface passes through.
    let cells: Vec<Vec<(usize, V3)>> = par::map(n[2], |k| {
        let mut out = vec![];
        for j in 0..n[1] {
            for i in 0..n[0] {
                let c: [f32; 8] = std::array::from_fn(|q| at(i + (q & 1), j + (q >> 1 & 1), k + (q >> 2)));
                let inside = c.iter().filter(|v| **v < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let (mut sum, mut m) = (V3::ZERO, 0.0);
                for a in 0..8usize {
                    for bit in [1usize, 2, 4] {
                        let e = a | bit;
                        if a & bit == 0 && (c[a] < 0.0) != (c[e] < 0.0) {
                            let t = c[a] / (c[a] - c[e]);
                            let q = |x: usize| v3((x & 1) as f32, (x >> 1 & 1) as f32, (x >> 2) as f32);
                            sum += q(a).mix(q(e), t);
                            m += 1.0;
                        }
                    }
                }
                out.push((j * n[0] + i, b.lo + (v3(i as f32, j as f32, k as f32) + sum / m) * h));
            }
        }
        out
    });
    let mut m = Mesh::default();
    let mut index: Vec<HashMap<usize, u32>> = vec![];
    for layer in &cells {
        index.push(layer.iter().map(|&(c, p)| (c, m.push(p, V3::Y, [p.x, p.z]))).collect());
    }
    // One quad around every grid edge the surface crosses.
    for k in 0..=n[2] {
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                let a = at(i, j, k) < 0.0;
                let mut face = |cross: bool, cells: [(usize, usize, usize); 4]| {
                    if !cross {
                        return;
                    }
                    let v = cells.map(|(i, j, k)| index[k][&(j * n[0] + i)]);
                    if a {
                        m.quad(v[0], v[1], v[2], v[3]);
                    } else {
                        m.quad(v[0], v[3], v[2], v[1]);
                    }
                };
                if i < n[0] && j > 0 && k > 0 && j < n[1] && k < n[2] {
                    face(a != (at(i + 1, j, k) < 0.0), [(i, j - 1, k - 1), (i, j, k - 1), (i, j, k), (i, j - 1, k)]);
                }
                if j < n[1] && i > 0 && k > 0 && i < n[0] && k < n[2] {
                    face(a != (at(i, j + 1, k) < 0.0), [(i - 1, j, k - 1), (i - 1, j, k), (i, j, k), (i, j, k - 1)]);
                }
                if k < n[2] && i > 0 && j > 0 && i < n[0] && j < n[1] {
                    face(a != (at(i, j, k + 1) < 0.0), [(i - 1, j - 1, k), (i, j - 1, k), (i, j, k), (i - 1, j, k)]);
                }
            }
        }
    }
    // Newton steps onto the surface; the gradient doubles as the normal.
    let e = h.x.min(h.y).min(h.z) * 0.25;
    let blocks = m.p.len().div_ceil(4096);
    let refined = par::map(blocks, |c| {
        let mut p: Vec<V3> = m.p[c * 4096..((c + 1) * 4096).min(m.p.len())].to_vec();
        let mut g = vec![V3::Y; p.len()];
        for step in 0..3 {
            let mut q = Vec::with_capacity(p.len() * 7);
            for &x in &p {
                q.extend([x, x + V3::X * e, x - V3::X * e, x + V3::Y * e, x - V3::Y * e, x + V3::Z * e, x - V3::Z * e]);
            }
            let v = f(&q);
            for (i, x) in p.iter_mut().enumerate() {
                let w = &v[i * 7..][..7];
                let d = v3(w[1] - w[2], w[3] - w[4], w[5] - w[6]) / (2.0 * e);
                g[i] = d.norm();
                if step < 2 {
                    let move_by = d * (w[0] / d.len2().max(1e-12));
                    let limit = res * 0.7;
                    *x = *x - if move_by.len() > limit { move_by.norm() * limit } else { move_by };
                }
            }
        }
        (p, g)
    });
    let (mut i, mut out) = (0, m);
    for (p, g) in refined {
        for (p, g) in p.into_iter().zip(g) {
            out.p[i] = p;
            out.n[i] = g;
            i += 1;
        }
    }
    out
}

impl Mesh {
    /// Split edges longer than `max` until none remain or the mesh has grown
    /// to `limit` triangles. Shared edges split alike, so no cracks appear.
    pub fn refine(&mut self, max: f32, limit: usize) {
        while self.tri.len() < limit {
            let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
            let (tri, slot) = (std::mem::take(&mut self.tri), std::mem::take(&mut self.slot));
            let mut split = false;
            for (t, v) in tri.iter().enumerate() {
                let long: [bool; 3] = std::array::from_fn(|k| {
                    (self.p[v[k] as usize] - self.p[v[(k + 1) % 3] as usize]).len2() > max * max
                });
                let mut half = |a: u32, b: u32| {
                    *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        let (i, j) = (a.min(b) as usize, a.max(b) as usize);
                        let uv = [0, 1].map(|c| (self.uv[i][c] + self.uv[j][c]) * 0.5);
                        self.p.push((self.p[i] + self.p[j]) * 0.5);
                        if !self.motion.is_empty() {
                            self.motion.push((self.motion[i] + self.motion[j]) * 0.5);
                        }
                        self.n.push((self.n[i] + self.n[j]).norm());
                        self.uv.push(uv);
                        self.p.len() as u32 - 1
                    })
                };
                let [a, b, c] = *v;
                let new: Vec<[u32; 3]> = match long {
                    [false, false, false] => vec![*v],
                    [true, true, true] => {
                        let (x, y, z) = (half(a, b), half(b, c), half(c, a));
                        vec![[a, x, z], [x, b, y], [z, y, c], [x, y, z]]
                    }
                    _ => {
                        // Rotate so that the first edge is split and, with two
                        // splits, the last one is not.
                        let k = (0..3).find(|&k| long[k] && !long[(k + 2) % 3]).unwrap();
                        let (a, b, c) = (v[k], v[(k + 1) % 3], v[(k + 2) % 3]);
                        let x = half(a, b);
                        if long[(k + 1) % 3] {
                            let y = half(b, c);
                            vec![[a, x, c], [x, b, y], [x, y, c]]
                        } else {
                            vec![[a, x, c], [x, b, c]]
                        }
                    }
                };
                split |= new.len() > 1;
                if !slot.is_empty() {
                    self.slot.extend(new.iter().map(|_| slot[t]));
                }
                self.tri.extend(new);
            }
            if !split {
                break;
            }
        }
    }

    /// Move the surface outwards by `f` centimetres, after refining it enough
    /// to carry the relief.
    pub fn displace(&mut self, f: impl Fn(&[V3]) -> Vec<f32>) {
        let diag = self.bounds().size().len();
        self.refine(diag / 240.0, 1_500_000);
        // Corners have one vertex per face; they must all move together.
        let key = |p: V3| [p.x, p.y, p.z].map(|c| ((c * 1e4).round() + 0.0).to_bits());
        let mut dir: HashMap<[u32; 3], V3> = HashMap::new();
        for (p, n) in self.p.iter().zip(&self.n) {
            *dir.entry(key(*p)).or_insert(V3::ZERO) += *n;
        }
        let h = f(&self.p);
        let old = self.p.clone();
        for (i, p) in old.iter().enumerate() {
            self.p[i] = *p + dir[&key(*p)].norm() * h[i];
        }
        self.smooth(CREASE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    #[test]
    fn implicit_sphere_is_exact_and_faces_out() {
        let b = Aabb::new(V3::splat(-1.3), V3::splat(1.3));
        let m = surface(b, 0.1, &|p: &[V3]| p.iter().map(|p| p.len() - 1.0).collect());
        assert!(m.tri.len() > 1000);
        for (p, n) in m.p.iter().zip(&m.n) {
            assert!((p.len() - 1.0).abs() < 1e-3 && n.dot(p.norm()) > 0.999);
        }
        for t in 0..m.tri.len() {
            assert!(m.face_normal(t, 0.0).dot(m.p[m.tri[t][0] as usize]) > 0.0);
        }
    }

    #[test]
    fn displacement_keeps_a_box_closed() {
        let mut m = shapes::rounded_box(v3(2.0, 2.0, 2.0), 0.0, 1);
        m.displace(|p| p.iter().map(|p| (p.x * 9.0).sin() * 0.05).collect());
        // Closed: every edge, matched by position, is used once each way.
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
        assert!(edges.values().all(|&c| c == 0));
    }
}
