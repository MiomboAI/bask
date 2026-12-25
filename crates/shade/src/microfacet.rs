//! The GGX distribution of microscopic mirror facets, in a frame whose z axis
//! is the surface normal. `ax` and `ay` are the widths along x and y.

use em_base::{Fx8, V3x8};
use std::f32::consts::{PI, TAU};

#[inline(always)]
fn lambda(w: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    let t = ((w.x * ax).sq() + (w.y * ay).sq()) / w.z.sq().max(Fx8::splat(1e-12));
    ((t + 1.0).sqrt() - 1.0) * 0.5
}

/// Fraction of facets visible from `w`.
#[inline(always)]
pub fn g1(w: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    (lambda(w, ax, ay) + 1.0).recip()
}

/// Fraction visible from both sides, height-correlated.
#[inline(always)]
pub fn g2(o: V3x8, i: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    (lambda(o, ax, ay) + lambda(i, ax, ay) + 1.0).recip()
}

/// Density of facets with normal `h`.
#[inline(always)]
pub fn density(h: V3x8, ax: Fx8, ay: Fx8) -> Fx8 {
    let e = (h.x / ax).sq() + (h.y / ay).sq() + h.z.sq();
    (ax * ay * e.sq() * PI).max(Fx8::splat(1e-20)).recip()
}

/// Sample a facet visible from `wo` (Dupuy and Benyoub 2023).
#[inline(always)]
pub fn sample(wo: V3x8, ax: Fx8, ay: Fx8, u: Fx8, v: Fx8) -> V3x8 {
    let s = V3x8::new(wo.x * ax, wo.y * ay, wo.z).norm();
    let z = v.inv().mul_add(s.z + 1.0, -s.z);
    let r = (Fx8::one() - z * z).saturate().sqrt();
    let (sp, cp) = (u * TAU).sin_cos();
    let h = V3x8::new(r * cp, r * sp, z) + s;
    V3x8::new(h.x * ax, h.y * ay, h.z.max(Fx8::splat(1e-6))).norm()
}

/// Direction of light refracted at a facet `h` met at cosine `c`; `eta` is the
/// far index over the near one.
#[inline(always)]
pub fn refract(wo: V3x8, h: V3x8, c: Fx8, eta: Fx8) -> V3x8 {
    let ie = eta.recip();
    let k = (Fx8::one() - ie.sq() * (Fx8::one() - c * c)).max(Fx8::zero()).sqrt();
    h * (ie * c - k) - wo * ie
}
