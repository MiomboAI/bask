//! A narrow beam of light: a ray that knows how its neighbours run.
//!
//! Beside its central ray a beam carries four differentials: how origin and
//! direction change one standard deviation away across the patch of aperture
//! it came through (two) and across the light (two). They follow every
//! refraction exactly to first order (Igehy 1999), so a beam knows the shape
//! of its own footprint: small and bright where light converges, wide and
//! faint where it spreads, softened by the size of the light.

use crate::bodies::Inside;
use em_base::V3;

#[derive(Copy, Clone)]
pub struct Beam {
    pub o: V3,
    pub d: V3,
    pub dp: [V3; 4],
    pub dd: [V3; 4],
    /// Flux carried, lumen.
    pub power: V3,
    /// Shutter time in [0, 1].
    pub s: f32,
    pub inside: Inside,
    /// Names the beam in random decisions.
    pub key: u32,
    /// The tile of the window it came through.
    pub tile: u32,
    /// Reflections and refractions so far.
    pub bends: u32,
    /// Way since the last of them, and by how much that of the neighbours is
    /// longer, who were bent and arrive somewhere else.
    pub leg: f32,
    pub longer: [f32; 4],
}

/// Shading normal at a point and how it changes along two unit tangents.
#[derive(Copy, Clone)]
pub struct Curve {
    pub n: V3,
    pub tangents: [V3; 2],
    pub slopes: [V3; 2],
}

impl Curve {
    fn along(&self, step: V3) -> V3 {
        self.slopes[0] * step.dot(self.tangents[0]) + self.slopes[1] * step.dot(self.tangents[1])
    }
}

impl Beam {
    /// A beam that sets out from `o`.
    pub fn new(o: V3, d: V3, dp: [V3; 4], dd: [V3; 4], power: V3) -> Beam {
        let inside = Inside::AIR;
        Beam { o, d, dp, dd, power, s: 0.0, inside, key: 0, tile: 0, bends: 0, leg: 0.0, longer: [0.0; 4] }
    }

    /// Travel `t` without meeting anything that matters.
    pub fn pass(&mut self, t: f32) {
        self.o += self.d * t;
        self.leg += t;
        for k in 0..4 {
            self.dp[k] += self.dd[k] * t;
        }
    }

    /// Travel to a surface point `p` at distance `t`; origins of neighbouring
    /// rays move along the surface with geometric normal `ng`.
    pub fn arrive(&mut self, t: f32, p: V3, ng: V3) {
        let cos = self.d.dot(ng);
        let cos = cos.abs().max(0.02).copysign(cos);
        for k in 0..4 {
            let q = self.dp[k] + self.dd[k] * t;
            let longer = -q.dot(ng) / cos;
            self.dp[k] = q + self.d * longer;
            self.longer[k] += longer;
        }
        self.leg += t;
        self.o = p;
    }

    /// Go on in direction `d`.
    fn turned(self, d: V3) -> Beam {
        Beam { d, bends: self.bends + 1, leg: 0.0, longer: [0.0; 4], ..self }
    }

    /// Continue in the mirror direction about the normal of `c`.
    pub fn reflect(mut self, c: &Curve) -> Beam {
        let dn = self.d.dot(c.n);
        for k in 0..4 {
            let n = c.along(self.dp[k]);
            let turn = self.dd[k].dot(c.n) + self.d.dot(n);
            self.dd[k] = self.dd[k] - (n * dn + c.n * turn) * 2.0;
        }
        self.turned((self.d - c.n * (2.0 * dn)).norm())
    }

    /// Continue refracted; `eta` is the far index over the near one. `None`
    /// beyond the critical angle.
    pub fn refract(mut self, c: &Curve, eta: f32) -> Option<Beam> {
        let e = 1.0 / eta;
        let dn = self.d.dot(c.n);
        let k2 = 1.0 - e * e * (1.0 - dn * dn);
        if k2 <= 1e-6 {
            return None;
        }
        let out = -k2.sqrt();
        let mu = e * dn - out;
        let gain = e - e * e * dn / out;
        for k in 0..4 {
            let n = c.along(self.dp[k]);
            let turn = self.dd[k].dot(c.n) + self.d.dot(n);
            self.dd[k] = self.dd[k] * e - n * mu - c.n * (gain * turn);
        }
        Some(self.turned((self.d * e - c.n * mu).norm()))
    }

