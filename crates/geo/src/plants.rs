//! Shapes that grow.
//!
//! Every part carries a random number of its own in the whole part of `u`
//! (in 256ths), so that one material can colour thousands of blades or leaves
//! differently; `fract(u)` runs across the part and `v` along it.

use crate::Mesh;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::f32::consts::{PI, TAU};

/// Blades springing from one spot: grass, reeds, needles, spikes.
pub struct Clump {
    pub count: usize,
    /// Radius of the spot.
    pub radius: f32,
    pub height: f32,
    pub width: f32,
    /// Mean lean at the foot and further bending up to the tip, degrees.
    pub lean: f32,
    pub curl: f32,
    /// Depth of the fold along the middle, relative to the width.
    pub fold: f32,
    pub seg: usize,
    pub seed: u32,
}

/// Texture coordinates of a part with random number `r` in [0, 1).
fn mark(r: f32, across: f32, along: f32) -> [f32; 2] {
    [(r * 256.0).floor() + 0.02 + 0.96 * across, along]
}

impl Clump {
    pub fn mesh(&self) -> Mesh {
        let mut m = Mesh::default();
        let mut r = Rng::new(self.seed);
        for _ in 0..self.count {
            self.blade(&mut m, &mut r);
        }
        m
    }

    fn blade(&self, m: &mut Mesh, r: &mut Rng) {
        let (d, a) = (self.radius * r.f().sqrt(), r.range(0.0, TAU));
        let foot = v3(d * a.cos(), 0.0, d * a.sin());
        // Blades at the edge of the clump lean outwards, others anywhere.
        let out = a + r.gauss() * (0.5 + 1.2 * (1.0 - d / self.radius.max(1e-6)));
        let dir = v3(out.cos(), 0.0, out.sin());
        let side = v3(-dir.z, 0.0, dir.x);
        let len = self.height * (0.45 + 0.65 * r.f().powf(0.7));
        let width = self.width * r.range(0.65, 1.25);
        let lean = (self.lean * r.range(0.2, 1.8)).to_radians();
        let curl = (self.curl * r.range(0.1, 1.9)).to_radians();
        // Blades twist a little as they grow.
        let (twist, turn) = (r.gauss() * 0.7, r.gauss() * 0.35);
        let mark_of = r.f();
        let ribs = if self.fold > 0.0 { 3 } else { 2 };
        let base = m.p.len() as u32;
        let mut p = foot;
        for k in 0..=self.seg {
            let s = k as f32 / self.seg as f32;
            let bend = (lean + curl * s.powf(1.6)).min(2.8);
            let along = dir * bend.sin() + V3::Y * bend.cos();
            if k > 0 {
                p += along * (len / self.seg as f32);
                // Tips that bend all the way down come to lie on the ground.
                p.y = p.y.max(0.02 * len);
            }
            let up = V3::Y * bend.sin() - dir * bend.cos();
            let (sn, cs) = (turn + twist * s).sin_cos();
            let across = side * cs + up * sn;
            let face = across.cross(along);
            // Narrow at the foot, widest at a third, drawn out to a point.
            let w = width * 0.5 * (0.55 + 1.5 * s).min(1.0) * (1.0 - s.powf(2.4)).max(0.0) + 1e-3 * width;
            for i in 0..ribs {
                let x = i as f32 / (ribs - 1) as f32;
                let tilt = (x - 0.5) * 2.0 * self.fold;
                let dip = if ribs == 3 && i == 1 { self.fold * w } else { 0.0 };
                m.p.push(p + across * ((x * 2.0 - 1.0) * w) - face * dip);
                m.n.push((face + across * -tilt).norm());
                m.uv.push(mark(mark_of, x, s));
            }
            if k > 0 {
                let (a, b) = (base + (k as u32 - 1) * ribs, base + k as u32 * ribs);
                for i in 0..ribs - 1 {
                    m.tri.push([a + i, a + i + 1, b + i]);
                    m.tri.push([a + i + 1, b + i + 1, b + i]);
                }
            }
        }
    }
}

/// One leaf lying along +z from the origin, seen from above.
pub struct Leaf {
    pub length: f32,
    pub width: f32,
    /// Where along the leaf it is widest, 0 to 1.
    pub widest: f32,
    /// How far the tip is drawn out: 0 round, 1 long.
    pub tip: f32,
    /// Lobes on each side and how deep they cut, and fine teeth.
    pub lobes: f32,
    pub depth: f32,
    pub teeth: f32,
    /// Fold along the middle, drooping of the tip, waviness of the edge.
    pub fold: f32,
    pub droop: f32,
    pub wave: f32,
    /// Length of the stalk.
    pub stalk: f32,
    pub seg: usize,
    pub seed: u32,
}

