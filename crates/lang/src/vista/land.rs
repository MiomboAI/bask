//! `land`: the surface everything stands on, from the toes to the horizon.

use super::{Horizon, Viewpoint, Vista, REACH};
use crate::args::Want;
use crate::ast::{Arg, Span};
use crate::build::{Builder, Names};
use crate::error::{Error, Result};
use crate::group::Piece;
use crate::material::Mat;
use crate::place::Place;
use crate::sizes::counted;
use em_base::{hash, v3, Xf, V3};
use em_field::{Input, Program};
use em_geo::terrain::{terrain, Edge};
use std::collections::HashMap;

/// Triangles at which refinement stops, whatever is still missing.
const MOST: usize = 1_000_000;

/// Objects rest on relief as felt over this radius, cm.
const FOOT: f32 = 2.0;

/// A stone or trunk standing on soft ground (sand or snow) that dents or banks
/// drifts around its foot.
#[derive(Copy, Clone)]
pub(super) struct Footprint {
    pub x: f32,
    pub z: f32,
    pub r: f32,
    pub tall: f32,
    pub seed: u32,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Only loose granular media — snow and dry sand — drift and yield around
/// boulders and trunks; cohesive forest soil, turf and rock stay firm.
fn soft_stock(s: em_scene::sound::Stock) -> Option<bool> {
    if (0.25..0.35).contains(&s.speed) {
        if (0.15..0.45).contains(&s.density) {
            return Some(true);
        }
        if (1.45..1.75).contains(&s.density) {
            return Some(false);
        }
    }
    None
}

/// Height change, cm, where soft ground (snow or loose sand) yields or drifts
/// around stones and tree trunks.
pub(super) fn mould(p: V3, feet: &[Footprint], snow: bool, wind: [f32; 2]) -> f32 {
    let mut dh = 0.0f32;
    for fp in feet {
        let lim = 3.2 * fp.r;
        let (dx, dz) = (p.x - fp.x, p.z - fp.z);
        if dx.abs() > lim || dz.abs() > lim {
            continue;
        }
        let dist = dx.hypot(dz);
        let u = dist / fp.r;
        if u >= 3.2 {
            continue;
        }
        let fade = smoothstep(3.2, 2.2, u);
        let ph = hash::unit(fp.seed) * std::f32::consts::TAU;
        let th = dz.atan2(dx);
        let var = 1.0 + 0.26 * (2.0 * th + ph).sin() + 0.16 * (3.0 * th - ph * 1.7).cos();
        let dot = (dx * wind[0] + dz * wind[1]) / dist.max(1e-3);
        let delta = if snow {
            if fp.tall >= 120.0 {
                // Recessed tree-well around the root flare and swept teardrop drift.
                let rad = fp.r.clamp(12.0, 28.0);
                let well = -0.52 * rad * smoothstep(1.85, 0.72, u) * (0.75 + 0.25 * var);
                let drift = 0.44 * rad * (0.35 + 0.65 * dot.max(0.0)) * var * (-((u - 1.85) / 0.65).powi(2)).exp();
                well + drift
            } else {
                // Wind-packed snow cushion banking against a stone and lee scour hollow.
                let bank = 0.28 * fp.r * (0.35 + 0.65 * (0.5 + 0.5 * dot)) * var * (-((u - 1.18) / 0.55).powi(2)).exp();
                let scour = -0.12 * fp.r * (-dot).max(0.0) * (-((u - 1.35) / 0.42).powi(2)).exp();
                bank + scour
            }
        } else if fp.tall < 240.0 && fp.tall >= 16.0 && fp.r >= 14.0 {
            // Loose sand settles slightly around a heavy boulder and banks into a gentle rim.
            let seat = -0.045 * fp.r * (-((u - 1.02) / 0.28).powi(2)).exp();
            let rim = 0.055 * fp.r * (0.55 + 0.45 * dot) * var * (-((u - 1.55) / 0.50).powi(2)).exp();
            seat + rim
        } else {
            0.0
        };
        dh += delta * fade;
    }
    dh
}

pub struct Land {
    /// Height over `p`, if a shape was given.
    shape: Option<Program>,
    /// Its material, whose relief is the land's as well: dunes and hills are
    /// treatments like any other.
    mat: Mat,
    /// What to subtract so that the origin lies at height 0, whatever the
    /// relief.
    level: f32,
    key: u64,
    at: Span,
    proof: bool,
}

impl Land {
    /// Loose ground that yields around stones and trunks: `Some(true)` for snow,
    /// `Some(false)` for loose sand, `None` for firm soil, turf, rock or paving.
    pub(super) fn soft(&self) -> Option<bool> {
        soft_stock(self.mat.stock)
    }

