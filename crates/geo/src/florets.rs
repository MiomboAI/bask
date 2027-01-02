//! Florets and scales packed in a plant's golden spiral: sunflower discs,
//! daisy hearts, dandelion cushions and pine cones.
//!
//! Each floret carries a random number of its own in the whole part of `u`;
//! `fract(u)` names the part (receptacle floor, closed bud, open corolla cup,
//! central anther spire, or coarse fallback disc) and `v` runs from base to tip.

use crate::plants::mark;
use crate::Mesh;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::f32::consts::TAU;

/// Golden angle in radians: places neighbours on intersecting Fibonacci spirals.
const GOLDEN: f32 = 2.399_963_2;

/// Packed spiral florets sitting on a domed disc around `+y`.
pub struct Florets {
    /// Number of florets at full detail (`coarse = 1`).
    pub count: usize,
    /// Outer radius of the head, cm.
    pub radius: f32,
    /// Height of the convex dome at the middle, cm.
    pub dome: f32,
    /// Depth of the central dimple pressed into the dome, cm.
    pub dent: f32,
    /// Height of a standing open floret, cm.
    pub tall: f32,
    /// Share of the radius where closed buds begin to open (0: all open as in a
    /// daisy; ~0.58: sunflower; 1: all closed buds or scales).
    pub open: f32,
    /// Outward flare of the open corolla tips, relative to floret spacing.
    pub flare: f32,
    /// Outward tilt of florets at the outer rim, degrees.
    pub lean: f32,
    /// Level-of-detail divisor (`>= 1`); beyond 3.5 only the domed disc remains.
    pub coarse: f32,
    pub seed: u32,
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Florets {
    /// Height of the underlying receptacle dome at normalized radius `u` in [0, 1].
    fn surface_y(&self, u: f32) -> f32 {
        let u = u.clamp(0.0, 1.05);
        let arch = (1.0 - (u * 0.96).min(1.0).powi(2)).max(0.0).powf(0.65);
        let dip = (-((u / 0.38).powi(2))).exp();
        self.dome * arch - self.dent * dip
    }

    /// Mean standing height of florets at normalized radius `u`, used to give
    /// the coarse fallback disc the same raised-ring profile as real florets.
    fn crown_y(&self, u: f32) -> f32 {
        let open_t = if self.open <= 0.0 {
            1.0
        } else if self.open >= 1.0 {
            0.0
        } else {
            smooth(self.open - 0.04, self.open + 0.08, u)
        };
        let bud = self.tall * (0.34 + 0.24 * (u / self.open.max(0.1)).min(1.0));
        let full = self.tall * (0.86 + 0.24 * (1.0 - ((u - 0.78) / 0.26).powi(2)).max(0.0));
        self.surface_y(u) + lerp(bud, full, open_t) * 0.78
    }

    pub fn mesh(&self) -> Mesh {
        let c = self.coarse.max(1.0);
        let r = self.radius.max(1e-3);
        let coarse_only = c >= 3.5 || self.count == 0;
        let n = if coarse_only {
            0
        } else {
            ((self.count as f32 / (c * c)).round() as usize).clamp(18, 16_000)
        };
        let est_tris = if coarse_only { 160 } else { n * 20 + 200 };
        let mut m = Mesh::with_room(est_tris * 2, est_tris);

        // Underlying receptacle floor (or the full coarse disc when far away).
        self.base_disc(&mut m, r, c, coarse_only);
        if coarse_only {
            return m;
        }

        let mut rng = Rng::new(self.seed);
        let fine = c < 1.35;
        let sides: usize = if fine { 5 } else { 4 };
        let spin0 = rng.range(0.0, TAU);
        let step_base = 0.96 * r / (n as f32).sqrt();
        let lean_max = self.lean.to_radians();

        for k in 0..n {
            if m.is_full() {
                break;
            }
            let frac = (k as f32 + 0.5) / n as f32;
            // Tighter young buds near the centre, roomier open florets toward the rim.
            let u0 = frac.powf(0.55);
            let cell = step_base * (0.72 + 0.44 * u0);
            let jitter_r = 0.055 * (cell / r) * rng.gauss();
            let u = (u0 + jitter_r).clamp(0.008, 0.995);
            let rho = u * r;
            let jitter_a = 0.055 * (cell / rho.max(cell)) * rng.gauss();
            let theta = spin0 + k as f32 * GOLDEN + jitter_a;
            let (sn, cs) = theta.sin_cos();
            let out = v3(cs, 0.0, sn);
            let tang = v3(-sn, 0.0, cs);

            // Local axis follows the dome slope and leans outward toward the rim.
            let eps = 0.02;
            let slope = (self.surface_y((u + eps).min(1.0)) - self.surface_y((u - eps).max(0.0))) / (2.0 * eps * r);
            let tilt = lean_max * u.powf(1.8) + 0.07 * rng.gauss();
            let axis = (V3::Y * tilt.cos() + out * (tilt.sin() - 0.35 * slope) + tang * (0.06 * rng.gauss())).norm();
            let e1 = (out - axis * out.dot(axis)).norm();
            let e2 = axis.cross(e1);
            let foot = v3(rho * cs, self.surface_y(u), rho * sn);

            let who = rng.f();
            let orient = rng.range(0.0, TAU);
            let open_t = if self.open <= 0.0 {
                1.0
            } else if self.open >= 1.0 {
                0.0
            } else {
                smooth(self.open - 0.035, self.open + 0.075, u + 0.022 * rng.gauss())
            };

            let h_bud = self.tall * (0.28 + 0.18 * (u / self.open.max(0.1)).min(1.0)) * rng.range(0.82, 1.18);
            let h_open = self.tall * (0.92 + 0.24 * (1.0 - ((u - 0.78) / 0.25).powi(2)).max(0.0)) * rng.range(0.82, 1.18);
            let h = lerp(h_bud, h_open, open_t).max(1e-3);

            if open_t < 0.25 {
                // Tight closed bud: plump faceted crown leaning faintly inward at the very heart.
                let swirl = (1.0 - smooth(0.0, 0.30, u)) * 0.14 * cell;
                self.closed_bud(&mut m, foot, axis, e1, e2, cell, h, swirl, sides, orient, who);
            } else {
                // Open standing tubular floret with broad flared star-lobes and central anther column.
                self.open_corolla(&mut m, &mut rng, foot, axis, e1, e2, cell, h, open_t, sides, orient, who);
                if fine {
                    self.anther_spire(&mut m, &mut rng, foot, axis, e1, e2, cell, h, open_t, orient, who);
                }
            }
        }
        m
    }

    /// Continuous receptacle floor underneath florets, or the coarse LOD disc itself.
    fn base_disc(&self, m: &mut Mesh, r: f32, coarse: f32, coarse_only: bool) {
        let seg = ((40.0 / coarse).round() as usize).clamp(10, 40);
        let rings: &[f32] = if coarse_only {
            &[0.14, 0.30, 0.46, 0.56, 0.66, 0.80, 0.93, 1.01]
        } else {
            &[0.25, 0.55, 0.82, 1.01]
        };
        let part = if coarse_only { 0.96 } else { 0.04 };
        let y_of = |u: f32| if coarse_only { self.crown_y(u) } else { self.surface_y(u) - 0.10 * self.tall };
        let center = m.push(v3(0.0, y_of(0.0), 0.0), V3::Y, mark(0.0, part, 0.0));
        let mut prev_ring: Option<u32> = None;
        for &u in rings {
            let rho = u * r;
            let y = y_of(u);
            let eps = 0.02;
            let slope = (y_of((u + eps).min(1.02)) - y_of((u - eps).max(0.0))) / (2.0 * eps * r);
            let first = m.p.len() as u32;
            for i in 0..seg {
                let a = TAU * i as f32 / seg as f32;
                let (sn, cs) = a.sin_cos();
                let n = v3(-slope * cs, 1.0, -slope * sn).norm();
                m.push(v3(rho * cs, y, rho * sn), n, mark(0.0, part, u.min(1.0)));
            }
            if let Some(prev) = prev_ring {
                for i in 0..seg as u32 {
                    let j = (i + 1) % seg as u32;
                    m.tri.push([prev + i, first + i, first + j]);
                    m.tri.push([prev + i, first + j, prev + j]);
                }
            } else {
                for i in 0..seg as u32 {
                    let j = (i + 1) % seg as u32;
                    m.tri.push([center, first + i, first + j]);
                }
            }
            prev_ring = Some(first);
        }
    }

    /// Plump 4- or 5-faceted closed bud with shadowed gap around its base.
    #[allow(clippy::too_many_arguments)]
    fn closed_bud(
        &self,
        m: &mut Mesh,
        foot: V3,
        axis: V3,
        e1: V3,
        e2: V3,
        cell: f32,
        h: f32,
        inward: f32,
        sides: usize,
        orient: f32,
        who: f32,
    ) {
        let r_base = 0.70 * cell;
        let r_mid = 0.78 * cell;
        let y_base = -0.10 * h;
        let y_mid = 0.54 * h;
        let b0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(foot + dir * r_base + axis * y_base, (dir + axis * 0.2).norm(), mark(who, 0.24, 0.0));
        }
        let m0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(foot + dir * r_mid + axis * y_mid, (dir * 0.75 + axis * 0.66).norm(), mark(who, 0.24, 0.62));
        }
        let apex = m.push(foot - e1 * inward + axis * h, axis, mark(who, 0.24, 1.0));
        let s = sides as u32;
        for j in 0..s {
            let k = (j + 1) % s;
            m.tri.push([b0 + j, b0 + k, m0 + j]);
            m.tri.push([b0 + k, m0 + k, m0 + j]);
            m.tri.push([m0 + j, m0 + k, apex]);
        }
    }

    /// Standing tubular corolla cup topped by broad flared star-lobes that
    /// catch the sun like a carpet of golden florets.
    #[allow(clippy::too_many_arguments)]
    fn open_corolla(
        &self,
        m: &mut Mesh,
        rng: &mut Rng,
        foot: V3,
        axis: V3,
        e1: V3,
        e2: V3,
        cell: f32,
        h: f32,
        open_t: f32,
        sides: usize,
        orient: f32,
        who: f32,
    ) {
        let r_base = 0.62 * cell;
        let r_throat = (0.86 + 0.18 * open_t) * cell;
        let y_base = -0.10 * h;
        let y_throat = 0.56 * h;
        let b0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(foot + dir * r_base + axis * y_base, dir, mark(who, 0.55, 0.0));
        }
        let t0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(foot + dir * r_throat + axis * y_throat, (dir * 0.65 + axis * 0.76).norm(), mark(who, 0.55, 0.62));
        }
        let s = sides as u32;
        for j in 0..s {
            let k = (j + 1) % s;
            m.tri.push([b0 + j, b0 + k, t0 + j]);
            m.tri.push([b0 + k, t0 + k, t0 + j]);
            let a_mid = orient + TAU * (j as f32 + 0.5) / sides as f32;
            let dir = e1 * a_mid.cos() + e2 * a_mid.sin();
            let r_tip = (1.08 + 0.68 * self.flare * open_t) * cell * rng.range(0.84, 1.16);
            let y_tip = (0.82 + 0.16 * open_t) * h * rng.range(0.86, 1.14);
            let tip_n = (axis * 0.90 + dir * 0.44).norm();
            let tip = m.push(foot + dir * r_tip + axis * y_tip, tip_n, mark(who, 0.55, 1.0));
            m.tri.push([t0 + j, t0 + k, tip]);
        }
    }

    /// Slender central anther tube and pollen-tipped stigma protruding from an open floret.
    #[allow(clippy::too_many_arguments)]
    fn anther_spire(
        &self,
        m: &mut Mesh,
        rng: &mut Rng,
        foot: V3,
        axis: V3,
        e1: V3,
        e2: V3,
        cell: f32,
        h: f32,
        open_t: f32,
        orient: f32,
        who: f32,
    ) {
        let lean = (e1 * rng.gauss() + e2 * rng.gauss()) * (0.16 * cell);
        let r_lo = 0.36 * cell;
        let y_lo = 0.34 * h;
        // Newly opening florets push dark mahogany anther tubes visibly above the rim.
        let y_hi = (1.06 + 0.32 * (1.0 - 0.45 * open_t)) * h * rng.range(0.88, 1.14);
        let b0 = m.p.len() as u32;
        for j in 0..3 {
            let a = orient + 0.5 + TAU * j as f32 / 3.0;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(foot + dir * r_lo + axis * y_lo, (dir * 0.8 + axis * 0.6).norm(), mark(who, 0.82, 0.12));
        }
        let tip = m.push(foot + lean + axis * y_hi, axis, mark(who, 0.82, 1.0));
        for j in 0..3u32 {
            let k = (j + 1) % 3;
            m.tri.push([b0 + j, b0 + k, tip]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUNFLOWER_DISC: Florets = Florets {
        count: 1200,
        radius: 8.0,
        dome: 1.1,
        dent: 0.55,
        tall: 0.72,
        open: 0.57,
        flare: 0.65,
        lean: 28.0,
        coarse: 1.0,
        seed: 7,
    };

    #[test]
    fn florets_span_the_disc_with_bud_corolla_and_anther_parts() {
        let m = SUNFLOWER_DISC.mesh();
        assert!(m.tri.len() > 15_000 && m.tri.len() < 45_000, "tris={}", m.tri.len());
        let b = m.bounds();
        assert!(b.size().x > 15.0 && b.size().x < 18.0, "{b:?}");
        assert!(b.hi.y > 1.0 && b.hi.y < 3.0, "{b:?}");
        let has_part = |lo: f32, hi: f32| m.uv.iter().any(|u| {
            let f = u[0].fract();
            f >= lo && f <= hi
        });
        assert!(has_part(0.0, 0.12), "floor missing");
        assert!(has_part(0.18, 0.32), "closed buds missing");
        assert!(has_part(0.48, 0.64), "open corollas missing");
        assert!(has_part(0.75, 0.90), "anther spires missing");
    }

    #[test]
    fn coarse_florets_stay_cheap_and_keep_the_disc_size() {
        let fine = SUNFLOWER_DISC.mesh();
        let mid = Florets { coarse: 2.0, ..SUNFLOWER_DISC }.mesh();
        let far = Florets { coarse: 4.0, ..SUNFLOWER_DISC }.mesh();
        assert!(mid.tri.len() * 4 < fine.tri.len(), "mid={} fine={}", mid.tri.len(), fine.tri.len());
        assert!(far.tri.len() < 300, "far={}", far.tri.len());
        assert!((far.bounds().size().x - fine.bounds().size().x).abs() < 1.5);
    }

    #[test]
    fn every_floret_triangle_keeps_one_identity() {
        let m = Florets { count: 120, radius: 2.0, open: 0.0, ..SUNFLOWER_DISC }.mesh();
        for t in &m.tri {
            let ids = t.map(|i| m.uv[i as usize][0].floor());
            assert!(ids[0] == ids[1] && ids[1] == ids[2], "{ids:?}");
        }
    }
}
