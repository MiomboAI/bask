//! Batched SIMD occlusion ray sampling and setup for bokeh discs and trails.
//!
//! One eight-lane path (`emit_rays`) generates occlusion `Sight` rays for both
//! still discs (`SightPrep`) and moving trails (`push_trail_rays`), emitting
//! `1..=8` rays per call so short probes and full batches share one implementation.
//! Shared Roberts R2 lamp-face points are cached in L1 as structure-of-arrays tables.

use super::{Seen, Spot};
use crate::bokeh::OF_ROW;
use crate::matter::{Goal, Sight};
use em_base::hash::{combine, mix8, unit};
use em_base::sampler::evenly;
use em_base::{Fx8, Ix8, V3x8, LANES, V3};
use std::f32::consts::TAU;
use std::sync::OnceLock;

/// Seed where shared unit-disc points on every lamp face begin.
pub(super) const POINTS: u32 = 0x6c61_6d70;
const STEP_U32: [u32; 5] = [
    (0.618_033_988_75f64 * 4_294_967_296.0) as u32,
    (0.414_213_562_37f64 * 4_294_967_296.0) as u32,
    (0.732_050_807_57f64 * 4_294_967_296.0) as u32,
    (0.754_877_666_25f64 * 4_294_967_296.0) as u32,
    (0.569_840_290_99f64 * 4_294_967_296.0) as u32,
];
const SHARED_CAP: usize = 1024;

pub(in crate::bokeh) type SharedDisc = ([f32; SHARED_CAP], [f32; SHARED_CAP]);
pub(in crate::bokeh) type Samples8 = (Fx8, Fx8, Fx8, Fx8, Fx8, [u32; LANES]);

#[inline(always)]
pub(in crate::bokeh) fn shared_disc() -> &'static SharedDisc {
    static TABLE: OnceLock<Box<SharedDisc>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let (mut lx, mut ly) = ([0.0f32; SHARED_CAP], [0.0f32; SHARED_CAP]);
        for i in 0..SHARED_CAP {
            let [.., far, turn] = evenly(POINTS, i as u32);
            let ((sin, cos), r) = ((turn * TAU).sin_cos(), far.sqrt());
            (lx[i], ly[i]) = (cos * r, sin * r);
        }
        Box::new((lx, ly))
    })
}

#[inline(always)]
pub(in crate::bokeh) fn points_base() -> [u32; 2] {
    static BASE: OnceLock<[u32; 2]> = OnceLock::new();
    *BASE.get_or_init(|| [combine(POINTS, 3), combine(POINTS, 4)])
}

/// Per-pixel quasi-random ray generator with pre-hashed R2 base offsets.
#[derive(Copy, Clone)]
pub(in crate::bokeh) struct PixelGen {
    seed: u32,
    base: [u32; 5],
    shift: [f32; 2],
    loose: bool,
}

impl PixelGen {
    #[inline(always)]
    pub fn new(seed: u32, loose: f32) -> PixelGen {
        let base = std::array::from_fn(|k| combine(seed, k as u32));
        PixelGen { seed, base, shift: [unit(base[3]) * loose, unit(base[4]) * loose], loose: loose > 0.0 }
    }

    /// Draw up to eight consecutive ray samples `i0..i0+8` and their per-ray seeds.
    #[inline(always)]
    pub fn samples8(&self, i0: u32, shared: bool, disc: &SharedDisc, pbase: [u32; 2]) -> Samples8 {
        let iv = Ix8::from_array([0, 1, 2, 3, 4, 5, 6, 7]) + Ix8::splat(i0 as i32);
        let seeds = mix8(Ix8::splat(self.seed as i32) ^ (iv * Ix8::splat(0x9e37_79b9u32 as i32) + Ix8::splat(0x7f4a_7c15))).to_array().map(|v| v as u32);
        let u8 = |base: u32, step: u32| (Ix8::splat(base as i32) + iv * Ix8::splat(step as i32)).shr::<8>().to_float() * (1.0 / 16_777_216.0);
        let (s, px, py) = (u8(self.base[0], STEP_U32[0]), u8(self.base[1], STEP_U32[1]), u8(self.base[2], STEP_U32[2]));
        let (lx, ly) = if !shared {
            let ((sin, cos), r) = ((u8(self.base[4], STEP_U32[4]) * TAU).sin_cos(), u8(self.base[3], STEP_U32[3]).sqrt());
            (cos * r, sin * r)
        } else if !self.loose && (i0 as usize) + LANES <= SHARED_CAP {
            (Fx8::load(&disc.0[i0 as usize..]), Fx8::load(&disc.1[i0 as usize..]))
        } else {
            let ((sin, cos), r) = (((u8(pbase[1], STEP_U32[4]) + self.shift[1]).fract() * TAU).sin_cos(), (u8(pbase[0], STEP_U32[3]) + self.shift[0]).fract().sqrt());
            (cos * r, sin * r)
        };
        (s, px, py, lx, ly, seeds)
    }
}

