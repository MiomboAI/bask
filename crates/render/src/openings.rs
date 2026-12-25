//! Windows: openings through which the light from outside is sampled.

use crate::env::EnvMap;
use crate::table::Table;
use em_base::V3;
use em_scene::LightShape;

/// Cells along the longer side of the picture that a window makes.
const CELLS: f32 = 40.0;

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
    picture: Option<Table>,
}

impl Opening {
    /// `None` for lights that are no openings.
    pub fn new(shape: &LightShape, lum: f32) -> Option<Opening> {
        let LightShape::Portal { c, u, v } = *shape else { return None };
        let n = u.cross(v);
        Some(Opening { c, u, v, n: n.norm(), area: 4.0 * n.len(), lum, picture: None })
    }

    /// An opening in scenery that `env` is a picture of. The picture sticks to
    /// the pane, so each spot of the pane looks the same from everywhere.
    pub fn onto(shape: &LightShape, env: &EnvMap, center: V3) -> Option<Opening> {
        let o = Opening::new(shape, 0.0)?;
        let cell = 2.0 * o.u.len().max(o.v.len()) / CELLS;
        let [w, h] = [o.u, o.v].map(|a| (2.0 * a.len() / cell).round().max(1.0) as usize);
        let light = |x: usize, y: usize| {
            let q = o.point((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            env.radiance(center, (q - center).norm()).luma()
        };
        let mean = Table::new(w, h, light).sum / (w * h) as f32;
        // Dark spots keep a small share: the picture is only this fine.
        let picture = Table::new(w, h, |x, y| light(x, y) + 0.03 * mean);
        (mean > 0.0).then_some(Opening { lum: mean, picture: Some(picture), ..o })
    }

    fn point(&self, x: f32, y: f32) -> V3 {
        self.c + self.u * (2.0 * x - 1.0) + self.v * (2.0 * y - 1.0)
    }

    /// Rough illuminance at `p`.
    pub fn weight(&self, p: V3) -> f32 {
        let d = p - self.c;
        let r2 = d.len2().max(self.area * 0.1);
        self.lum * self.area * (self.n.dot(d).abs() / r2.sqrt()).max(0.05) / r2
    }

    /// Direction from `p` to a point of the opening, and its density.
    pub fn sample(&self, p: V3, (a, b): (f32, f32)) -> Option<(V3, f32)> {
        let (x, y) = self.picture.as_ref().map_or((a, b), |t| t.sample(a, b));
        let d = self.point(x, y) - p;
        let r = d.len().max(1e-4);
        let cos = d.dot(self.n).abs() / r;
        let share = self.picture.as_ref().map_or(1.0, |t| t.density(x, y));
        (cos > 1e-4).then(|| (d / r, share * r * r / (self.area * cos)))
    }

    /// Density of `sample` in direction `d`, 0 beside the opening.
    pub fn pdf(&self, p: V3, d: V3) -> f32 {
        self.cross(p, d).map_or(0.0, |(t, x, y)| {
            let share = self.picture.as_ref().map_or(1.0, |i| i.density(x, y));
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
        let mut angles = vec![];
        for o in [Opening::new(&shape, 1.0).unwrap(), Opening::onto(&shape, &env, V3::ZERO).unwrap()] {
            let mut r = Rng::new(5);
            let n = 20_000;
            let mut sum = 0.0;
            for _ in 0..n {
                let (d, pdf) = o.sample(p, (r.f(), r.f())).unwrap();
                assert!((o.pdf(p, d) / pdf - 1.0).abs() < 0.02 || pdf > 0.0 && o.pdf(p, d) == 0.0);
                sum += 1.0 / pdf / n as f32;
            }
            angles.push(sum);
        }
        assert!((angles[0] / angles[1] - 1.0).abs() < 0.03, "{angles:?}");
    }
}
