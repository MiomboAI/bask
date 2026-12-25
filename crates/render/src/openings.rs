//! Windows: openings through which the light from outside is sampled.

use crate::env::EnvMap;
use crate::lights::Glow;
use crate::table::{Grid, Table};
use em_base::{V3x8, V3};
use em_scene::LightShape;
use std::f32::consts::TAU;
use std::sync::Arc;

/// Cells along the longer side of the picture that a window makes.
const CELLS: f32 = 40.0;
/// Points along each side of the grid of those worth a look.
const LOOKS: usize = 64;

/// A parallelogram that lets the environment in.
#[derive(Clone)]
pub struct Opening {
    /// Centre and half-axes.
    c: V3,
    u: V3,
    v: V3,
    n: V3,
    area: f32,
    /// Mean luminance seen through it.
    lum: f32,
    /// How the light is spread over it, if that is known.
    picture: Option<Arc<Picture>>,
}

/// Brightness over an opening.
struct Picture {
    table: Table,
    /// Points worth a look, with the brightness there relative to the mean.
    looks: Grid<(f32, f32, f32)>,
}

/// A look through an opening.
pub struct Glimpse {
    pub d: V3,
    /// Solid-angle density of such looks.
    pub pdf: f32,
    /// Luminance there, if there is a picture of the view.
    pub lum: Option<f32>,
}

impl Opening {
    /// `None` for lights that are no openings.
    pub fn new(shape: &LightShape, lum: f32) -> Option<Opening> {
        let LightShape::Portal { c, u, v } = *shape else { return None };
        Some(Opening::across(c, u, v, lum))
    }

    fn across(c: V3, u: V3, v: V3, lum: f32) -> Opening {
        let n = u.cross(v);
        Opening { c, u, v, n: n.norm(), area: 4.0 * n.len(), lum, picture: None }
    }

    /// The same with `by` cm more on every side, but without a picture.
    pub fn wider(&self, by: f32) -> Opening {
        let longer = |a: V3| a * (1.0 + by / a.len());
        Opening::across(self.c, longer(self.u), longer(self.v), self.lum)
    }