#[inline(always)]
fn emit_rays(start: V3x8, end: V3x8, face0: V3x8, slip: Fx8, s: Fx8, (seeds, goal, count): ([u32; LANES], Goal, usize), sights: &mut Vec<Sight>) {
    let o = start + end * slip;
    let to = face0 + end - o;
    let dist = to.len();
    let pos = dist.gt(Fx8::zero());
    let d = V3x8::select(pos, to * pos.select(dist.recip(), Fx8::zero()), V3x8::splat(V3::Z));
    let (ol, dl, da, sa) = (o.to_lanes(), d.to_lanes(), dist.to_array(), s.to_array());
    for k in 0..count {
        sights.push(Sight { lens: true, ..Sight::to_light(ol[k], dl[k], da[k], goal, sa[k], seeds[k]) });
    }
}

/// Eight-wide SIMD ray generator for still or single-instant discs (`all.len()` divides `LANES`).
#[derive(Copy, Clone)]
pub(in crate::bokeh) struct SightPrep {
    n: usize,
    eye: [[V3; 3]; OF_ROW],
    step: [V3x8; 2],
    face: [V3x8; 3],
    slip: Fx8,
    inv_of: Fx8,
    image_s: Fx8,
    use_s: bool,
    fixed_s: bool,
    goal: Goal,
}

impl SightPrep {
    #[inline(always)]
    pub fn new(all: &[Spot], pixel: f32) -> SightPrep {
        let (n, one) = (all.len(), &all[0]);
        debug_assert!(n > 0 && n <= OF_ROW && LANES % n == 0);
        let eye = std::array::from_fn(|i| { let s = &all[i % n]; [s.image.eye.o, s.image.eye.x * s.image.pupil.0, s.image.eye.y * s.image.pupil.1] });
        let at = |k: usize| &all[k % n];
        SightPrep {
            n, eye,
            step: [V3x8::from_lanes(|k| eye[k % n][1] * (at(k).side(pixel) / at(k).image.blur.0)), V3x8::from_lanes(|k| eye[k % n][2] * (at(k).side(pixel) / at(k).image.blur.1))],
            face: [0, 1, 2].map(|j| V3x8::from_lanes(|k| at(k).face[j])),
            slip: Fx8::from_array(std::array::from_fn(|k| at(k).slip())),
            inv_of: Fx8::from_array(std::array::from_fn(|k| if at(k).when.of > 0 { 1.0 / at(k).when.of as f32 } else { 0.0 })),
            image_s: Fx8::from_array(std::array::from_fn(|k| at(k).image.s)),
            use_s: one.when.turn.is_some(), fixed_s: one.when.of == 0, goal: one.goal,
        }
    }

    #[inline(always)]
    pub fn origins(&self, seen: &[Seen], lane: usize) -> V3x8 {
        let base: [V3; OF_ROW] = std::array::from_fn(|i| { let e = self.eye[i]; e[0] + e[1] * seen[i % self.n].x.lane(lane) + e[2] * seen[i % self.n].y.lane(lane) });
        V3x8::from_lanes(|k| base[k % self.n])
    }

    #[inline(always)]
    pub fn push_rays(&self, base_o: V3x8, (s, px, py, lx, ly, seeds): Samples8, count: usize, sights: &mut Vec<Sight>) {
        let s = if self.use_s { s } else if self.fixed_s { self.image_s } else { self.image_s + (s - 0.5) * self.inv_of };
        let start = base_o + self.step[0] * (px - 0.5) + self.step[1] * (py - 0.5);
        emit_rays(start, self.face[1] * lx + self.face[2] * ly, self.face[0], self.slip, s, (seeds, self.goal, count), sights);
    }
}

/// Emit `count` (`1..=LANES`) SIMD occlusion rays linearly interpolated between trail keyframes `a` and `b`.
#[inline(always)]
pub(in crate::bokeh) fn push_trail_rays((a, b): (&Spot, &Spot), (t, s): (Fx8, Fx8), pupil: (Fx8, Fx8), (_, px, py, lx, ly, seeds): Samples8, (pixel, count): (f32, usize), sights: &mut Vec<Sight>) {
    let l3 = |u: V3, v: V3| V3x8::splat(u) + V3x8::splat(v - u) * t;
    let x = pupil.0 + (px - 0.5) * pixel / (Fx8::splat(a.image.blur.0) + t * (b.image.blur.0 - a.image.blur.0));
    let y = pupil.1 + (py - 0.5) * pixel / (Fx8::splat(a.image.blur.1) + t * (b.image.blur.1 - a.image.blur.1));
    let start = l3(a.image.eye.o, b.image.eye.o)
        + l3(a.image.eye.x * a.image.pupil.0, b.image.eye.x * b.image.pupil.0) * x
        + l3(a.image.eye.y * a.image.pupil.1, b.image.eye.y * b.image.pupil.1) * y;
    let end = l3(a.face[1], b.face[1]) * lx + l3(a.face[2], b.face[2]) * ly;
    let slip = Fx8::splat(a.slip()) + t * (b.slip() - a.slip());
    emit_rays(start, end, l3(a.face[0], b.face[0]), slip, s, (seeds, a.goal, count), sights);
}
