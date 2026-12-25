//! The light of a lamp as rays: where they leave it, and how densely they lie.
//!
//! Densities are per area across the ray and per solid angle. That measure
//! does not change along a ray, so the light a ray stands for is radiance over
//! density, wherever it lands.

use crate::lights::narrowness;
use crate::openings::Opening;
use em_base::V3;
use em_scene::{Light, LightShape};
use std::f32::consts::{PI, TAU};

/// The sun that shines in at a window also falls on its frame and into the
/// depth of the wall: narrow strips, bright enough to light a room. So its
/// rays are aimed at this much more than an opening on every side, cm, and set
/// out this far from it.
const FRAME: f32 = 15.0;
const OUTSIDE: f32 = 30.0;

/// What sends out rays: a lamp, or the sun through openings, the only rays of
/// the sun that can be aimed.
pub struct Emission {
    shape: LightShape,
    /// Exponent of the cosine that a focused lamp shines with.
    focus: f32,
    /// Openings with their frames, after the area each shows to the sun.
    openings: Vec<(f32, Opening)>,
    /// Phase space filled with rays, cm^2 sr.
    extent: f32,
    /// Luminous power that rays carry.
    pub power: f32,
}

impl Emission {
    /// `None` for lights whose rays cannot be aimed.
    pub fn new(l: &Light, openings: &[Opening]) -> Option<Emission> {
        let round = matches!(l.shape, LightShape::Sphere { .. });
        let focus = if round { 0.0 } else { narrowness(l.focus) };
        let lobe = TAU / (focus + 2.0);
        let mut seen = vec![];
        let extent = match l.shape {
            LightShape::Rect { u, v, .. } => 4.0 * u.cross(v).len() * lobe,
            LightShape::Disc { r, .. } => PI * r * r * lobe,
            LightShape::Sphere { r, .. } => 4.0 * PI * r * r * lobe,
            LightShape::Sun { dir, angle } => {
                let framed = |o: &Opening| {
                    let o = o.wider(FRAME);
                    (o.area_from(dir), o)
                };
                seen = openings.iter().map(framed).collect();
                seen.iter().map(|o| o.0).sum::<f32>() * TAU * cone_gap(angle)
            }
            LightShape::Portal { .. } => 0.0,
        };
        let power = l.emit.luma() * extent;
        (power > 0.0).then_some(Emission { shape: l.shape.clone(), focus, openings: seen, extent, power })
    }

    /// A ray by four random numbers: where it starts and its direction.
    pub fn ray(&self, [a, b, u, v]: [f32; 4]) -> (V3, V3) {
        let lobe = |n: V3| around(n, 1.0 - u.powf(1.0 / (self.focus + 2.0)), v);
        match self.shape {
            LightShape::Rect { c, u: eu, v: ev } => (c + eu * (2.0 * a - 1.0) + ev * (2.0 * b - 1.0), lobe(eu.cross(ev).norm())),
            LightShape::Disc { c, n, r } => {
                let (x, y) = n.basis();
                let (s, t) = (TAU * b).sin_cos();
                (c + (x * t + y * s) * (r * a.sqrt()), lobe(n))
            }
            LightShape::Sphere { c, r } => {
                let n = around(V3::Y, 2.0 * a, b);
                (c + n * r, lobe(n))
            }
            LightShape::Sun { dir, angle } => {
                let mut a = a * self.openings.iter().map(|o| o.0).sum::<f32>();
                let last = self.openings.len() - 1;
                let k = self.openings.iter().take(last).take_while(|o| a >= o.0 && { a -= o.0; true }).count();
                let (area, o) = &self.openings[k];
                let to = around(dir, u * cone_gap(angle), v);
                (o.point((a / area).min(1.0), b) + to * OUTSIDE, -to)
            }
            LightShape::Portal { .. } => (V3::ZERO, V3::Y),
        }
    }

