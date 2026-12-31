//! Cirrus: ice crystals that fall out of small heads high above all other
//! clouds. The wind drops towards the ground, so the further they have fallen
//! the more they lag behind, and every head draws a bent streak after it, which
//! frays and ends where the crystals have evaporated.

use super::super::air::Air;
use super::light::phase;
use super::reach;
use em_base::{Fx8, Ix8, V3x8, V3};
use em_field::noise;
use std::f32::consts::PI;

/// Height of the heads and how far their crystals fall, km.
pub const HIGH: f32 = 8.8;
const FALL: f32 = 1.1;
/// How far they lag behind in the end, km.
const LAG: f32 = 9.0;
/// Heights at which one looks for them.
const LEVELS: usize = 20;
/// Sizes of fibres, each half as thick as the one before.
const HAIRS: usize = 5;
/// Strict upper bound on `em_field::noise::gradient::<false>(p).0`.
const NOISE_MOST: f32 = 1.88;
/// Two winds blew here one after the other: where to, and which part of the
/// noise belongs to each.
const WINDS: [(f32, f32, f32); 2] = [(0.94, 0.34, 0.0), (0.77, -0.64, 41.0)];

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// Gradient noise on a constant-`y` slice, matching
/// `em_field::noise::gradient::<false>(V3x8::new(x, splat(y), z)).0` while
/// hoisting the scalar `y` floor, fade and lattice-hash terms out of the
/// eight corners.
#[inline(always)]
pub(super) fn gradient_slice(x: Fx8, y: f32, z: Fx8) -> Fx8 {
    let fx0 = x.floor();
    let fz0 = z.floor();
    let ix = fx0.to_int();
    let iz = fz0.to_int();
    let dx0 = x - fx0;
    let dz0 = z - fz0;
    let dx1 = dx0 - 1.0;
    let dz1 = dz0 - 1.0;

    let fy0 = y.floor();
    let iy = fy0 as i32;
    let dy0 = y - fy0;
    let dy1 = dy0 - 1.0;
    let v = dy0 * dy0 * dy0 * (dy0 * (dy0 * 6.0 - 15.0) + 10.0);

    let fade = |t: Fx8| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, w) = (fade(dx0), fade(dz0));

    let one = Ix8::splat(1);
    let (px, py, pz) = (Ix8::splat(0x27d4_eb2f), 0x1656_67b1i32, Ix8::splat(0x9e37_79b1u32 as i32));
    let (hx0, hx1) = (ix * px, (ix + one) * px);
    let (hy0, hy1) = (Ix8::splat(iy.wrapping_mul(py)), Ix8::splat(iy.wrapping_add(1).wrapping_mul(py)));
    let (hz0, hz1) = (iz * pz, (iz + one) * pz);
    let (dy0s, dy1s) = (splat(dy0), splat(dy1));
    let mix = Ix8::splat(0x85eb_ca77u32 as i32);
    let mask = Ix8::splat(1023);
    let k = 1.0 / 512.0;

    let dot = |hx: Ix8, hy: Ix8, hz: Ix8, dx: Fx8, dy: Fx8, dz: Fx8| {
        let mut h = hx + hy + hz;
        h = (h ^ h.shr::<15>()) * mix;
        h = h ^ h.shr::<13>();
        let gx = (h & mask).to_float() * k - 1.0;
        let gy = (h.shr::<10>() & mask).to_float() * k - 1.0;
        let gz = (h.shr::<20>() & mask).to_float() * k - 1.0;
        gx.mul_add(dx, gy.mul_add(dy, gz * dz))
    };

    let c000 = dot(hx0, hy0, hz0, dx0, dy0s, dz0);
    let c100 = dot(hx1, hy0, hz0, dx1, dy0s, dz0);
    let c010 = dot(hx0, hy1, hz0, dx0, dy1s, dz0);
    let c110 = dot(hx1, hy1, hz0, dx1, dy1s, dz0);
    let c001 = dot(hx0, hy0, hz1, dx0, dy0s, dz1);
    let c101 = dot(hx1, hy0, hz1, dx1, dy0s, dz1);
    let c011 = dot(hx0, hy1, hz1, dx0, dy1s, dz1);
    let c111 = dot(hx1, hy1, hz1, dx1, dy1s, dz1);

    let x00 = u.mix(c000, c100);
    let x10 = u.mix(c010, c110);
    let x01 = u.mix(c001, c101);
    let x11 = u.mix(c011, c111);
    let y0 = x00 + (x10 - x00) * v;
    let y1 = x01 + (x11 - x01) * v;
    w.mix(y0, y1) * 1.25
}

