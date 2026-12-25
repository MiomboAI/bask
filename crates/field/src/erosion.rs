//! Mountains worn by water.
//!
//! Masses and main ridges come from two layers of noise. Every finer layer
//! adds rows of gullies that run down the slope found so far; as they change
//! that slope, the gullies of the next layer branch into them like brooks
//! into a stream. Works on x and z; y picks another range of mountains.

use crate::noise::{gradient, keep, lattice_hash, signed3, Noise};
use em_base::{Fx8, Ix8, V3x8};
use std::f32::consts::TAU;

/// Rows of gullies within one cell of the main ridges.
const GULLIES: f32 = 5.0;
/// Depth of the first gullies relative to the height of the mountains.
const DEPTH: f32 = 0.075;
/// Slope at which gullies have reached half their depth.
const STEEP: f32 = 0.5;

/// Ridges and gullies in rows about one unit apart, sharp above and round
/// below: height in [-1, 1], and its slope in direction `across` in which
/// they follow one another. The slope is that of rounded ridges: it steers
/// what comes next, which must not jump from one side to the other.
#[inline(always)]
fn furrows(p: V3x8, across: (Fx8, Fx8)) -> (Fx8, Fx8) {
    let (fx, fy, fz) = (p.x.floor(), p.y.floor(), p.z.floor());
    let (ix, iy, iz) = (fx.to_int(), fy.to_int(), fz.to_int());
    let (x, z) = (p.x - fx - 0.5, p.z - fz - 0.5);
    let (mut c, mut s, mut all) = (Fx8::splat(1e-6), Fx8::zero(), Fx8::splat(1e-6));
    for k in 0..9 {
        let (cx, cz) = (k % 3 - 1, k / 3 - 1);
        let j = signed3(lattice_hash(ix + Ix8::splat(cx), iy, iz + Ix8::splat(cz)));
        let (dx, dz) = (x - cx as f32 - j.x * 0.35, z - cz as f32 - j.z * 0.35);
        // Gone where the point leaves the nine cells looked at.
        let near = (Fx8::one() - (dx * dx + dz * dz) * (1.0 / 1.32)).max(Fx8::zero());
        let (sn, cs) = ((dx * across.0 + dz * across.1) * TAU).sin_cos();
        let near = near * near;
        c += near * cs;
        s += near * sn;
        all += near;
    }
    // Only the mean phase of neighbouring rows counts, and it counts less
    // where they disagree.
    let m = (c * c + s * s).sqrt();
    let agree = (m / all * 2.0).min(Fx8::one());
    let c = (c / m).clamp(-1.0, 1.0);
    let half = |v: Fx8| (v * 0.5 + 0.5).max(Fx8::zero()).sqrt();
    ((Fx8::one() - half(-c) * 2.0) * agree, s / m * agree * (-0.7 * TAU))
}