    /// Density of rays on the line that meets the light when followed from
    /// `p` along `d`.
    pub fn density(&self, p: V3, d: V3) -> f32 {
        let lobe = |n: V3| (-d.dot(n)).max(0.0).powf(self.focus) / self.extent;
        match self.shape {
            LightShape::Rect { u, v, .. } => lobe(u.cross(v).norm()),
            LightShape::Disc { n, .. } => lobe(n),
            LightShape::Sphere { .. } => 1.0 / self.extent,
            LightShape::Sun { .. } => {
                let crossed = |o: &Opening| o.cross(p - d * OUTSIDE, d).is_some();
                self.openings.iter().filter(|o| crossed(&o.1)).count() as f32 / self.extent
            }
            LightShape::Portal { .. } => 0.0,
        }
    }
}

/// Unit vector whose cosine to `axis` is `short` of one, turned about it by
/// `v` of a circle.
fn around(axis: V3, short: f32, v: f32) -> V3 {
    let r = (short * (2.0 - short)).max(0.0).sqrt();
    let (s, c) = (TAU * v).sin_cos();
    let (a, b) = axis.basis();
    (a * (r * c) + b * (r * s) + axis * (1.0 - short)).norm()
}

/// One minus the cosine of an angle, also of one as small as the sun's.
fn cone_gap(angle: f32) -> f32 {
    2.0 * (0.5 * angle).sin().powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::Lights;
    use crate::prepare::Outside;
    use em_base::{hash::Rng, v3, Fx8, V3x8};

    /// Rays bring as much light to a square on the ground as the ground finds
    /// when it asks the lamp.
    #[test]
    fn rays_carry_the_light_of_their_lamp() {
        let lamps = [
            (LightShape::Rect { c: v3(10.0, 90.0, 0.0), u: v3(30.0, 5.0, 0.0), v: v3(0.0, 0.0, 20.0) }, 0.0),
            (LightShape::Rect { c: v3(10.0, 90.0, 0.0), u: v3(30.0, 5.0, 0.0), v: v3(0.0, 0.0, 20.0) }, 0.2),
            (LightShape::Disc { c: v3(20.0, 80.0, 0.0), n: v3(0.0, -0.8, 0.6), r: 25.0 }, 0.1),
            (LightShape::Sphere { c: v3(-40.0, 60.0, 10.0), r: 9.0 }, 0.3),
            (LightShape::Portal { c: v3(0.0, 70.0, 0.0), u: v3(25.0, 0.0, 0.0), v: v3(0.0, 0.0, 15.0) }, 0.0),
        ];
        let mut r = Rng::new(3);
        for (shape, focus) in lamps {
            let light = Light { focus, fade: 0.4, ..Light::new(shape, V3::splat(1000.0)) };
            // The sun shines through the opening.
            let sun = matches!(light.shape, LightShape::Portal { .. }).then_some((v3(0.2, 0.9, 0.1).norm(), V3::splat(5e4)));
            let l = Lights::new(&[light], &Outside { sun, ..Outside::default() }, None, |_, _| 1.0);
            let i = l.list().len() - 1;
            let rays = Emission::new(&l.list()[i], l.openings()).unwrap();
            let inside = |p: V3| p.x.abs() < 50.0 && p.z.abs() < 50.0;
            const N: usize = 60_000;
            let (mut sent, mut asked) = (0.0, 0.0);
            for _ in 0..N {
                let (o, d) = rays.ray([0; 4].map(|_| r.f()));
                let p = o - d * (o.y / d.y);
                if d.y < 0.0 && inside(p) {
                    let light = l.at(V3x8::splat(p), V3x8::splat(V3::Y)).hit(0, i as u32, -d, (o - p).len()).0;
                    sent += light.x / rays.density(p, -d) / N as f32;
                }
                let q = v3(r.range(-50.0, 50.0), 0.0, r.range(-50.0, 50.0));
                let u = [0; 3].map(|_| Fx8::splat(r.f()));
                let s = l.at(V3x8::splat(q), V3x8::splat(V3::Y)).sample(u[0], (u[1], u[2]));
                let (d, pdf) = (s.d.lane(0), s.pdf.lane(0));
                if pdf > 0.0 && rays.density(q, d) > 0.0 {
                    asked += s.radiance.x.lane(0) * d.y.max(0.0) / pdf * 1e4 / N as f32;
                }
            }
            assert!((sent / asked - 1.0).abs() < 0.03, "{:?}: {sent} sent, {asked} asked for", l.list()[i].shape);
        }
    }
}
