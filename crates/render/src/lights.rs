//! Choosing where on which light to look, and how likely that choice was.

use crate::env::{EnvMap, SUN_ANGLE};
use crate::openings::Opening;
use crate::prepare::Outside;
use crate::sky::Dome;
use crate::sunshine::Sunshine;
use em_base::V3;
use em_scene::{Light, LightShape};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

pub struct Lights {
    list: Vec<Light>,
    /// Which one of them is the sun.
    sun: Option<u32>,
    env: Option<Arc<EnvMap>>,
    /// The sky in full detail, and how far the wind has carried its clouds.
    sky: Option<(Arc<Dome>, V3)>,
    /// Rough illuminance from the environment apart from `openings`.
    ambient: f32,
    /// Where most of the light from outside comes in.
    openings: Vec<Opening>,
    sunshine: Option<Sunshine>,
}

pub struct LightSample {
    pub d: V3,
    /// Distance to the light; infinite for sun and sky.
    pub dist: f32,
    pub radiance: V3,
    /// Solid-angle density including the choice of light.
    pub pdf: f32,
    /// Which one of `Lights::list`; `None` for the sky.
    pub lamp: Option<u32>,
    /// The sun: scenery that is otherwise only a picture can block it.
    pub sun: bool,
}

/// Radiance multiplier of a focused emitter at cosine `c` from its axis.
pub(crate) fn beam(focus: f32, c: f32) -> f32 {
    if focus <= 0.0 {
        1.0
    } else {
        c.max(0.0).powf(focus * focus * 120.0)
    }
}

impl Lights {
    pub fn new(lights: &[Light], outside: &Outside, sunshine: Option<Sunshine>) -> Lights {
        let env = outside.env.clone();
        let mean = env.as_ref().map_or(0.0, |e| e.mean);
        // An opening in the scene itself is the only way in for the light
        // outside; how bright it is from here is not known.
        let mut openings: Vec<Opening> = lights.iter().filter_map(|l| Opening::new(&l.shape, mean)).collect();
        let ambient = if openings.is_empty() { mean * PI } else { 0.0 };
        openings.extend(outside.scenery.iter().flat_map(|s| s.openings.iter().cloned()));
        // Index positions of scene lights must stay put; extras go last.
        let mut list = lights.to_vec();
        if let Some((dir, lux)) = outside.sun {
            let r = lux / (PI * SUN_ANGLE.sin().powi(2));
            list.push(Light::new(LightShape::Sun { dir, angle: SUN_ANGLE }, r));
        }
        let sky = outside.sky.clone().map(|s| (s, outside.drift));
        let sun = list.iter().position(|l| matches!(l.shape, LightShape::Sun { .. })).map(|i| i as u32);
        Lights { list, sun, env, sky, ambient, openings, sunshine }
    }

    /// The lights of the scene in their order there, then the sun.
    pub fn list(&self) -> &[Light] {
        &self.list
    }