/// Height in about [0, 1], gullies `octaves` layers deep, each `gain` as deep
/// as the last. The variance reported is a rough bound.
pub fn eroded<const G: bool>(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> Noise {
    let mut n = Noise::zero();
    (n.v, n.lost, n.lost_slope) = height(p, width, octaves, gain);
    if G {
        let e = width.max(Fx8::splat(0.02 / (GULLIES * 2f32.powi(octaves as i32))));
        let at = |d: V3x8| height(p + d * e, width, octaves, gain).0;
        let (x, z) = (V3x8::new(Fx8::one(), Fx8::zero(), Fx8::zero()), V3x8::new(Fx8::zero(), Fx8::zero(), Fx8::one()));
        let half = (e * 2.0).recip();
        n.g = V3x8::new((at(x) - at(-x)) * half, Fx8::zero(), (at(z) - at(-z)) * half);
    }
    n
}

fn height(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> (Fx8, Fx8, Fx8) {
    let shift = |f: f32, o: f32| V3x8::new(p.x * f + o, p.y + o, p.z * f - o);
    // Masses, and ridges that reach as high as the mass they stand on.
    let (a, ga) = gradient::<true>(shift(0.8, 3.7));
    let (b, gb) = gradient::<true>(shift(1.7, -11.3));
    let fold = (b * b + 0.006).sqrt();
    let ridge = Fx8::one() - fold * 1.8;
    let mass = a * 0.55 + 0.45;
    let mut h = mass * (ridge * 0.55 + 0.45);
    let slope = |ga: Fx8, gb: Fx8| ga * (0.8 * 0.55) * (ridge * 0.55 + 0.45) - mass * (b / fold) * gb * (1.8 * 1.7 * 0.55);
    let (mut sx, mut sz) = (slope(ga.x, gb.x), slope(ga.z, gb.z));
    let (mut lost, mut lost_slope) = (Fx8::zero(), Fx8::zero());
    let (mut f, mut deep) = (GULLIES, DEPTH);
    for _ in 0..octaves {
        let k = keep(width, f);
        let gone = (k * k).inv();
        lost += gone * (0.3 * deep * deep);
        lost_slope += gone * (0.5 * (deep * f * TAU * 0.5).powi(2));
        if k.gt(Fx8::zero()).any() {
            let s2 = sx * sx + sz * sz;
            let r = (s2 + 1e-9).sqrt().recip();
            let across = (-(sz * r), sx * r);
            // Nothing runs down where it is flat.
            let d = k * deep * (s2 / (s2 + STEEP * STEEP));
            let (v, g) = furrows(V3x8::new(p.x * f, p.y + f, p.z * f), across);
            h += d * v;
            let g = d * g * f;
            sx += across.0 * g;
            sz += across.1 * g;
        }
        f *= 2.03;
        deep *= gain;
    }
    (h, lost, lost_slope)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(k: i32) -> V3x8 {
        let f = |s: f64| Fx8::from_array(std::array::from_fn(|i| (((k * 8 + i as i32) as f64 * s).fract() * 40.0) as f32));
        V3x8::new(f(0.754_877_666), Fx8::splat(0.5), f(0.569_840_291))
    }

    #[test]
    fn gullies_run_down_the_slope() {
        // What the first layer adds changes far less along the slope than
        // across it.
        let (w, e) = (Fx8::zero(), 0.02f32);
        let (mut along, mut over) = (0.0, 0.0);
        for k in 0..400 {
            let p = at(k);
            let base = |p| height(p, w, 0, 0.5).0;
            let part = |p| height(p, w, 1, 0.5).0 - base(p);
            let step = |x: Fx8, z: Fx8| V3x8::new(x, Fx8::zero(), z);
            let g = |f: &dyn Fn(V3x8) -> Fx8, x: Fx8, z: Fx8| (f(p + step(x, z) * e) - f(p - step(x, z) * e)) * (0.5 / e);
            let (one, no) = (Fx8::one(), Fx8::zero());
            let (sx, sz) = (g(&base, one, no), g(&base, no, one));
            let r = (sx * sx + sz * sz + 1e-9).sqrt().recip();
            along += g(&part, sx * r, sz * r).abs().sum();
            over += g(&part, -(sz * r), sx * r).abs().sum();
        }
        assert!(along < 0.45 * over, "{along} along, {over} across");
    }

    #[test]
    fn heights_stay_in_range_and_fade_with_the_footprint() {
        let (mut lo, mut hi, mut far) = (f32::MAX, f32::MIN, 0.0f32);
        for k in 0..2000 {
            let v = eroded::<false>(at(k), Fx8::zero(), 7, 0.5).v;
            let smooth = eroded::<false>(at(k), Fx8::splat(10.0), 7, 0.5).v;
            let base = height(at(k), Fx8::zero(), 0, 0.5).0;
            far = far.max((smooth - base).abs().to_array().into_iter().fold(0.0, f32::max));
            for v in v.to_array() {
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        assert!(lo > -0.7 && hi < 1.7 && hi > 0.8, "{lo} {hi}");
        assert!(far < 1e-6);
    }
}
