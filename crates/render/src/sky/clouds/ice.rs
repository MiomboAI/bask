//! Cirrus: ice crystals that fall out of small heads high above all other
//! clouds. The wind drops towards the ground, so the further they have fallen
//! the more they lag behind, and every head draws a bent streak after it, which
//! frays and ends where the crystals have evaporated.

use super::super::air::Air;
use super::light::phase;
use super::reach;
use em_base::{Fx8, V3x8, V3};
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
/// Two winds blew here one after the other: where to, and which part of the
/// noise belongs to each.
const WINDS: [(f32, f32, f32); 2] = [(0.94, 0.34, 0.0), (0.77, -0.64, 41.0)];

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// Fibres side by side: the finer ones are hardly shorter than the others.
fn hairs(along: Fx8, across: Fx8, own: f32, width: Fx8) -> Fx8 {
    let (mut long, mut thin, mut much, mut sum) = (0.24, 2.1, 1.0, Fx8::zero());
    for k in 0..HAIRS {
        let keep = (splat(1.6) - width * (2.0 * thin)).saturate();
        if !keep.gt(Fx8::zero()).any() {
            break;
        }
        let at = V3x8::new(along * long, splat(own - 6.2 + k as f32 * 7.1), across * thin);
        sum += noise::gradient::<false>(at).0 * keep * much;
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

    /// Optical depth of the streaks along `d`, and their distance.
    #[inline(always)]
    fn depth(&self, d: V3x8, step: f32) -> (Fx8, Fx8) {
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
            if !much.gt(splat(-0.45)).any() {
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
                let hairs = hairs(along, across, own, width);
                let n = (much + heads * 0.9 + hairs * 0.75 - fallen * 0.25).saturate();
                sum += n * n * (1.0 - fallen);
            }
        }
        (sum * (2.0 / LEVELS as f32 * self.much * 1.1) / d.y.max(splat(0.12)).sqrt(), middle)
    }

    /// Share of light from behind that gets through.
    pub fn pass(&self, d: V3x8, step: f32) -> Fx8 {
        (self.depth(d, step).0 * -1.0).exp()
    }

    /// Its light, the share of what is behind that gets through, and how far
    /// away it is.
    pub fn look(&self, d: V3x8, step: f32) -> (V3x8, Fx8, Fx8) {
        let (tau, middle) = self.depth(d, step);
        let c = d.dot(V3x8::splat(self.to_sun));
        // The bulk of what crystals bend, what their edges throw close around
        // the sun, and what goes everywhere.
        let f = phase(splat(0.66), c) * 0.4 + phase(splat(0.96), c) * 0.15 + phase(Fx8::zero(), c) * 0.9;
        let light = V3x8::splat(self.sun) * f + V3x8::splat(self.dome * (0.35 / PI));
        (light, (tau * -1.0).exp(), middle)
    }
}
