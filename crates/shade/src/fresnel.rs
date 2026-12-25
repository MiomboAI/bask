//! How much light an interface reflects, by angle and colour.

use em_base::{Fx8, V3x8};
use std::f32::consts::PI;

/// Unpolarised dielectric reflectance; `eta` = far index over near index.
#[inline(always)]
pub fn dielectric(cos: Fx8, eta: Fx8) -> Fx8 {
    let c = cos.abs();
    let g2 = eta * eta - 1.0 + c * c;
    let g = g2.max(Fx8::zero()).sqrt();
    let a = ((g - c) / (g + c)).sq();
    let b = ((c * (g + c) - 1.0) / (c * (g - c) + 1.0)).sq();
    let f = a * (b + 1.0) * 0.5;
    g2.le(Fx8::zero()).select(Fx8::one(), f)
}

/// Schlick's curve for a normal reflectance `f0`.
#[inline(always)]
pub fn schlick(f0: Fx8, cos: Fx8) -> Fx8 {
    let m = cos.inv().saturate();
    f0 + f0.inv() * (m.sq().sq() * m)
}

/// Reflectance of a metal: Schlick's curve pulled down near the rim, where
/// real metals dip before they turn white (the "F82 tint" of Kutz et al. 2021).
#[derive(Copy, Clone)]
pub struct Metal {
    pub f0: V3x8,
    dip: V3x8,
}

impl Metal {
    /// `rim` is the reflectance at 82 degrees relative to Schlick's curve.
    #[inline(always)]
    pub fn new(f0: V3x8, rim: V3x8) -> Metal {
        // cos 82 = 1/7: (6/7)^5 and 1 / (1/7 (6/7)^6).
        let there = f0 + (V3x8::one() - f0) * 0.462_66;
        Metal { f0, dip: there * (V3x8::one() - rim) * 17.651 }
    }

    #[inline(always)]
    pub fn at(&self, cos: Fx8) -> V3x8 {
        let m = cos.inv().saturate();
        let m5 = m.sq().sq() * m;
        (self.f0 + (V3x8::one() - self.f0) * m5 - self.dip * (cos * m5 * m)).max(V3x8::zero())
    }

    #[inline(always)]
    pub fn select(m: em_base::Mx8, a: &Metal, b: &Metal) -> Metal {
        Metal { f0: V3x8::select(m, a.f0, b.f0), dip: V3x8::select(m, a.dip, b.dip) }
    }
}

/// Reflection amplitudes for light polarised across (s) and in (p) the plane
/// of incidence, going from index `n1` at cosine `c1` to `n2` at `c2`.
#[inline(always)]
fn amplitudes(n1: Fx8, c1: Fx8, n2: Fx8, c2: Fx8) -> (Fx8, Fx8) {
    let (a, b) = (n1 * c1, n2 * c2);
    let (c, d) = (n2 * c1, n1 * c2);
    ((a - b) / (a + b), (c - d) / (c + d))
}

/// What lies under an interference film.
pub enum Ground {
    /// A dielectric, by its index relative to the outside.
    Clear(Fx8),
    /// A metal, by its reflectance at this angle.
    Metal(V3x8),
}

/// Reflectance of a surface under a film `nm` nanometres thick with index
/// `n`: light returned by its two faces interferes, wavelength by wavelength.
///
/// Each colour channel is a band, not a line. The wider the path difference,
/// the more fringes fit into the band, so they wash out and thick films
/// return to grey instead of cycling through rainbow colours for ever.
#[inline(always)]
pub fn film(cos: Fx8, nm: Fx8, n: f32, ground: Ground) -> V3x8 {
    /// Centre and spread (standard deviation) of the bands, nm.
    const BANDS: [(f32, f32); 3] = [(602.0, 34.0), (545.0, 34.0), (455.0, 24.0)];
    let one = Fx8::one();
    let c1 = cos.abs().max(Fx8::splat(1e-3));
    let sin2 = one - c1 * c1;
    let index = Fx8::splat(n);
    let c2 = (one - sin2 / (n * n)).max(Fx8::splat(1e-6)).sqrt();
    let (s1, p1) = amplitudes(one, c1, index, c2);
    let path = nm * c2 * (2.0 * n);
    let fringe = |k: usize| {
        let (l, w) = BANDS[k];
        let wash = path * (PI * w / (l * l));
        (path * (2.0 * PI / l)).cos() * (wash.sq() * -2.0).exp()
    };
    // Airy's sum over all reflections inside the film.
    let airy = |a: Fx8, b: Fx8, f: Fx8| {
        let (ab, sq) = (a * b, a.sq() + b.sq());
        (sq + ab * f * 2.0) / (ab.sq() + ab * f * 2.0 + 1.0)
    };
    let both = |k: usize, s2: Fx8, p2: Fx8| {
        let f = fringe(k);
        ((airy(s1, s2, f) + airy(p1, p2, f)) * 0.5).saturate()
    };
    match ground {
        Ground::Clear(eta) => {
            let k2 = one - sin2 / eta.sq();
            let (s2, p2) = amplitudes(index, c2, eta, k2.max(Fx8::zero()).sqrt());
            // Beyond the critical angle everything comes back anyway.
            let all = k2.le(Fx8::zero());
            let at = |k| all.select(one, both(k, s2, p2));
            V3x8::new(at(0), at(1), at(2))
        }
        Ground::Metal(r) => {
            let at = |k, r: Fx8| both(k, -r.max(Fx8::zero()).sqrt(), r.max(Fx8::zero()).sqrt());
            V3x8::new(at(0, r.x), at(1, r.y), at(2, r.z))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, V3};

    #[test]
    fn metals_pass_through_their_measured_values() {
        // Iron, from Johnson and Christy's n and k.
        let (f0, rim) = (v3(0.530, 0.513, 0.494), v3(0.765, 0.767, 0.802));
        let m = Metal::new(V3x8::splat(f0), V3x8::splat(rim));
        let at = |c: f32| m.at(Fx8::splat(c)).lane(0);
        assert!((at(1.0) - f0).len() < 1e-5);
        // From the tabulated n and k at 82 degrees.
        assert!((at(1.0 / 7.0) - v3(0.572, 0.567, 0.584)).len() < 0.03, "{:?}", at(1.0 / 7.0));
        assert!((at(0.0) - V3::ONE).len() < 1e-5);
    }

    #[test]
    fn films_fade_to_the_bare_surface() {
        let f = |nm: f32, eta: f32| film(Fx8::splat(0.9), Fx8::splat(nm), 1.4, Ground::Clear(Fx8::splat(eta))).lane(0);
        // A vanishing soap film reflects nothing: its two faces cancel.
        assert!(f(1.0, 1.0).max_comp() < 1e-3);
        // A vanishing film on glass leaves the glass.
        let glass = dielectric(Fx8::splat(0.9), Fx8::splat(1.5)).lane(0);
        assert!((f(1.0, 1.5).x - glass).abs() < 2e-3);
        // A visible film is coloured, a thick one is grey.
        let spread = |v: V3| (v.max_comp() - v.x.min(v.y).min(v.z)) / v.max_comp();
        assert!(spread(f(330.0, 1.0)) > 0.4, "{:?}", f(330.0, 1.0));
        assert!(spread(f(9000.0, 1.0)) < 0.05, "{:?}", f(9000.0, 1.0));
    }
}
