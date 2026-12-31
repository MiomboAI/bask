//! Where beams start: a window in front of a clear body, as seen from a
//! light, divided into cells.

use super::beam::Beam;
use crate::lights::beam as beam_gain;
use crate::matter::{Goal, Sight};
use crate::path::ALWAYS;
use em_base::V3;
use em_scene::{Light, LightShape};
use std::f32::consts::PI;

/// A light, or a patch of one, small enough to act as a point plus a blur.
#[derive(Copy, Clone, Debug)]
pub enum Lamp {
    /// Parallel light travelling along `d` that brings `flux` to every unit
    /// of area square to it; `sigma` are the deviations of its direction.
    Far { d: V3, sigma: [V3; 2], flux: V3 },
    /// Light from around `at`, of intensity `power` in every direction or, if
    /// `face` is set, as a panel facing that way sends it. If it is part of a
    /// `ball`, its middle and radius.
    Near { at: V3, sigma: [V3; 2], power: V3, face: Option<V3>, focus: f32, skin: f32, ball: Option<(V3, f32)> },
}

/// Cut `l` into patches that appear no wider than `widest` radians from the
/// middle, seen from `to`.
pub fn patches(l: &Light, to: V3, widest: f32) -> Vec<Lamp> {
    let count = |half: V3, c: V3| ((half.len() / ((to - c).len() * widest)).ceil() as usize).clamp(1, 5);
    match l.shape {
        LightShape::Sun { dir, angle } => {
            let (a, b) = dir.basis();
            let s = angle * 0.5;
            vec![Lamp::Far { d: -dir, sigma: [a * s, b * s], flux: l.emit * (PI * angle.sin().powi(2)) }]
        }
        LightShape::Rect { c, u, v } => {
            let (nu, nv) = (count(u, c), count(v, c));
            let n = u.cross(v);
            let power = l.emit * (4.0 * n.len() / (nu * nv) as f32);
            let cell = |i: usize, n: usize| (2.0 * i as f32 + 1.0) / n as f32 - 1.0;
            (0..nu * nv)
                .map(|k| Lamp::Near {
                    at: c + u * cell(k % nu, nu) + v * cell(k / nu, nv),
                    sigma: [u * (0.577 / nu as f32), v * (0.577 / nv as f32)],
                    power,
                    face: Some(n.norm()),
                    focus: l.focus,
                    skin: 0.0,
                    ball: None,
                })
                .collect()
        }
        LightShape::Disc { c, n, r } => round(l, to, c, n, r, count(n * r, c), Err(n)),
        LightShape::Sphere { c, r } => {
            // The disc that looks the same from `to`.
            let (n, d) = ((to - c).norm(), (to - c).len());
            let k = (1.0 - (r / d).powi(2)).max(0.01);
            let ball = (c, r);
            let (c, r) = (c + n * (r * r / d), r * k.sqrt());
            round(l, to, c, n, r, count(V3::X * r, c), Ok(ball))
        }
    }
}

/// A ball seen as a disc, or a disc-shaped light with its face.
fn round(l: &Light, to: V3, c: V3, n: V3, r: f32, count: usize, of: Result<(V3, f32), V3>) -> Vec<Lamp> {
    let (ball, face) = (of.ok(), of.err());
    let (a, b) = n.basis();
    let area = PI * r * r;
    let skin = if face.is_none() { r * 1.001 } else { 0.0 };
    let lamp = |at: V3, s: f32, share: f32| Lamp::Near {
        at,
        sigma: [a * s, b * s],
        power: l.emit * (area * share),
        face,
        focus: l.focus,
        skin,
        ball,
    };
    if count == 1 || (to - c).len() < r * 1.5 {
        return vec![lamp(c, r * 0.5, 1.0)];
    }
    // Square patches of the bounding square, weighted by how much of the disc
    // each holds and centred on that part.
    const FINE: usize = 8;
    let side = (count * FINE) as f32;
    let at = |i: usize| (2.0 * i as f32 + 1.0) / side - 1.0;
    let mut parts = vec![(0.0, 0.0, 0.0); count * count];
    for (i, j) in (0..count * FINE).flat_map(|j| (0..count * FINE).map(move |i| (i, j))) {
        let (x, y) = (at(i), at(j));
        if x * x + y * y < 1.0 {
            let (sx, sy, n) = &mut parts[j / FINE * count + i / FINE];
            (*sx, *sy, *n) = (*sx + x, *sy + y, *n + 1.0);
        }
    }
    let all: f32 = parts.iter().map(|p| p.2).sum();
    let held = parts.into_iter().filter(|p| p.2 > 0.0);
    held.map(|(x, y, n)| lamp(c + (a * (x / n) + b * (y / n)) * r, r * 0.577 / count as f32, n / all)).collect()
}

/// The part of a plane square to the light's direction through which a lamp
/// shines on a body.
#[derive(Clone, Debug)]
pub struct Window {
    lamp: Lamp,
    mid: V3,
    axis: V3,
    u: V3,
    v: V3,
    lo: [f32; 2],
    pub size: [f32; 2],
    /// How far back parallel light has to start to be outside the body.
    back: f32,
}