    /// An opening in scenery that `env` is a picture of. The picture sticks to
    /// the pane, so each spot of the pane looks the same from everywhere.
    pub fn onto(shape: &LightShape, env: &EnvMap, center: V3) -> Option<Opening> {
        let pane = Opening::new(shape, 0.0)?;
        // Between texels the picture is smooth, so the light of a window
        // reaches a little past its edge. It is part of the opening too.
        let to = pane.c - center;
        let texel = to.len() * TAU / env.map.w as f32 / to.norm().dot(pane.n).abs().max(0.1);
        let o = pane.wider(1.5 * texel);
        let cell = 2.0 * o.u.len().max(o.v.len()) / CELLS;
        let [w, h] = [o.u, o.v].map(|a| (2.0 * a.len() / cell).round().max(1.0) as usize);
        let light = |x: usize, y: usize| {
            let q = o.point((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            env.radiance(V3x8::splat(center), V3x8::splat((q - center).norm())).lane(0).luma()
        };
        let mean = Table::new(w, h, light).sum / (w * h) as f32;
        // Dark spots keep a small share: the picture is only this fine.
        let table = Table::new(w, h, |x, y| light(x, y) + 0.03 * mean);
        let looks = Grid::new(LOOKS, |a, b| {
            let (x, y) = table.sample(a, b);
            (x, y, table.density(x, y))
        });
        (mean > 0.0).then(|| Opening { lum: mean, picture: Some(Arc::new(Picture { table, looks })), ..o })
    }

    /// Area as seen from direction `d`.
    pub fn area_from(&self, d: V3) -> f32 {
        self.area * self.n.dot(d).abs()
    }

    /// Point at `(x, y)` of the unit square.
    pub fn point(&self, x: f32, y: f32) -> V3 {
        self.c + self.u * (2.0 * x - 1.0) + self.v * (2.0 * y - 1.0)
    }

    /// How it shines from some distance, with light of colour `tint`.
    pub fn glow(&self, tint: V3) -> Glow {
        Glow {
            c: self.c,
            r: self.u.len() + self.v.len(),
            far: false,
            n: self.n,
            both: true,
            focus: 0.0,
            power: self.lum * self.area,
            near2: self.area * 0.1,
            tint,
        }
    }

    /// Look from `p` at a point of the opening.
    pub fn sample(&self, p: V3, (a, b): (f32, f32)) -> Option<Glimpse> {
        let (x, y, share) = self.picture.as_ref().map_or((a, b, 1.0), |i| *i.looks.at(a, b));
        let d = self.point(x, y) - p;
        let r = d.len().max(1e-4);
        let cos = d.dot(self.n).abs() / r;
        let lum = self.picture.is_some().then_some(self.lum * share);
        (cos > 1e-4).then(|| Glimpse { d: d / r, pdf: share * r * r / (self.area * cos), lum })
    }

    /// Density of `sample` in direction `d`, if that is through the opening.
    pub fn pdf(&self, p: V3, d: V3) -> Option<f32> {
        self.cross(p, d).map(|(t, x, y)| {
            let share = self.picture.as_ref().map_or(1.0, |i| i.table.density(x, y));
            share * t * t / (self.area * d.dot(self.n).abs().max(1e-4))
        })
    }

    /// Distance along `d` at which a ray from `p` passes, and where.
    pub fn cross(&self, p: V3, d: V3) -> Option<(f32, f32, f32)> {
        let den = d.dot(self.n);
        if den.abs() < 1e-9 {
            return None;
        }
        let t = (self.c - p).dot(self.n) / den;
        let q = p + d * t - self.c;
        // The axes may be oblique, so solve for both together.
        let (uu, uv, vv) = (self.u.len2(), self.u.dot(self.v), self.v.len2());
        let (qu, qv) = (q.dot(self.u), q.dot(self.v));
        let det = uu * vv - uv * uv;
        let (x, y) = ((qu * vv - qv * uv) / det, (qv * uu - qu * uv) / det);
        (t > 0.0 && x.abs() <= 1.0 && y.abs() <= 1.0).then(|| (t, x * 0.5 + 0.5, y * 0.5 + 0.5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3, Image};

    /// What `sample` reports is what `pdf` says of the same direction, and the
    /// mean of 1/pdf is the solid angle of the opening.
    #[test]
    fn densities_are_consistent() {
        let mut map = Image::new(64, 32);
        (0..64 * 32).for_each(|i| map.px[i] = V3::splat(1.0 + (i % 7) as f32));
        let env = EnvMap::new(map);
        let shape = LightShape::Portal { c: v3(-200.0, 30.0, -40.0), u: v3(5.0, 0.0, 60.0), v: v3(0.0, 70.0, 8.0) };
        let p = v3(12.0, 5.0, 9.0);
        for o in [Opening::new(&shape, 1.0).unwrap(), Opening::onto(&shape, &env, V3::ZERO).unwrap()] {
            let mut r = Rng::new(5);
            let n = 20_000;
            let all_around = |r: &mut Rng| {
                let (y, turn) = (r.range(-1.0, 1.0), TAU * r.f());
                let flat = (1.0 - y * y).sqrt();
                v3(flat * turn.cos(), y, flat * turn.sin())
            };
            let through = (0..10 * n).filter(|_| o.pdf(p, all_around(&mut r)).is_some()).count();
            let angle = 2.0 * TAU * through as f32 / (10 * n) as f32;
            let mut sum = 0.0;
            for _ in 0..n {
                let g = o.sample(p, (r.f(), r.f())).unwrap();
                assert!(o.pdf(p, g.d).is_none_or(|pdf| (pdf / g.pdf - 1.0).abs() < 0.02));
                sum += 1.0 / g.pdf / n as f32;
            }
            assert!((sum / angle - 1.0).abs() < 0.03, "{sum} for {angle}");
        }
    }
}
