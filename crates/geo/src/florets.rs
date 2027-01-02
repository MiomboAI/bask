//! Florets and scales packed in a plant's golden spiral: sunflower discs,
//! daisy hearts, dandelion cushions and pine cones.
//!
//! `floor(u)` names the part (0 receptacle floor, 1 closed bud, 2 open corolla
//! cup, 3 central anther spire, 4 coarse fallback disc) and `fract(u)` holds
//! the radial share from the disc centre (0 to 1), so shading stays invariant
//! when a flower head tilts or fuses with its stem. `floor(v)` carries each
//! floret's random identity and `fract(v)` runs from base to tip.

use crate::Mesh;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::f32::consts::TAU;

/// Pack `(part, radial_u, floret_who, height_along)` into UV coordinates.
fn pack_uv(part: u32, radial: f32, who: f32, along: f32) -> [f32; 2] {
    [part as f32 + 0.01 + 0.98 * radial.clamp(0.0, 1.0), (who * 256.0).floor() + 0.01 + 0.98 * along.clamp(0.0, 1.0)]
}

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
                let core_t = 1.0 - smooth(0.05, 0.21, u + 0.025 * rng.gauss());
                if fine && core_t > 0.35 {
                    // Innermost primordia crowd into an irregular fuzzy green tangle of overlapping pointed scales.
                    self.center_tangle(&mut m, &mut rng, foot, axis, e1, e2, cell, h, core_t, orient, u, who);
                } else {
                    // Flat-topped, angular, tightly pressed closed buds unequal in size by a quarter.
                    self.closed_bud(&mut m, &mut rng, foot, axis, e1, e2, cell, h, sides, orient, u, who);
                }
            } else {
                // Open standing tubular floret with broad flared star-lobes and central anther column.
                self.open_corolla(&mut m, &mut rng, foot, axis, e1, e2, cell, h, open_t, sides, orient, u, who);
                if c < 2.5 {
                    self.anther_spire(&mut m, &mut rng, foot, axis, e1, e2, cell, h, open_t, orient, u, who);
                }
            }
        }
        m
    }

    /// Continuous receptacle floor underneath florets, or the coarse LOD disc itself.
    fn base_disc(&self, m: &mut Mesh, r: f32, coarse: f32, coarse_only: bool) {
        let (seg, rings): (usize, &[f32]) = if coarse_only && coarse >= 7.0 {
            (8, &[0.55, 1.01])
        } else if coarse_only {
            (12, &[0.32, 0.56, 0.80, 1.01])
        } else {
            (((40.0 / coarse).round() as usize).clamp(10, 40), &[0.25, 0.55, 0.82, 1.01])
        };
        let part = if coarse_only { 4 } else { 0 };
        let y_of = |u: f32| if coarse_only { self.crown_y(u) } else { self.surface_y(u) - 0.10 * self.tall };
        let center = m.push(v3(0.0, y_of(0.0), 0.0), V3::Y, pack_uv(part, 0.0, 0.0, 0.0));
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
                m.push(v3(rho * cs, y, rho * sn), n, pack_uv(part, u.min(1.0), 0.0, u.min(1.0)));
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

    /// Flat-topped, angular, tightly pressed closed bud unequal in size by a quarter,
    /// with a bevelled shoulder and a darker scaly cap on top (`along` near 1).
    #[allow(clippy::too_many_arguments)]
    fn closed_bud(
        &self,
        m: &mut Mesh,
        rng: &mut Rng,
        foot: V3,
        axis: V3,
        e1: V3,
        e2: V3,
        cell: f32,
        h: f32,
        sides: usize,
        orient: f32,
        rad: f32,
        who: f32,
    ) {
        // Buds vary by a quarter in width and height and lean slightly askew.
        let scale = rng.range(0.76, 1.24);
        let h_bud = h * rng.range(0.78, 1.22);
        let skew = (e1 * rng.gauss() + e2 * rng.gauss()) * (0.14 * cell);
        let r_base = 0.84 * cell * scale;
        let r_shoulder = 0.94 * cell * scale;
        let r_cap = 0.58 * cell * scale;
        let y_base = -0.10 * h_bud;
        let y_shoulder = 0.70 * h_bud;
        let y_cap = 0.94 * h_bud;
        // Irregular corner radii break circular symmetry so packed buds read angular.
        let mut jitter = [1.0f32; 5];
        for j in 0..sides.min(5) {
            jitter[j] = rng.range(0.84, 1.16);
        }
        let b0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(foot + dir * (r_base * jitter[j]) + axis * y_base, (dir * 0.95 + axis * 0.30).norm(), pack_uv(1, rad, who, 0.0));
        }
        let s0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(
                foot + skew * 0.6 + dir * (r_shoulder * jitter[j]) + axis * y_shoulder,
                (dir * 0.82 + axis * 0.57).norm(),
                pack_uv(1, rad, who, 0.62),
            );
        }
        let c0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(
                foot + skew + dir * (r_cap * jitter[j]) + axis * y_cap,
                (dir * 0.24 + axis * 0.97).norm(),
                pack_uv(1, rad, who, 0.85),
            );
        }
        // Slightly depressed/flat top centre carrying the darker cap bract tag (`along = 1.0`).
        let top = m.push(foot + skew * 1.15 + axis * (0.96 * h_bud), axis, pack_uv(1, rad, who, 1.0));
        let s = sides as u32;
        for j in 0..s {
            let k = (j + 1) % s;
            m.tri.push([b0 + j, b0 + k, s0 + j]);
            m.tri.push([b0 + k, s0 + k, s0 + j]);
            m.tri.push([s0 + j, s0 + k, c0 + j]);
            m.tri.push([s0 + k, c0 + k, c0 + j]);
            m.tri.push([c0 + j, c0 + k, top]);
        }
    }

    /// Crowded, leaning, pointed green bract tufts forming the fuzzy tangle at
    /// the very heart of a young sunflower disc.
    #[allow(clippy::too_many_arguments)]
    fn center_tangle(
        &self,
        m: &mut Mesh,
        rng: &mut Rng,
        foot: V3,
        axis: V3,
        e1: V3,
        e2: V3,
        cell: f32,
        h: f32,
        core_t: f32,
        orient: f32,
        rad: f32,
        who: f32,
    ) {
        // Three irregular overlapping pointed bract scales per central site lean inward and askew.
        for b in 0..3 {
            let a = orient + TAU * b as f32 / 3.0 + rng.range(-0.45, 0.45);
            let dir = e1 * a.cos() + e2 * a.sin();
            let side = e1 * -a.sin() + e2 * a.cos();
            let bh = h * rng.range(0.95, 1.55) * (0.95 + 0.25 * core_t);
            let bw = cell * rng.range(0.62, 1.02);
            // Lean inward toward the centre and sideways into neighbours for a matted green tangle.
            let lean = -e1 * (cell * 0.48 * core_t) + dir * (cell * rng.range(-0.35, 0.65)) + side * (cell * rng.range(-0.35, 0.35));
            let base_at = foot + dir * (0.28 * cell);
            let n_face = (axis * 0.80 + dir * 0.60).norm();
            let p0 = m.push(base_at - side * bw - axis * (0.06 * bh), n_face, pack_uv(1, rad, who, 0.16));
            let p1 = m.push(base_at + side * bw - axis * (0.06 * bh), n_face, pack_uv(1, rad, who, 0.16));
            let pm = m.push(base_at + lean * 0.5 + axis * (0.58 * bh), (axis * 0.88 + dir * 0.47).norm(), pack_uv(1, rad, who, 0.62));
            let pt = m.push(base_at + lean + axis * bh, axis, pack_uv(1, rad, who, 0.72));
            m.tri.push([p0, p1, pm]);
            m.tri.push([p0, pm, pt]);
            m.tri.push([p1, pt, pm]);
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
        rad: f32,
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
            m.push(foot + dir * r_base + axis * y_base, dir, pack_uv(2, rad, who, 0.0));
        }
        let t0 = m.p.len() as u32;
        for j in 0..sides {
            let a = orient + TAU * j as f32 / sides as f32;
            let dir = e1 * a.cos() + e2 * a.sin();
            m.push(foot + dir * r_throat + axis * y_throat, (dir * 0.65 + axis * 0.76).norm(), pack_uv(2, rad, who, 0.62));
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
            let tip = m.push(foot + dir * r_tip + axis * y_tip, tip_n, pack_uv(2, rad, who, 1.0));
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
        rad: f32,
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
            m.push(foot + dir * r_lo + axis * y_lo, (dir * 0.8 + axis * 0.6).norm(), pack_uv(3, rad, who, 0.12));
        }
        let tip = m.push(foot + lean + axis * y_hi, axis, pack_uv(3, rad, who, 1.0));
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
        let has_part = |want: u32| m.uv.iter().any(|u| u[0].floor() as u32 == want);
        assert!(has_part(0), "floor missing");
        assert!(has_part(1), "closed buds missing");
        assert!(has_part(2), "open corollas missing");
        assert!(has_part(3), "anther spires missing");
    }

    #[test]
    fn coarse_florets_stay_cheap_and_keep_the_disc_size() {
        let fine = SUNFLOWER_DISC.mesh();
        let mid = Florets { coarse: 2.0, ..SUNFLOWER_DISC }.mesh();
        let far = Florets { coarse: 4.0, ..SUNFLOWER_DISC }.mesh();
        let horizon = Florets { coarse: 8.0, ..SUNFLOWER_DISC }.mesh();
        assert!(mid.tri.len() * 4 < fine.tri.len(), "mid={} fine={}", mid.tri.len(), fine.tri.len());
        assert!(far.tri.len() < 120, "far={}", far.tri.len());
        assert!(horizon.tri.len() < 40, "horizon={}", horizon.tri.len());
        assert!((far.bounds().size().x - fine.bounds().size().x).abs() < 1.5);
        assert!((horizon.bounds().size().x - fine.bounds().size().x).abs() < 2.0);
        assert!(far.uv.iter().all(|u| u[0].floor() as u32 == 4));
        assert!(horizon.uv.iter().all(|u| u[0].floor() as u32 == 4));
    }

    #[test]
    fn every_floret_triangle_keeps_one_identity() {
        let m = Florets { count: 120, radius: 2.0, open: 0.0, ..SUNFLOWER_DISC }.mesh();
        for t in &m.tri {
            let parts = t.map(|i| m.uv[i as usize][0].floor());
            let ids = t.map(|i| m.uv[i as usize][1].floor());
            assert!(parts[0] == parts[1] && parts[1] == parts[2], "{parts:?}");
            assert!(ids[0] == ids[1] && ids[1] == ids[2], "{ids:?}");
        }
    }
}