    /// Distance to the neighbouring beams relative to what blurs them anyway:
    /// the size of the light, and `blur`.
    pub fn gap(&self, blur: f32) -> f32 {
        let across = |v: V3| v - self.d * v.dot(self.d);
        let [a, b, s, t] = self.dp.map(across);
        let one = |q: V3| {
            let u = q.norm();
            q.len() / (blur * blur + s.dot(u).powi(2) + t.dot(u).powi(2)).sqrt()
        };
        one(a).max(one(b))
    }

    /// Stand in for `1 / keep` beams like this one.
    pub fn stand_in(&mut self, keep: f32) {
        self.power = self.power / keep;
        for k in 0..2 {
            self.dp[k] = self.dp[k] / keep.sqrt();
            self.dd[k] = self.dd[k] / keep.sqrt();
            self.longer[k] /= keep.sqrt();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    /// Refract into a glass ball, reflect once inside, refract out, and land
    /// on a plane. Returns the landing point.
    fn through_ball(o: V3, d: V3, mut beam: Option<&mut Beam>) -> V3 {
        let r = 2.0;
        let (mut o, mut d) = (o, d);
        for step in 0..3 {
            let b = o.dot(d);
            let q = (b * b - o.len2() + r * r).max(0.0).sqrt();
            let t = if step == 0 { -b - q } else { -b + q };
            let p = o + d * t;
            let out = p / r;
            let n = if step == 0 { out } else { -out };
            let (a, c) = n.basis();
            let sign = if step == 0 { 1.0 } else { -1.0 };
            let curve = Curve { n, tangents: [a, c], slopes: [a * (sign / r), c * (sign / r)] };
            let eta = if step == 0 { 1.5 } else { 1.0 / 1.5 };
            let bend = |b: &Beam| if step == 1 { b.reflect(&curve) } else { b.refract(&curve, eta).unwrap() };
            if let Some(b) = beam.as_deref_mut() {
                b.arrive(t, p, out);
                *b = bend(b);
            }
            let ray = Beam { o: p, d, ..plain() };
            (o, d) = (p, bend(&ray).d);
        }
        let t = (-9.0 - o.y) / d.y;
        if let Some(b) = beam {
            b.arrive(t, o + d * t, V3::Y);
        }
        o + d * t
    }

    fn plain() -> Beam {
        Beam::new(V3::ZERO, V3::Y, [V3::ZERO; 4], [V3::ZERO; 4], V3::ONE)
    }

    #[test]
    fn differentials_match_neighbouring_rays() {
        let (o, d) = (v3(0.7, -8.0, 0.4), v3(0.05, 1.0, -0.08).norm());
        let (a, b) = d.basis();
        let h = 1e-2;
        let mut beam = Beam { o, d, dp: [a, b, V3::ZERO, V3::ZERO], dd: [V3::ZERO, V3::ZERO, a, b], ..plain() };
        through_ball(o, d, Some(&mut beam));
        let both = |f: &dyn Fn(f32) -> V3| (f(h) - f(-h)) / (2.0 * h);
        let want = [
            both(&|h| through_ball(o + a * h, d, None)),
            both(&|h| through_ball(o + b * h, d, None)),
            both(&|h| through_ball(o, (d + a * h).norm(), None)),
            both(&|h| through_ball(o, (d + b * h).norm(), None)),
        ];
        for k in 0..4 {
            let e = (beam.dp[k] - want[k]).len() / want[k].len();
            assert!(e < 0.02, "differential {k}: {:?} instead of {:?}", beam.dp[k], want[k]);
        }
    }
}
