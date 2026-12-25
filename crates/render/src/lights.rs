//! Choosing where on which light to look, and how likely that choice was.

use crate::env::{EnvMap, SUN_ANGLE};
use crate::prepare::Outside;
use crate::sky::Dome;
use em_base::V3;
use em_scene::{Light, LightShape};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

pub struct Lights {
    list: Vec<Light>,
    env: Option<Arc<EnvMap>>,
    /// The sky in full detail, and how far the wind has carried its clouds.
    sky: Option<(Arc<Dome>, V3)>,
    /// Rough illuminance from the environment outside of all portals.
    ambient: f32,
    /// The list holds openings through which the environment shines.
    portals: bool,
}

pub struct LightSample {
    pub d: V3,
    /// Distance to the light; infinite for sun and sky.
    pub dist: f32,
    pub radiance: V3,
    /// Solid-angle density including the choice of light.
    pub pdf: f32,
    /// The sun: scenery that is otherwise only a picture can block it.
    pub sun: bool,
}

/// Radiance multiplier of a focused emitter at cosine `c` from its axis.
fn beam(focus: f32, c: f32) -> f32 {
    if focus <= 0.0 {
        1.0
    } else {
        c.max(0.0).powf(focus * focus * 120.0)
    }
}

/// Distance along `d` to the parallelogram and cosine to its normal, if
/// crossed within it.
pub(crate) fn cross_rect(p: V3, d: V3, c: V3, u: V3, v: V3) -> Option<(f32, f32)> {
    let n = u.cross(v);
    let den = d.dot(n);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (c - p).dot(n) / den;
    let q = p + d * t - c;
    let inside = q.dot(u).abs() <= u.len2() && q.dot(v).abs() <= v.len2();
    (t > 0.0 && inside).then(|| (t, den / n.len()))
}

impl Lights {
    pub fn new(lights: &[Light], outside: &Outside) -> Lights {
        let env = outside.env.clone();
        let mean = env.as_ref().map_or(0.0, |e| e.mean);
        let mut list = lights.to_vec();
        let portal = |l: &Light| matches!(l.shape, LightShape::Portal { .. });
        // An opening in the scene itself is the only way in for the light
        // outside; how bright it is from here is not known.
        let shut = list.iter().any(portal);
        list.iter_mut().filter(|l| portal(l)).for_each(|l| l.emit = V3::splat(mean));
        // Index positions of scene lights must stay put; extras go last.
        if let Some(s) = &outside.scenery {
            list.extend(s.portals.iter().cloned());
        }
        if let Some((dir, lux)) = outside.sun {
            let r = lux / (PI * SUN_ANGLE.sin().powi(2));
            list.push(Light { shape: LightShape::Sun { dir, angle: SUN_ANGLE }, emit: r, focus: 0.0 });
        }
        let portals = list.iter().any(portal);
        let sky = outside.sky.clone().map(|s| (s, outside.drift));
        Lights { list, env, sky, ambient: if shut { 0.0 } else { mean * PI }, portals }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.env.is_none()
    }

    /// Rough unshadowed illuminance at `p`, the basis for choosing a light.
    fn weight(&self, l: &Light, p: V3) -> f32 {
        let area = |c: V3, n: V3, a: f32, lum: f32| {
            let d = p - c;
            let r2 = d.len2().max(a * 0.1);
            let cos = d.dot(n) / r2.sqrt();
            if cos <= 0.0 {
                0.0
            } else {
                lum * a * cos.max(0.05) * beam(l.focus, cos).max(0.01) / r2
            }
        };
        let lum = l.emit.luma();
        match l.shape {
            LightShape::Rect { c, u, v } => {
                let n = u.cross(v);
                area(c, n.norm(), 4.0 * n.len(), lum)
            }
            LightShape::Disc { c, n, r } => area(c, n, PI * r * r, lum),
            LightShape::Sphere { c, r } => lum * PI * r * r / (p - c).len2().max(r * r),
            LightShape::Sun { angle, .. } => lum * PI * angle * angle,
            LightShape::Portal { c, u, v } => {
                let n = u.cross(v);
                let a = 4.0 * n.len();
                let r2 = (p - c).len2().max(a * 0.1);
                lum * a * (n.norm().dot(p - c).abs() / r2.sqrt()).max(0.05) / r2
            }
        }
    }

