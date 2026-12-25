//! A thin layer of upright fibres or dust: velvet, felt, peach skin.

use em_base::{Fx8, V3x8};
use std::f32::consts::FRAC_1_PI;

/// Charlie distribution (Estevez and Kulla 2017) for fibres that lean by
/// about a third, with a visibility term that keeps the rim soft. Returns
/// value times cosine for a white layer; peaks where the surface is seen or
/// lit at a grazing angle.
#[inline(always)]
pub fn eval(wo: V3x8, wi: V3x8) -> Fx8 {
    let (co, ci) = (wo.z, wi.z.max(Fx8::zero()));
    let h = (wo + wi).norm();
    let s = (Fx8::one() - h.z * h.z).max(Fx8::zero()).sqrt();
    let d = s * s * s * (5.0 * 0.5 * FRAC_1_PI);
    d * ci / ((co + ci - co * ci) * 4.0).max(Fx8::splat(1e-4))
}