/// Fibres side by side: the finer ones are hardly shorter than the others.
/// Stops early once no remaining octaves can lift `base + sum * 0.75` above zero.
fn hairs(along: Fx8, across: Fx8, own: f32, width: Fx8, base: Fx8) -> Fx8 {
    let mut keeps = [Fx8::zero(); HAIRS];
    let mut rem = [Fx8::zero(); HAIRS + 1];
    let (mut thin, mut amp) = (2.1f32, 1.0f32);
    let mut active = 0usize;
    for k in 0..HAIRS {
        let keep = (splat(1.6) - width * (2.0 * thin)).saturate();
        if !keep.gt(Fx8::zero()).any() {
            break;
        }
        keeps[k] = keep;
        active = k + 1;
        thin *= 2.1;
        amp *= 0.68;
    }
    if active == 0 {
        return Fx8::zero();
    }
    let mut tail = Fx8::zero();
    for k in (0..active).rev() {
        amp /= 0.68;
        tail += keeps[k] * (amp * (NOISE_MOST * 0.75));
        rem[k] = tail;
    }
    if !(base + rem[0]).gt(Fx8::zero()).any() {
        return Fx8::zero();
    }
    let (mut long, mut thin, mut much, mut sum) = (0.24f32, 2.1f32, 1.0f32, Fx8::zero());
    for k in 0..active {
        sum += gradient_slice(along * long, own - 6.2 + k as f32 * 7.1, across * thin) * keeps[k] * much;
        if k + 1 < active && !(base + sum * 0.75 + rem[k + 1]).gt(Fx8::zero()).any() {
            break;
        }
        long *= 1.25;
        thin *= 2.1;
        much *= 0.68;
    }
    sum
}

pub struct Ice {
    much: f32,
    to_sun: V3,
    /// Light of the sun up there, and of the sky.
    sun: V3,
    dome: V3,
}

impl Ice {
    pub fn new(much: f32, to_sun: V3, air: &Air) -> Ice {
        Ice { much, to_sun, sun: air.beam(HIGH), dome: air.dome }
    }

    /// Optical depth of the streaks along `d`, and their distance. Independent
    /// of the sun's position and of sibling lanes in the packet.
    #[inline(always)]
    pub fn depth(&self, d: V3x8, step: f32) -> (Fx8, Fx8) {
        let middle = reach(d.y, HIGH - 0.4 * FALL);
        let width = middle * step / d.y.max(splat(0.03));
        let mut reaches = [Fx8::zero(); LEVELS];
        let mut have_reaches = false;
        let mut sum = Fx8::zero();
        for (dx, dz, own) in WINDS {
            // Where there are any at all.
            let p = d * middle;
            let far = V3x8::new(p.x * 0.021, splat(own + 1.3), p.z * 0.03);
            let much = noise::fbm::<false>(far, width * 0.03, 4, 0.5).v * 1.5 + (self.much * 0.8 - 0.42);
            let active = much.gt(splat(-0.45));
            if !active.any() {
                continue;
            }
            if !have_reaches {
                for (k, r) in reaches.iter_mut().enumerate() {
                    let fallen = (k as f32 + 0.5) / LEVELS as f32;
                    *r = reach(d.y, HIGH - FALL * fallen);
                }
                have_reaches = true;
            }
            let d_along = d.x * dx + d.z * dz;
            let d_across = d.z * dx - d.x * dz;
            for (k, &r) in reaches.iter().enumerate() {
                let fallen = (k as f32 + 0.5) / LEVELS as f32;
                let along = d_along * r + LAG * fallen * fallen;
                let across = d_across * r;
                let bend = noise::fbm::<false>(V3x8::new(along * 0.035, splat(own + 5.1), across * 0.045), width * 0.045, 3, 0.45).v;
                let across = across + bend * 7.0 + fallen * fallen * 1.8;
                let heads = noise::fbm::<false>(V3x8::new(along * 0.16, splat(own + 9.7), across * 0.34), width * 0.34, 3, 0.55).v;
                let base = much + heads * 0.9 - fallen * 0.25;
                let hairs = hairs(along, across, own, width, base);
                let n = (base + hairs * 0.75).saturate();
                sum += active.select(n * n * (1.0 - fallen), Fx8::zero());
            }
        }
        (sum * (2.0 / LEVELS as f32 * self.much * 1.1) / d.y.max(splat(0.12)).sqrt(), middle)
    }