impl Window {
    /// A window just large enough for a body with the given corner points.
    /// `None` when the lamp is inside or touches the body's bounds.
    pub fn new(lamp: Lamp, corners: &[V3]) -> Option<Window> {
        let mid = corners.iter().fold(V3::ZERO, |a, &c| a + c) / corners.len() as f32;
        let axis = match lamp {
            Lamp::Far { d, .. } => d,
            Lamp::Near { at, .. } => (mid - at).norm(),
        };
        let (u, v) = axis.basis();
        let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for &c in corners {
            let q = match lamp {
                Lamp::Far { .. } => c - mid,
                Lamp::Near { at, .. } => {
                    let (full, part) = ((mid - at).len(), (c - at).dot(axis));
                    if part < full * 0.2 {
                        return None;
                    }
                    at + (c - at) * (full / part) - mid
                }
            };
            for (k, x) in [q.dot(u), q.dot(v)].into_iter().enumerate() {
                (lo[k], hi[k]) = (lo[k].min(x), hi[k].max(x));
            }
        }
        let back = corners.iter().map(|&c| (mid - c).dot(axis)).fold(0.0, f32::max) * 1.01 + 1e-3;
        Some(Window { lamp, mid, axis, u, v, lo, size: [hi[0] - lo[0], hi[1] - lo[1]], back })
    }

    /// The way to the sun, if that is where `b`, just started, comes from.
    pub fn to_sun(&self, b: &Beam) -> Option<Sight> {
        matches!(self.lamp, Lamp::Far { .. }).then(|| Sight::to_light(b.o, -b.d, f32::INFINITY, Goal::Sun, b.s, b.key))
    }

    /// How far a beam that has just started is from the skin of its lamp, where that
    /// has one: the disc that stands for a ball lies inside of it.
    fn gone(&self, b: &Beam) -> f32 {
        match self.lamp {
            Lamp::Near { ball: Some((c, r)), .. } => {
                let (away, along) = (b.o - c, (b.o - c).dot(b.d));
                along - (along * along - away.len2() + r * r).max(0.0).sqrt()
            }
            _ => 0.0,
        }
    }

    /// The beam through a cell of the window: centre `(x, y)` and size as
    /// fractions of the window. Its neighbours are half a cell away.
    pub fn beam(&self, x: f32, y: f32, w: f32, h: f32) -> Option<Beam> {
        let (w, h) = (w * self.size[0], h * self.size[1]);
        let at = self.mid + self.u * (self.lo[0] + x * self.size[0]) + self.v * (self.lo[1] + y * self.size[1]);
        let step = [self.u * (w * SPREAD), self.v * (h * SPREAD)];
        match self.lamp {
            Lamp::Far { d, sigma, flux } => {
                let far = |s: V3| s * -self.back;
                let dp = [step[0], step[1], far(sigma[0]), far(sigma[1])];
                let b = Beam::new(at - d * self.back, d, dp, [V3::ZERO, V3::ZERO, sigma[0], sigma[1]], flux * (w * h));
                // However far it goes, it is as old as ever.
                Some(Beam { way: ALWAYS, ..b })
            }
            Lamp::Near { at: from, sigma, power, face, focus, skin, .. } => {
                let way = at - from;
                let dist = way.len();
                let d = way / dist;
                let flat = |v: V3| (v - d * d.dot(v)) / dist;
                let gain = face.map_or(1.0, |n| {
                    let c = n.dot(d).max(0.0);
                    c * beam_gain(focus, c)
                });
                if gain <= 0.0 {
                    return None;
                }
                let solid = w * h * d.dot(self.axis) / (dist * dist);
                let dp = [V3::ZERO, V3::ZERO, sigma[0], sigma[1]];
                let dd = [flat(step[0]), flat(step[1]), -flat(sigma[0]), -flat(sigma[1])];
                let mut b = Beam::new(from, d, dp, dd, power * (gain * solid));
                b.pass(skin + 1e-3);
                b.way = self.gone(&b);
                Some(b)
            }
        }
    }
}

/// Deviation of a beam's footprint in cells. Smaller shows the lattice,
/// larger blurs.
const SPREAD: f32 = 0.55;

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Aabb};

    /// Beams through all cells carry the light that falls on the window.
    #[test]
    fn windows_pass_the_right_amount_of_light() {
        let body = Aabb::new(V3::splat(-1.0), V3::splat(1.0)).corners();
        let emit = V3::splat(100.0);
        let shapes = [
            (LightShape::Sun { dir: v3(0.3, 0.8, 0.2).norm(), angle: 0.005 }, PI * 0.005f32.powi(2)),
            (LightShape::Sphere { c: v3(0.0, 40.0, 0.0), r: 2.0 }, PI * 4.0 / 1600.0),
            (LightShape::Sphere { c: v3(0.0, 40.0, 0.0), r: 9.0 }, PI * 81.0 / 1600.0),
            (LightShape::Disc { c: v3(0.0, 40.0, 0.0), n: -V3::Y, r: 2.0 }, PI * 4.0 / 1600.0),
            (LightShape::Rect { c: v3(0.0, 40.0, 0.0), u: v3(6.0, 0.0, 0.0), v: v3(0.0, 0.0, 6.0) }, 144.0 / 1600.0),
        ];
        for (shape, solid) in shapes {
            let l = Light::new(shape, emit);
            let (mut sum, mut area) = (0.0, 0.0);
            let lamps = patches(&l, V3::ZERO, 0.1);
            for lamp in &lamps {
                let w = Window::new(*lamp, &body).unwrap();
                area += w.size[0] * w.size[1] / lamps.len() as f32;
                for k in 0..64 {
                    let b = w.beam((k % 8) as f32 / 8.0 + 0.0625, (k / 8) as f32 / 8.0 + 0.0625, 0.125, 0.125).unwrap();
                    sum += b.power.x;
                }
            }
            let got = sum / area;
            assert!((got / (100.0 * solid) - 1.0).abs() < 0.04, "{:?}: {got} instead of {}", l.shape, 100.0 * solid);
        }
    }
}