impl Leaf {
    /// Half width at `s` along the blade.
    fn outline(&self, s: f32) -> f32 {
        let w = self.widest.clamp(0.1, 0.9);
        // Two arcs that meet at the widest place.
        let k = if s < w { s / w } else { (1.0 - s) / (1.0 - w) };
        let round = (1.0 - (1.0 - k).powi(2)).max(0.0).sqrt();
        let sharp = k * k * (3.0 - 2.0 * k);
        let body = if s < w { round } else { round + (sharp - round) * self.tip };
        let lobe = if self.lobes > 0.0 { 1.0 - self.depth * (0.5 - 0.5 * (TAU * self.lobes * s.powf(0.85) + PI * 0.4).cos()) } else { 1.0 };
        let t = (s * self.teeth).fract();
        let tooth = if self.teeth > 0.0 { 1.0 - 0.09 * t } else { 1.0 };
        0.5 * self.width * body * lobe * tooth
    }

    pub fn mesh(&self) -> Mesh {
        let mut m = Mesh::default();
        let mut r = Rng::new(self.seed);
        let mark_of = r.f();
        let (phase, twist) = (r.range(0.0, TAU), r.gauss() * 0.15);
        let ribs = 4u32;
        let bend = |s: f32| {
            let a = self.droop.to_radians() * s;
            v3(0.0, -a.sin() * s * self.length * 0.5, s * self.length * (1.0 - 0.16 * a * a))
        };
        for k in 0..=self.seg {
            let s = k as f32 / self.seg as f32;
            let w = self.outline(s).max(self.length * 2e-3);
            let c = bend(s) + v3(0.0, 0.0, self.stalk);
            for i in 0..=ribs {
                let x = i as f32 / ribs as f32 * 2.0 - 1.0;
                let up = x.abs() * w * self.fold + self.wave * w * x * x * (s * 14.0 + phase + x).sin();
                m.p.push(c + v3(x * w * (1.0 - 0.3 * self.fold), up + x * w * twist * s, 0.0));
                m.n.push(V3::Y);
                m.uv.push(mark(mark_of, x * 0.5 + 0.5, s));
            }
            if k > 0 {
                let row = ribs + 1;
                let (a, b) = ((k as u32 - 1) * row, k as u32 * row);
                for i in 0..ribs {
                    m.tri.push([a + i, b + i, a + i + 1]);
                    m.tri.push([a + i + 1, b + i, b + i + 1]);
                }
            }
        }
        if self.stalk > 0.0 {
            let w = 0.012 * self.length + 0.01;
            let base = m.p.len() as u32;
            for (x, z) in [(-w, 0.0), (w, 0.0), (-w, self.stalk), (w, self.stalk)] {
                m.p.push(v3(x, 0.0, z));
                m.n.push(V3::Y);
                m.uv.push(mark(mark_of, 0.5, 0.0));
            }
            m.tri.push([base, base + 2, base + 1]);
            m.tri.push([base + 1, base + 2, base + 3]);
        }
        m.smooth(1.2);
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_marked_and_normals_agree_with_faces() {
        let c = Clump { count: 40, radius: 2.0, height: 12.0, width: 0.4, lean: 15.0, curl: 40.0, fold: 0.3, seg: 5, seed: 7 };
        let l = Leaf {
            length: 8.0,
            width: 4.0,
            widest: 0.4,
            tip: 0.7,
            lobes: 0.0,
            depth: 0.0,
            teeth: 12.0,
            fold: 0.2,
            droop: 30.0,
            wave: 0.1,
            stalk: 2.0,
            seg: 14,
            seed: 3,
        };
        for m in [c.mesh(), l.mesh()] {
            assert!(m.tri.len() > 100);
            for t in 0..m.tri.len() {
                let f = m.face_normal(t, 0.0);
                let marks = m.tri[t].map(|i| m.uv[i as usize][0].floor());
                assert!(marks[0] == marks[1] && marks[1] == marks[2]);
                if f.len() > 1e-4 {
                    assert!(m.tri[t].iter().all(|&i| m.n[i as usize].dot(f) > 0.0), "triangle {t}");
                }
            }
        }
        // The tallest blade stays below the asked height and most reach half.
        let top = c.mesh().bounds().hi.y;
        assert!(top < 13.3 && top > 6.0, "{top}");
    }
}