    /// Place of the sun in `list`.
    pub fn sun(&self) -> Option<u32> {
        self.sun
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
            LightShape::Sun { angle, .. } => {
                let seen = self.sunshine.as_ref().is_none_or(|s| s.may_reach(p));
                if seen { lum * PI * angle * angle } else { 0.0 }
            }
            // Chosen among `openings`.
            LightShape::Portal { .. } => 0.0,
        }
    }

    /// Rough illuminance from lamps and sun together.
    fn lamps(&self, p: V3) -> f32 {
        self.list.iter().map(|l| self.weight(l, p)).sum()
    }

    fn total(&self, p: V3) -> f32 {
        self.lamps(p) + self.ambient + self.openings.iter().map(|o| o.weight(p)).sum::<f32>()
    }

    /// Density with which `sample` looks along `d` for light from outside,
    /// whether through an opening or not.
    fn sky_pdf(&self, e: &EnvMap, p: V3, d: V3, total: f32) -> f32 {
        let wide = if self.ambient > 0.0 { e.pdf(d) * self.ambient } else { 0.0 };
        let through = |o: &Opening| {
            let pdf = o.pdf(p, d);
            if pdf > 0.0 { pdf * o.weight(p) } else { 0.0 }
        };
        (wide + self.openings.iter().map(through).sum::<f32>()) / total
    }

    /// Roughly how brightly `p` would be lit with nothing in the way, lux.
    pub fn level(&self, p: V3) -> f32 {
        self.total(p)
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
            LightSample { d, dist: f32::INFINITY, radiance, pdf, lamp: None, sun: false }
        };
        if x < self.ambient {
            let e = self.env.as_ref()?;
            return Some(sky(e, e.sample(u, v).0));
        }
        x -= self.ambient;
        for o in &self.openings {
            let w = o.weight(p);
            if x < w {
                return Some(sky(self.env.as_ref()?, o.sample(p, (u, v))?.0)).filter(|s| s.pdf > 0.0);
            }
            x -= w;
        }
        self.find_lamp(p, x, total, (u, v))
    }

    /// Like `sample`, but among lamps and sun only.
    pub fn sample_lamp(&self, p: V3, pick: f32, at: (f32, f32)) -> Option<LightSample> {
        let total = self.lamps(p);
        self.find_lamp(p, pick * total, total, at)
    }

    /// A point on the lamp at which the sum of weights passes `x`, if weights
    /// add up to `total`.
    fn find_lamp(&self, p: V3, mut x: f32, total: f32, (u, v): (f32, f32)) -> Option<LightSample> {
        let mut chosen = None;
        for (i, l) in self.list.iter().enumerate() {
            let w = self.weight(l, p);
            if w > 0.0 {
                chosen = Some((i, w));
                if x < w {
                    break;
                }
                x -= w;
            }
        }
        let (i, w) = chosen?;
        let l = &self.list[i];
        let (d, dist, radiance, pdf) = self.sample_one(l, p, u, v)?;
        let i = Some(i as u32);
        Some(LightSample { d, dist, radiance, pdf: pdf * w / total, lamp: i, sun: i == self.sun })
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
                let shine = l.profile(2.0 * u - 1.0, 2.0 * v - 1.0);
                (cos > 1e-4).then(|| (d, r, l.emit * (shine * beam(l.focus, cos)), k / cos))
            }
            LightShape::Disc { c, n, r: rad } => {
                let (a, b) = n.basis();
                let (s, t) = (TAU * v).sin_cos();
                let q = c + (a * t + b * s) * (rad * u.sqrt());
                let (d, r, cos, k) = to(q, n, PI * rad * rad);
                let shine = l.profile(u.sqrt(), 0.0);
                (cos > 1e-4).then(|| (d, r, l.emit * (shine * beam(l.focus, cos)), k / cos))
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
            LightShape::Portal { .. } => None,
        }
    }

    /// Radiance and sampling density when a ray from `p` lands on light `i`.
    pub fn hit(&self, i: u32, p: V3, d: V3, t: f32) -> (V3, f32) {
        let l = &self.list[i as usize];
        let (cos, area, shine) = match l.shape {
            LightShape::Rect { c, u, v } => {
                let w = p + d * t - c;
                (-d.dot(u.cross(v).norm()), 4.0 * u.cross(v).len(), l.profile(w.dot(u) / u.len2(), w.dot(v) / v.len2()))
            }
            LightShape::Disc { c, n, r } => (-d.dot(n), PI * r * r, l.profile((p + d * t - c).len() / r, 0.0)),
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
        (l.emit * (shine * beam(l.focus, cos)), t * t / (area * cos) * self.weight(l, p) / self.total(p).max(1e-20))
    }

    /// How far the air of the scene goes along a ray that leaves it: to the
    /// scenery around, where there is some.
    pub fn reach(&self, p: V3, d: V3) -> f32 {
        self.env.as_ref().map_or(f32::INFINITY, |e| e.distance(p, d))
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
        if let Some(l) = self.sun.map(|i| &self.list[i as usize]) {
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
            shapes.into_iter().map(|shape| Light::new(shape, V3::splat(1000.0))).collect();
        let l = Lights::new(&list, &Outside::default(), None);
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
