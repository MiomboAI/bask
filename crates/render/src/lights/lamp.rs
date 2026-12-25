//! One light at a time: a point on it, and how densely its points are chosen.

use super::tree::{narrowness, Glow};
use em_base::V3;
use em_scene::{Light, LightShape};
use std::f32::consts::{PI, TAU};

/// The way from a place to a point on a light.
pub struct Aim {
    pub d: V3,
    /// Distance; infinite for the sun.
    pub dist: f32,
    pub radiance: V3,
    /// Density of such points over solid angle.
    pub pdf: f32,
}

/// Radiance of a focused light at cosine `c` from its axis, relative to that
/// on the axis.
pub(crate) fn beam(focus: f32, c: f32) -> f32 {
    if focus <= 0.0 {
        1.0
    } else {
        c.max(0.0).powf(narrowness(focus))
    }
}

/// The light from some distance.
pub fn glow(l: &Light) -> Glow {
    let lum = l.emit.luma();
    let flat = |c: V3, r: f32, n: V3, area: f32| Glow {
        c,
        r,
        far: false,
        n,
        both: false,
        focus: l.focus,
        power: lum * area,
        near2: area * 0.1,
        tint: l.emit / lum.max(1e-20),
    };
    match l.shape {
        LightShape::Rect { c, u, v } => flat(c, (u.len2() + v.len2()).sqrt(), u.cross(v).norm(), 4.0 * u.cross(v).len()),
        LightShape::Disc { c, n, r } => flat(c, r, n, PI * r * r),
        LightShape::Sphere { c, r } => Glow { near2: r * r, ..flat(c, r, V3::ZERO, PI * r * r) },
        LightShape::Sun { dir, angle } => Glow { far: true, near2: 1.0, ..flat(dir, angle, V3::ZERO, PI * angle * angle) },
        // Not a light of its own: an `Opening` stands for it.
        LightShape::Portal { c, .. } => flat(c, 0.0, V3::ZERO, 0.0),
    }
}

/// Aim from `p` at the point `(u, v)` of a light, if it shines this way.
#[inline(always)]
pub fn aim(l: &Light, p: V3, (u, v): (f32, f32)) -> Option<Aim> {
    let flat = |q: V3, n: V3, area: f32, shine: f32| {
        let to = q - p;
        let r2 = to.len2().max(1e-8);
        let dist = r2.sqrt();
        let d = to / dist;
        let cos = -d.dot(n);
        (cos > 1e-4).then(|| Aim { d, dist, radiance: l.emit * (shine * beam(l.focus, cos)), pdf: r2 / (area * cos) })
    };
    match l.shape {
        LightShape::Rect { c, u: eu, v: ev } => {
            let n = eu.cross(ev);
            let area = n.len();
            let (x, y) = (2.0 * u - 1.0, 2.0 * v - 1.0);
            flat(c + eu * x + ev * y, n / area, 4.0 * area, l.profile(x, y))
        }
        LightShape::Disc { c, n, r } => {
            let (a, b) = n.basis();
            let (s, t) = (TAU * v).sin_cos();
            let x = u.sqrt();
            flat(c + (a * t + b * s) * (r * x), n, PI * r * r, l.profile(x, 0.0))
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
            Some(Aim { d, dist, radiance: l.emit, pdf: 1.0 / cone_angle(cos_max) })
        }
        LightShape::Sun { dir, angle } => {
            let cos_max = angle.cos();
            Some(Aim { d: cone(dir, cos_max, u, v), dist: f32::INFINITY, radiance: l.emit, pdf: 1.0 / cone_angle(cos_max) })
        }
        LightShape::Portal { .. } => None,
    }
}

/// Radiance, and density of `aim`, where a ray from `p` meets a light after `t`.
#[inline(always)]
pub fn met(l: &Light, p: V3, d: V3, t: f32) -> (V3, f32) {
    let (cos, area, shine) = match l.shape {
        LightShape::Rect { c, u, v } => {
            let (n, w) = (u.cross(v), p + d * t - c);
            (-d.dot(n) / n.len(), 4.0 * n.len(), l.profile(w.dot(u) / u.len2(), w.dot(v) / v.len2()))
        }
        LightShape::Disc { c, n, r } => (-d.dot(n), PI * r * r, l.profile((p + d * t - c).len() / r, 0.0)),
        LightShape::Sphere { c, r } => {
            let cos_max = (1.0 - r * r / (c - p).len2().max(r * r)).max(0.0).sqrt();
            return (l.emit, 1.0 / cone_angle(cos_max));
        }
        LightShape::Sun { dir, angle } => {
            let cos_max = angle.cos();
            return if d.dot(dir) >= cos_max { (l.emit, 1.0 / cone_angle(cos_max)) } else { (V3::ZERO, 0.0) };
        }
        LightShape::Portal { .. } => return (V3::ZERO, 0.0),
    };
    if cos <= 1e-4 {
        return (V3::ZERO, 0.0);
    }
    (l.emit * (shine * beam(l.focus, cos)), t * t / (area * cos))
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