    /// Heights as seen with per-point footprint `foot` (or a single uniform
    /// footprint when `foot.len() == 1`).
    fn heights_foot(&self, p: &[V3], foot: &[f32]) -> Vec<f32> {
        let mut h = match &self.shape {
            Some(f) => f.eval_points_foot(p, foot).into_iter().map(|h| counted(h) - self.level).collect(),
            None => vec![-self.level; p.len()],
        };
        if let Some(d) = &self.mat.displace {
            let q: Vec<V3> = p.iter().zip(&h).map(|(p, &h)| v3(p.x, h, p.z)).collect();
            h.iter_mut().zip(d.eval_points_foot(&q, foot)).for_each(|(h, d)| *h += counted(d));
        }
        h
    }

    /// Heights as seen with samples `spacing` apart.
    fn heights(&self, p: &[V3], spacing: &[f32]) -> Vec<f32> {
        let needs_foot = self.shape.as_ref().is_some_and(|f| f.reads(Input::Foot))
            || self.mat.displace.as_ref().is_some_and(|f| f.reads(Input::Foot));
        if needs_foot {
            let foot: Vec<f32> = spacing.iter().map(|&s| s * 0.25).collect();
            self.heights_foot(p, &foot)
        } else {
            self.heights_foot(p, &[0.0])
        }
    }

    /// Heights at some places as felt by a foot.
    pub fn over(&self, p: &[V3]) -> Vec<f32> {
        self.heights_foot(p, &[FOOT * 0.25])
    }

    /// Conservative `[lo, hi]` bounds on `over()` across the rectangle `x × z`.
    pub fn bounds(&self, x: [f32; 2], z: [f32; 2]) -> [f32; 2] {
        let foot = [FOOT * 0.25; 2];
        let mut h = match &self.shape {
            Some(f) => {
                let [lo, hi] = f.eval_bounds(x, [0.0, 0.0], z, foot);
                [lo - self.level, hi - self.level]
            }
            None => [-self.level, -self.level],
        };
        if let Some(d) = &self.mat.displace {
            let [dlo, dhi] = d.eval_bounds(x, h, z, foot);
            h = [h[0] + dlo, h[1] + dhi];
        }
        h
    }

    /// Height at one place.
    pub fn at(&self, x: f32, z: f32) -> f32 {
        if self.proof {
            return 0.0;
        }
        self.over(&[v3(x, 0.0, z)])[0]
    }