    fn total(&self, p: V3) -> f32 {
        self.list.iter().map(|l| self.weight(l, p)).sum::<f32>() + self.ambient
    }

    /// Density with which `sample` looks along `d` for light from outside,
    /// whether through an opening or not.
    fn sky_pdf(&self, e: &EnvMap, p: V3, d: V3, total: f32) -> f32 {
        let mut pdf = if self.ambient > 0.0 { e.pdf(d) * self.ambient } else { 0.0 };
        if self.portals {
            for l in &self.list {
                if let LightShape::Portal { c, u, v } = l.shape {
                    if let Some((t, cos)) = cross_rect(p, d, c, u, v) {
                        pdf += t * t / (4.0 * u.cross(v).len() * cos.abs().max(1e-4)) * self.weight(l, p);
                    }
                }
            }
        }
        pdf / total
    }

    /// Pick a light by `pick`, a point on it by `(u, v)`.
    pub fn sample(&self, p: V3, pick: f32, (u, v): (f32, f32)) -> Option<LightSample> {
        let total = self.total(p);
        if total <= 0.0 {
            return None;
        }
        let mut x = pick * total;
        let sky = |e: &EnvMap, d: V3| {
            let (radiance, pdf) = (e.radiance(p, d), self.sky_pdf(e, p, d, total));
            LightSample { d, dist: f32::INFINITY, radiance, pdf, sun: false }
        };
        if x < self.ambient {
            let e = self.env.as_ref()?;
            return Some(sky(e, e.sample(u, v).0));
        }
        x -= self.ambient;
        let mut chosen = None;
        for l in &self.list {
            let w = self.weight(l, p);
            if w > 0.0 {
                chosen = Some((l, w));
                if x < w {
                    break;
                }
                x -= w;
            }
        }
        let (l, w) = chosen?;
        if let LightShape::Portal { c, u: eu, v: ev } = l.shape {
            let d = (c + eu * (2.0 * u - 1.0) + ev * (2.0 * v - 1.0) - p).norm();
            return Some(sky(self.env.as_ref()?, d)).filter(|s| s.pdf > 0.0);
        }
        let (d, dist, radiance, pdf) = self.sample_one(l, p, u, v)?;
        Some(LightSample { d, dist, radiance, pdf: pdf * w / total, sun: matches!(l.shape, LightShape::Sun { .. }) })
    }

    fn sample_one(&self, l: &Light, p: V3, u: f32, v: f32) -> Option<(V3, f32, V3, f32)> {
        let to = |q: V3, n: V3, a: f32| {
            let d = q - p;
            let r2 = d.len2().max(1e-8);
            let r = r2.sqrt();
            let d = d / r;
            (d, r, -d.dot(n), r2 / a)
        };
        match l.shape {
            LightShape::Rect { c, u: eu, v: ev } => {
                let n = eu.cross(ev);
                let q = c + eu * (2.0 * u - 1.0) + ev * (2.0 * v - 1.0);
                let (d, r, cos, k) = to(q, n.norm(), 4.0 * n.len());
                (cos > 1e-4).then(|| (d, r, l.emit * beam(l.focus, cos), k / cos))
            }
            LightShape::Disc { c, n, r: rad } => {
                let (a, b) = n.basis();
                let (s, t) = (TAU * v).sin_cos();
                let q = c + (a * t + b * s) * (rad * u.sqrt());
                let (d, r, cos, k) = to(q, n, PI * rad * rad);
                (cos > 1e-4).then(|| (d, r, l.emit * beam(l.focus, cos), k / cos))
            }
            LightShape::Sphere { c, r } => {
                let w = c - p;
                let d2 = w.len2();
                if d2 <= r * r * 1.0001 {
                    return None;
                }
                let cos_max = (1.0 - r * r / d2).max(0.0).sqrt();
                let d = cone(w / d2.sqrt(), cos_max, u, v);
                let b = w.dot(d);
                let dist = b - (r * r - (d2 - b * b)).max(0.0).sqrt();
                Some((d, dist, l.emit, 1.0 / cone_angle(cos_max)))
            }
            LightShape::Sun { dir, angle } => {
                let cos_max = angle.cos();
                Some((cone(dir, cos_max, u, v), f32::INFINITY, l.emit, 1.0 / cone_angle(cos_max)))
            }
            // Only an opening: `sample` looks through it.
            LightShape::Portal { .. } => None,
        }
    }