    /// Share of light from behind that gets through.
    pub fn pass(&self, d: V3x8, step: f32) -> Fx8 {
        (self.depth(d, step).0 * -1.0).exp()
    }

    /// Shade precomputed cirrus optical depth `tau` and distance `middle`.
    #[inline(always)]
    pub fn shade(&self, d: V3x8, tau: Fx8, middle: Fx8) -> (V3x8, Fx8, Fx8) {
        let c = d.dot(V3x8::splat(self.to_sun));
        // The bulk of what crystals bend, what their edges throw close around
        // the sun, and what goes everywhere.
        let f = phase(splat(0.66), c) * 0.4 + phase(splat(0.96), c) * 0.15 + phase(Fx8::zero(), c) * 0.9;
        let light = V3x8::splat(self.sun) * f + V3x8::splat(self.dome * (0.35 / PI));
        (light, (tau * -1.0).exp(), middle)
    }

    /// Its light, the share of what is behind that gets through, and how far
    /// away it is.
    pub fn look(&self, d: V3x8, step: f32) -> (V3x8, Fx8, Fx8) {
        let (tau, middle) = self.depth(d, step);
        self.shade(d, tau, middle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    #[test]
    fn gradient_slice_and_hairs_match_full_evaluation() {
        let mut r = Rng::new(31);
        for _ in 0..500 {
            let x = Fx8::from_array(std::array::from_fn(|_| r.range(-50.0, 50.0)));
            let z = Fx8::from_array(std::array::from_fn(|_| r.range(-50.0, 50.0)));
            let y = r.range(-20.0, 60.0);
            let got = gradient_slice(x, y, z);
            let want = noise::gradient::<false>(V3x8::new(x, splat(y), z)).0;
            assert!((got - want).abs().lt(splat(1e-5)).all(), "{got:?} vs {want:?}");
        }
        for _ in 0..300 {
            let along = Fx8::from_array(std::array::from_fn(|_| r.range(-40.0, 40.0)));
            let across = Fx8::from_array(std::array::from_fn(|_| r.range(-40.0, 40.0)));
            let width = Fx8::from_array(std::array::from_fn(|_| r.range(0.0, 0.4)));
            let base = Fx8::from_array(std::array::from_fn(|_| r.range(-2.5, 0.8)));
            let got = (base + hairs(along, across, 41.0, width, base) * 0.75).saturate();
            // Full evaluation without early exit.
            let (mut long, mut thin, mut much, mut full) = (0.24f32, 2.1f32, 1.0f32, Fx8::zero());
            for k in 0..HAIRS {
                let keep = (splat(1.6) - width * (2.0 * thin)).saturate();
                if !keep.gt(Fx8::zero()).any() {
                    break;
                }
                let at = V3x8::new(along * long, splat(41.0 - 6.2 + k as f32 * 7.1), across * thin);
                full += noise::gradient::<false>(at).0 * keep * much;
                long *= 1.25;
                thin *= 2.1;
                much *= 0.68;
            }
            let want = (base + full * 0.75).saturate();
            assert!((got - want).abs().lt(splat(1e-5)).all(), "{got:?} vs {want:?}");
        }
    }
}