    /// Heights and best-fit plane slopes for many `(x, z, r)` patches in one
    /// batched field evaluation, deduplicating shared patch edge probes.
    pub fn lies(&self, queries: &[(f32, f32, f32)]) -> Vec<(f32, f32, f32)> {
        if queries.is_empty() {
            return vec![];
        }
        let needs_foot = self.shape.as_ref().is_some_and(|f| f.reads(Input::Foot))
            || self.mat.displace.as_ref().is_some_and(|f| f.reads(Input::Foot));
        if queries.len() <= 8 {
            let mut p = Vec::with_capacity(queries.len() * 5);
            let mut foot = if needs_foot { Vec::with_capacity(queries.len() * 5) } else { vec![] };
            for &(x, z, r) in queries {
                p.extend([
                    v3(x - r, 0.0, z),
                    v3(x + r, 0.0, z),
                    v3(x, 0.0, z - r),
                    v3(x, 0.0, z + r),
                    v3(x, 0.0, z),
                ]);
                if needs_foot {
                    let f = r.max(FOOT) * 0.25;
                    foot.extend([f; 5]);
                }
            }
            let h = if needs_foot { self.heights_foot(&p, &foot) } else { self.heights_foot(&p, &[0.0]) };
            return queries
                .iter()
                .zip(h.chunks_exact(5))
                .map(|(&(_, _, r), h)| ((h[0] + h[1] + h[2] + h[3] + h[4]) / 5.0, (h[1] - h[0]) / (2.0 * r), (h[3] - h[2]) / (2.0 * r)))
                .collect();
        }
        let mut map: HashMap<(u32, u32, u32), u32> = HashMap::with_capacity(queries.len() * 4);
        let mut p = Vec::with_capacity(queries.len() * 4);
        let mut foot = if needs_foot { Vec::with_capacity(queries.len() * 4) } else { vec![] };
        let mut idx = Vec::with_capacity(queries.len() * 5);
        for &(x, z, r) in queries {
            let f = if needs_foot { r.max(FOOT) * 0.25 } else { 0.0 };
            let fk = f.to_bits();
            for (qx, qz) in [(x - r, z), (x + r, z), (x, z - r), (x, z + r), (x, z)] {
                let key = ((qx + 0.0).to_bits(), (qz + 0.0).to_bits(), fk);
                let id = *map.entry(key).or_insert_with(|| {
                    let id = p.len() as u32;
                    p.push(v3(qx, 0.0, qz));
                    if needs_foot {
                        foot.push(f);
                    }
                    id
                });
                idx.push(id);
            }
        }
        let h = if needs_foot { self.heights_foot(&p, &foot) } else { self.heights_foot(&p, &[0.0]) };
        queries
            .iter()
            .zip(idx.chunks_exact(5))
            .map(|(&(_, _, r), c)| {
                let (h0, h1, h2, h3, h4) = (
                    h[c[0] as usize],
                    h[c[1] as usize],
                    h[c[2] as usize],
                    h[c[3] as usize],
                    h[c[4] as usize],
                );
                ((h0 + h1 + h2 + h3 + h4) / 5.0, (h1 - h0) / (2.0 * r), (h3 - h2) / (2.0 * r))
            })
            .collect()
    }
}

impl Builder<'_> {
    pub(super) fn land(&mut self, args: &[Arg], at: Span, names: &Names) -> Result<(Land, Place)> {
        let want = [("height".into(), Want::Field)];
        let got = self.arguments("land", &want, false, args, names)?;
        let shape = match got.fields.get("height") {
            Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
            None => None,
        };
        let mat = self.surface(got.mat, &got.edits, at)?;
        let key = hash::combine64(mat.key, shape.as_ref().map_or(0x1a9d, |f| f.key()));
        let mut land = Land { shape, mat, level: 0.0, key, at, proof: self.cache.proof };
        if !land.proof {
            land.level = land.at(0.0, 0.0);
        }
        land.key = hash::combine64(land.key, land.level.to_bits() as u64);
        Ok((land, got.place))
    }