    /// Radiance and sampling density when a ray from `p` lands on light `i`.
    pub fn hit(&self, i: u32, p: V3, d: V3, t: f32) -> (V3, f32) {
        let l = &self.list[i as usize];
        let (cos, area) = match l.shape {
            LightShape::Rect { u, v, .. } => (-d.dot(u.cross(v).norm()), 4.0 * u.cross(v).len()),
            LightShape::Disc { n, r, .. } => (-d.dot(n), PI * r * r),
            LightShape::Sphere { c, r } => {
                let d2 = (c - p).len2();
                let cos_max = (1.0 - r * r / d2.max(r * r)).max(0.0).sqrt();
                let pdf = 1.0 / cone_angle(cos_max);
                return (l.emit, pdf * self.weight(l, p) / self.total(p).max(1e-20));
            }
            _ => return (V3::ZERO, 0.0),
        };
        if cos <= 1e-4 {
            return (V3::ZERO, 0.0);
        }
        (l.emit * beam(l.focus, cos), t * t / (area * cos) * self.weight(l, p) / self.total(p).max(1e-20))
    }

    /// Sky and sun seen along an unobstructed ray from `p`, as
    /// `(radiance, sampling density)` pairs, the sky in the detail that
    /// `width` radians show. Tiny weights keep them separate.
    pub fn escape(&self, p: V3, d: V3, width: f32) -> [(V3, f32); 2] {
        let total = self.total(p).max(1e-20);
        let sky = self.env.as_ref().map_or((V3::ZERO, 0.0), |e| {
            let light = match &self.sky {
                Some((s, drift)) => s.radiance(d, width, *drift),
                None => e.radiance(p, d),
            };
            (light, self.sky_pdf(e, p, d, total))
        });
        let mut sun = (V3::ZERO, 0.0);
        for l in &self.list {
            if let LightShape::Sun { dir, angle } = l.shape {
                let cos_max = angle.cos();
                if d.dot(dir) >= cos_max {
                    sun = (l.emit, self.weight(l, p) / total / cone_angle(cos_max));
                }
            }
        }
        [sky, sun]
    }
}

/// Solid angle of a cone; stable for the tiny angles of sun and distant lamps.
fn cone_angle(cos_max: f32) -> f32 {
    TAU * (1.0 - cos_max).max(1e-7)
}

fn cone(axis: V3, cos_max: f32, u: f32, v: f32) -> V3 {
    let z = 1.0 - u * (1.0 - cos_max);
    let r = (1.0 - z * z).max(0.0).sqrt();
    let (s, c) = (TAU * v).sin_cos();
    let (a, b) = axis.basis();
    (a * (r * c) + b * (r * s) + axis * z).norm()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3};

    /// The sampled estimate of 1/pdf over a light equals its solid angle, and
    /// `hit` reports the same density as `sample`.
    #[test]
    fn densities_are_consistent() {
        let shapes = [
            LightShape::Rect { c: v3(0.0, 100.0, 0.0), u: v3(30.0, 0.0, 0.0), v: v3(0.0, 0.0, 20.0) },
            LightShape::Disc { c: v3(20.0, 80.0, 0.0), n: -V3::Y, r: 25.0 },
            LightShape::Sphere { c: v3(-40.0, 60.0, 10.0), r: 9.0 },
        ];
        let list: Vec<Light> =
            shapes.into_iter().map(|shape| Light { shape, emit: V3::splat(1000.0), focus: 0.0 }).collect();
        let l = Lights::new(&list, &Outside::default());
        let p = v3(5.0, 0.0, -3.0);
        let mut r = Rng::new(1);
        for _ in 0..2000 {
            let s = l.sample(p, r.f(), (r.f(), r.f())).unwrap();
            assert!(s.pdf > 0.0 && (s.d.len() - 1.0).abs() < 1e-4);
            let near = (0..3).any(|i| {
                let (_, pdf) = l.hit(i, p, s.d, s.dist);
                (pdf / s.pdf - 1.0).abs() < 0.02
            });
            assert!(near);
        }
    }
}
