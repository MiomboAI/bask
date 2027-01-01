//! Stones: solids broken along bedding and conjugate joints, from sharp to worn round.

use crate::Mesh;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::f32::consts::TAU;

pub struct Rock {
    /// Mean radius.
    pub radius: f32,
    /// Height and depth relative to the width.
    pub tall: f32,
    pub deep: f32,
    /// Planes that bound it.
    pub cuts: usize,
    /// 0 freshly broken, 1 rolled in a river for ages.
    pub worn: f32,
    /// Share of its height that is sunk in the ground.
    pub sunk: f32,
    /// Edges along each side of the cube it is made from.
    pub seg: usize,
    pub seed: u32,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Rock {
    pub fn mesh(&self) -> Mesh {
        let mut r = Rng::new(self.seed);
        let w = self.worn.clamp(0.0, 1.0);
        // Real stone parts along a bedding plane and two conjugate joint sets,
        // tilted by chance; worn river stones lose that blocky grain.
        let bed = v3(r.gauss() * 0.35, 1.0, r.gauss() * 0.35).norm();
        let (u, v) = bed.basis();
        let (s, c) = r.range(0.0, TAU).sin_cos();
        let j1 = (u * c + v * s).norm();
        let obliquity = r.range(-0.24, 0.24);
        let j2 = ((-u * s + v * c) + j1 * obliquity + bed * r.range(-0.14, 0.14)).norm();

        let n = self.cuts.max(6);
        let mut planes: Vec<(V3, f32)> = Vec::with_capacity(n);
        let jitter = 0.06 + 0.16 * w;
        for &(axis, lo, hi) in &[
            (bed, 0.72, 1.02),
            (-bed, 0.74, 1.04),
            (j1, 0.78, 1.12),
            (-j1, 0.78, 1.12),
            (j2, 0.78, 1.12),
            (-j2, 0.78, 1.12),
        ] {
            let shake = v3(r.gauss(), r.gauss(), r.gauss()) * jitter;
            planes.push(((axis + shake).norm(), r.range(lo, hi)));
        }
        // Remaining cuts spall off corners and edges along oblique planes.
        let extra = n - 6;
        for i in 0..extra {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / extra.max(1) as f32;
            let (a, sq) = (i as f32 * 2.399_963, (1.0 - y * y).sqrt());
            let shake = v3(r.gauss(), r.gauss(), r.gauss()) * (0.15 + 0.18 * w);
            let dir = (j1 * (sq * a.cos()) + bed * y + j2 * (sq * a.sin()) + shake).norm();
            planes.push((dir, r.range(0.84, 1.18)));
        }

        // One or two stepped ledges where a slab broke away along a joint;
        // they wear out as the stone rolls in water.
        let notches = [
            (bed, if r.f() < 0.5 { j1 } else { j2 }, r.range(-0.12, 0.34), r.range(0.11, 0.22) * (1.0 - w).powf(1.3)),
            (j1, j2, r.range(-0.10, 0.38), if n >= 10 { r.range(0.08, 0.17) } else { 0.0 } * (1.0 - w).powf(1.4)),
        ];
        let band = 0.09 + 0.24 * w;

        // Gentle conchoidal undulation so cleavage faces and ground-contact lines
        // are organically irregular rather than ruler-straight geometric planes.
        let waves: [(V3, f32, f32); 4] = std::array::from_fn(|i| {
            let freq = [2.6, 4.1, 6.2, 8.8][i];
            let dir = v3(r.gauss(), r.gauss(), r.gauss()).norm() * freq;
            let amp = [0.046, 0.030, 0.017, 0.010][i] * (1.0 - 0.55 * w);
            (dir, r.range(0.0, TAU), amp)
        });

        // The nearest plane bounds the solid; capping sharpness against mesh
        // resolution keeps freshly-broken edges crisp without aliasing creases
        // into a diagonal sawtooth across the cube-sphere grid.
        let max_k = (self.seg as f32 * 0.85).max(8.0);
        let k = (5.5 + 32.0 * (1.0 - w).powf(1.6)).min(max_k);
        let reach = |d: V3| {
            let mut top = 0.0f32;
            for &(pn, h) in &planes {
                top = top.max(d.dot(pn) / h);
            }
            let base = if top <= 1e-6 {
                1.0
            } else {
                let inv = 1.0 / top;
                let sum: f32 = planes.iter().map(|&(pn, h)| ((d.dot(pn) / h).max(0.0) * inv).powf(k)).sum();
                inv * sum.powf(-1.0 / k)
            };
            let mut step = 1.0;
            for &(cap_ax, cut_ax, off, depth) in &notches {
                if depth > 1e-4 {
                    let side = smoothstep(off - band, off + band, d.dot(cut_ax));
                    let cap = smoothstep(0.15, 0.65, d.dot(cap_ax));
                    step *= 1.0 - depth * side * cap;
                }
            }
            let wave: f32 = waves.iter().map(|&(kdir, ph, amp)| amp * (d.dot(kdir) + ph).sin()).sum();
            base * step * (1.0 + wave)
        };

        let mut m = cube_sphere(self.seg);
        let size = v3(1.0, self.tall, self.deep) * self.radius;
        for p in &mut m.p {
            *p = *p * reach(*p) * size;
        }
        m.uv = m.p.iter().map(|p| [p.x, p.z]).collect();
        let b = m.bounds();
        let lift = -b.lo.y - self.sunk.clamp(0.0, 0.9) * b.size().y;
        m.p.iter_mut().for_each(|p| p.y += lift);
        // Smooth across the beveled arrises so oblique grid diagonals never
        // split into hard-shaded shadow-terminator teeth.
        m.smooth(1.05 + 0.35 * w);
        m
    }
}

/// A unit ball made of six gridded faces, its triangles about equally large.
fn cube_sphere(seg: usize) -> Mesh {
    let n = seg.clamp(2, 256);
    let mut m = Mesh::default();
    for face in 0..6 {
        let axis = [V3::X, V3::Y, V3::Z][face / 2] * if face % 2 == 0 { 1.0 } else { -1.0 };
        let (u, v) = axis.basis();
        let base = m.p.len() as u32;
        let at = |i: usize| ((i as f32 / n as f32 * 2.0 - 1.0) * std::f32::consts::FRAC_PI_4).tan();
        for j in 0..=n {
            for i in 0..=n {
                m.p.push((axis + u * at(i) + v * at(j)).norm());
            }
        }
        let row = n as u32 + 1;
        let out = u.cross(v).dot(axis) > 0.0;
        for j in 0..n as u32 {
            for i in 0..n as u32 {
                let a = base + j * row + i;
                let (b, c, d) = (a + 1, a + row, a + row + 1);
                m.tri.extend(if out { [[a, b, d], [a, d, c]] } else { [[a, d, b], [a, c, d]] });
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rock(worn: f32, seed: u32) -> Mesh {
        Rock { radius: 20.0, tall: 0.7, deep: 0.85, cuts: 14, worn, sunk: 0.2, seg: 24, seed }.mesh()
    }

    /// Mean angular turn between each vertex normal and its face normals:
    /// sharply jointed rocks bend more steeply across their arrises than rolled cobbles.
    fn sharpness(m: &Mesh) -> f32 {
        let mut total = 0.0f32;
        let mut count = 0usize;
        for (t, &[a, b, c]) in m.tri.iter().enumerate() {
            let fnm = m.face_normal(t, 0.0).norm();
            for &i in &[a, b, c] {
                total += 1.0 - fnm.dot(m.n[i as usize]).clamp(-1.0, 1.0);
                count += 1;
            }
        }
        total / count.max(1) as f32
    }

    #[test]
    fn fresh_rock_breaks_along_sharper_creases_than_rolled_stone() {
        let sharp = rock(0.0, 17);
        let worn = rock(1.0, 17);
        assert!(sharp.p.iter().all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()));
        let b = sharp.bounds();
        assert!(((-b.lo.y / b.size().y) - 0.2).abs() < 1e-3, "{b:?}");
        assert!(sharpness(&sharp) > sharpness(&worn) * 1.4, "sharp {} vs worn {}", sharpness(&sharp), sharpness(&worn));
    }
}