    pub(super) fn raise_land(
        &mut self,
        l: &Land,
        v: &Vista,
        end: &Horizon,
        view: &Viewpoint,
        feet: &[Footprint],
        wind: [f32; 2],
    ) -> Result<Piece> {
        let soft = l.soft();
        let active = if soft.is_some() { feet } else { &[] };
        let mut key = [view.key(), v.at.y.to_bits() as u64, end.key()].into_iter().fold(l.key, hash::combine64);
        for fp in active {
            key = [fp.x.to_bits(), fp.z.to_bits(), fp.r.to_bits(), fp.tall.to_bits(), fp.seed]
                .into_iter()
                .fold(key, |k, n| hash::combine64(k, n as u64));
        }
        if !active.is_empty() {
            key = hash::combine64(key, wind[0].to_bits() as u64 ^ ((wind[1].to_bits() as u64) << 32));
        }
        let at = v.at;
        let mesh = || {
            let excess = |e: &Edge| {
                let mid = e.mid + at;
                let to_eye = view.nearest(mid);
                // The size of a pixel there; out of the picture only shadows
                // and reflections are left to notice anything.
                let unseen = if view.sees(mid, e.len) { 1.0 } else { 8.0 };
                let away = to_eye.len().max(1.0) * unseen;
                let (px, net) = (view.pixel * away, view.net * away);
                // Seen at a low angle a pixel is long, and shading in it
                // averages out over its length; outlines do not.
                let long = 1.0 / e.n.dot(to_eye.norm()).abs().max(1e-3).sqrt();
                let outline = (e.len / (3.0 * px)).min(e.error / (0.35 * px));
                // A picture of shapes shows less of how it is shaded, but what lies on it must not come to lie under it.
                let shading = (e.len / (3.0 * net * long)).min(e.error / (0.02 * e.len));
                (e.len / (40.0 * px * long)).max(outline).max(shading)
            };
            let heights = |p: &[V3], s: &[f32]| {
                l.heights(p, s)
                    .iter()
                    .zip(p)
                    .map(|(h, p)| {
                        let w = *p + at;
                        let drift = match soft {
                            Some(snow) if !active.is_empty() => mould(w, active, snow, wind),
                            _ => 0.0,
                        };
                        h + end.rise(w) + drift
                    })
                    .collect()
            };
            Ok((terrain(REACH, MOST, &heights, &excess), false))
        };
        Ok(Piece {
            shape: self.shape(key, &[], mesh).map_err(|msg| Error::new(l.at, msg))?,
            xf: Xf::translate(v.at),
            mats: vec![l.mat.clone()].into(),
            id: v.id,
            light: None,
            no_shadow: false,
            off_camera: false,
            slight: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loose_sand_and_snow_mould_around_boulders_and_trunks() {
        let trunk = Footprint { x: 0.0, z: 0.0, r: 22.0, tall: 600.0, seed: 7 };
        let rock = Footprint { x: 0.0, z: 0.0, r: 25.0, tall: 35.0, seed: 11 };
        let wind = [1.0, 0.0];
        // A tree trunk on snow forms a recessed well at its collar and a wind-swept drift downwind.
        assert!(mould(v3(20.0, 0.0, 0.0), &[trunk], true, wind) < -3.0);
        assert!(mould(v3(42.0, 0.0, 0.0), &[trunk], true, wind) > 2.0);
        assert_eq!(mould(v3(150.0, 0.0, 0.0), &[trunk], true, wind), 0.0);
        // A boulder on loose sand settles slightly at its collar and banks a gentle rim outside.
        assert!(mould(v3(25.0, 0.0, 0.0), &[rock], false, wind) < 0.0);
        assert!(mould(v3(42.0, 0.0, 0.0), &[rock], false, wind) > 0.0);
        // Only snow and sand are soft; default forest soil, turf, and rock stay firm.
        assert_eq!(soft_stock(em_scene::sound::Stock { density: 0.3, speed: 0.3, ring: 1.0 }), Some(true));
        assert_eq!(soft_stock(em_scene::sound::Stock { density: 1.6, speed: 0.3, ring: 1.0 }), Some(false));
        assert_eq!(soft_stock(em_scene::sound::Stock::default()), None);
        assert_eq!(soft_stock(em_scene::sound::Stock { density: 2.6, speed: 2.0, ring: 6.0 }), None);
    }
}
