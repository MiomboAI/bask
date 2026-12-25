//! Light that enters a rough matte body and leaves it nearby.

use em_base::{Fx8, Mx8, V3x8};
use std::f32::consts::{FRAC_1_PI, PI};

const C1: f32 = 0.5 - 2.0 / (3.0 * PI);
const C2: f32 = 2.0 / 3.0 - 28.0 / (15.0 * PI);

/// The EON model (Portsmouth, Kutz and Hill 2025): Oren and Nayar's rough
/// surface made energy preserving. Rough bodies stay bright towards their rim
/// and return light to where it came from, which is what tells plaster, clay
/// or the moon from a smooth plastic ball. Roughness 0 is Lambert's law.
#[derive(Copy, Clone)]
pub struct Matte {
    /// Single scattering.
    once: V3x8,
    rough: Fx8,
    /// Light scattered more than once, less the factor for the way in.
    many: V3x8,
    pub albedo: V3x8,
}

/// Directional albedo of the single-scattering part of a white body.
#[inline(always)]
fn reach(mu: Fx8, rough: Fx8) -> Fx8 {
    let m = mu.inv();
    let g = m.mul_add(Fx8::splat(0.071_442_995), Fx8::splat(-0.332_181_44));
    let g = g.mul_add(m, Fx8::splat(0.491_881_87));
    let g = g.mul_add(m, Fx8::splat(0.057_108_53)) * m;
    (rough * g + 1.0) / (rough * C1 + 1.0)
}

impl Matte {
    /// `mu`: cosine towards the viewer.
    #[inline(always)]
    pub fn new(color: V3x8, rough: Fx8, mu: Fx8) -> Matte {
        let a = (rough * C1 + 1.0).recip();
        let seen = reach(mu, rough);
        let mean = a * (rough * C2 + 1.0);
        let lost = seen.inv();
        let many = color * color * mean / (V3x8::one() - color * mean.inv());
        Matte {
            once: color * a,
            rough,
            many: many * (lost / mean.inv().max(Fx8::splat(1e-6))),
            albedo: color * seen + many * lost,
        }
    }

    /// Perfectly white and smooth.
    pub fn white() -> Matte {
        Matte { once: V3x8::one(), rough: Fx8::zero(), many: V3x8::zero(), albedo: V3x8::one() }
    }

    /// Value for reflection from `wi` to `wo`, both above the surface.
    #[inline(always)]
    pub fn reflect(&self, wo: V3x8, wi: V3x8) -> V3x8 {
        let s = wo.dot(wi) - wo.z * wi.z;
        let s = s.gt(Fx8::zero()).select(s / wo.z.max(wi.z).max(Fx8::splat(1e-4)), s);
        let f = self.once * (self.rough * s + 1.0) + self.many * reach(wi.z.saturate(), self.rough).inv();
        f * FRAC_1_PI
    }

    /// Value for light leaving on the far side, which has forgotten its direction.
    #[inline(always)]
    pub fn transmit(&self) -> V3x8 {
        self.albedo * FRAC_1_PI
    }

    #[inline(always)]
    pub fn select(m: Mx8, a: &Matte, b: &Matte) -> Matte {
        let v = |x: V3x8, y: V3x8| V3x8::select(m, x, y);
        Matte { once: v(a.once, b.once), rough: m.select(a.rough, b.rough), many: v(a.many, b.many), albedo: v(a.albedo, b.albedo) }
    }
}
