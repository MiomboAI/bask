//! Stones: solids bounded by random planes, from sharp to worn round.

use crate::Mesh;
use em_base::hash::Rng;
use em_base::{v3, V3};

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

impl Rock {
    pub fn mesh(&self) -> Mesh {
        let mut r = Rng::new(self.seed);
        // Planes spread evenly over all directions, then shaken.
        let n = self.cuts.max(6);
        let planes: Vec<(V3, f32)> = (0..n)
            .map(|i| {
                let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
                let (a, s) = (i as f32 * 2.399_963, (1.0 - y * y).sqrt());
                let shake = v3(r.gauss(), r.gauss(), r.gauss()) * 0.28;
                ((v3(s * a.cos(), y, s * a.sin()) + shake).norm(), r.range(0.78, 1.12))
            })
            .collect();
        // The nearest plane bounds the solid; a softer minimum wears edges.
        let k = 5.0 + 60.0 * (1.0 - self.worn.clamp(0.0, 1.0)).powi(2);
        let reach = |d: V3| planes.iter().map(|(n, h)| (d.dot(*n) / h).max(0.0).powf(k)).sum::<f32>().powf(-1.0 / k);
        let mut m = cube_sphere(self.seg);
        let size = v3(1.0, self.tall, self.deep) * self.radius;
        for p in &mut m.p {
            *p = *p * reach(*p) * size;
        }
        m.uv = m.p.iter().map(|p| [p.x, p.z]).collect();
        let b = m.bounds();
        let lift = -b.lo.y - self.sunk.clamp(0.0, 0.9) * b.size().y;
        m.p.iter_mut().for_each(|p| p.y += lift);
        m.smooth(0.6);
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
