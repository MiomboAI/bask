//! Sparks: bright things out of focus that a path has seen by itself, in a
//! drop, in glass or in a mirror. `sparks` shares them out over their discs.
//!
//! The rays beside a path tell to first order where on the film the lens shows
//! the same thing through another part of the pupil. So whoever has found a
//! spark by way of one point of the pupil can look for it by way of any other.

use super::cone::Beside;
use super::{Errand, Paths, Tracer, LANES};
use crate::camera;
use crate::frame::{Part, Settings};
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::{Fx8, V3x8, V3};
use std::f32::consts::PI;

/// Where on the film the lens shows something that a path has come upon, in
/// half-widths of the picture to the right and up.
#[derive(Copy, Clone, Default, Debug, PartialEq)]
pub struct Shift {
    /// How far it is there from where the path came, by way of the same point
    /// of the pupil: it may have passed close by.
    pub off: [f32; 2],
    /// How far it moves with that point, for a pupil radius: to the right and
    /// up for a step to the right, and then for one up.
    pub by: [f32; 4],
}

impl Shift {
    /// For a step `(x, y)` across the pupil.
    #[inline(always)]
    pub fn of(&self, (x, y): (Fx8, Fx8)) -> (Fx8, Fx8) {
        let [a, b, c, d] = self.by;
        (x * a + y * c, x * b + y * d)
    }

    /// Radius of the disc that the whole pupil makes of a point, a mean over
    /// its axes.
    pub fn blur(&self) -> f32 {
        (0.5 * self.by.iter().map(|v| v * v).sum::<f32>()).sqrt()
    }

    /// Do both belong to the same thing? Drops are not perfect lenses, so they
    /// need not be the same.
    pub fn is_like(&self, other: &Shift) -> bool {
        let apart = Shift { by: std::array::from_fn(|k| self.by[k] - other.by[k]), ..*self };
        apart.blur() < 0.5 * self.blur().max(other.blur())
    }
}

/// What a path has found.
#[derive(Copy, Clone, Debug)]
pub struct Spark {
    /// The pixel, in its tile, and which of its samples this is.
    pub pixel: u32,
    pub index: u32,
    /// What that sample counts for, and the light that it brings for a weight
    /// of one: `Part::Air` and `Part::Shine`.
    pub weight: f32,
    pub light: [V3; 2],
    pub shift: Shift,
    /// Over how many pixels it will be laid out, as even as they are in the end:
    /// at first all those that have a part in it.
    pub over: f32,
}

impl Spark {
    pub fn all(&self) -> V3 {
        self.light[0] + self.light[1]
    }

    /// What its light brings to the pixel where it was found.
    pub fn brings(&self) -> V3 {
        self.all() * self.weight
    }
}

/// Pixels overlap, and what lies between some goes to all of them: over how many
/// one find is laid by that, and how much wider that makes a disc.
pub(crate) const ONE: f32 = 2.25;
const EDGE: f32 = 0.85;
/// Smallest blur radius, in pixels, that is worth it.
const LEAST: f32 = 0.0;
/// Largest, in half-widths of the picture: farther than that first order does
/// not lead.
const FARTHEST: f32 = 0.5;

/// A ray to look for a spark along.
pub(crate) struct Again {
    pub o: V3,
    pub d: V3,
    pub s: f32,
    pub seed: u32,
    pub index: u32,
    /// Strength from which on it is one.
    pub limit: f32,
}

/// Look for sparks along such rays: what each brings, and how the lens shows
/// it.
pub(crate) fn look_again(r: &Prepared, set: &Settings, rays: &[Again]) -> Vec<Option<(V3, Shift)>> {
    let mut p = Paths::new(rays.len());
    p.spread.fill(r.scene.camera.half_pixel(set.w));
    p.weight.fill(1.0);
    for (i, a) in rays.iter().enumerate() {
        p.turn(i, a.o, a.d);
        (p.s[i], p.seed[i], p.index[i], p.limit[i]) = (a.s, a.seed, a.index, a.limit);
    }
    Tracer::new(r, set, Errand::Glance).trace(&mut p);
    (0..rays.len()).map(|i| p.spark(i, set.w).map(|s| (s.all(), s.shift))).collect()
}

impl Paths {
    /// The spark that path `i` has found in a picture `w` pixels wide. All that
    /// it sees directly counts as one, if most of that comes from one place.
    pub(super) fn spark(&self, i: usize, w: usize) -> Option<Spark> {
        if self.glint[i] <= 0.0 {
            return None;
        }
        let light = [Part::Air, Part::Shine].map(|k| self.light[k as usize][i] / self.weight[i]);
        let (all, blur) = ((light[0] + light[1]).strength(), self.shift[i].blur());
        let shows = all.is_finite() && all > self.limit[i] && self.glint[i] > 0.5 * all * self.weight[i];
        let radius = blur * 0.5 * w as f32;
        // Sharp or near-focus sun glints already receive dense analytic glances
        // in `Part::Shine`: only pull them into `sparks` when genuinely defocused
        // into a bokeh disc so they are never stripped into `strays` or `f.air`.
        let least = if light[1].strength() > light[0].strength() { 1.5 } else { LEAST };
        let over = PI * (radius + EDGE).powi(2);
        (shows && radius > least && blur < FARTHEST).then(|| Spark { pixel: self.pixel[i], index: self.index[i], weight: self.weight[i], light, shift: self.shift[i], over })
    }

    /// What path `i` has seen directly, if it is bright, not a spark, and
    /// arrived by an unknown scattered way (such as a smear or mist) rather
    /// than a sharp specular chain. `Part::Shine` is already evaluated
    /// deterministically per sample and stays out of `strays`.
    pub(super) fn stray(&self, i: usize) -> Option<V3> {
        if self.beside[i] != Beside::Unknown {
            return None;
        }
        let light = self.light[Part::Air as usize][i];
        let l = light.strength();
        (l.is_finite() && l > self.limit[i] * self.weight[i]).then_some(light)
    }

    /// Path `i` sees `light`, which the lens moves by `shift`.
    #[inline(always)]
    pub(super) fn note(&mut self, i: usize, light: V3, shift: Shift) {
        let l = light.strength();
        if l > self.glint[i] {
            (self.glint[i], self.shift[i]) = (l, shift);
        }
    }

    /// Would such light make a spark of path `i`, or a good part of one?
    #[inline(always)]
    pub(super) fn is_bright(&self, i: usize, light: V3) -> bool {
        light.strength() > 0.25 * self.limit[i] * self.weight[i]
    }
}

impl Tracer<'_> {
    /// Note the `light` that the first of the paths `idx` have come upon where
    /// it may be a spark; `near` is one over how far they went since they set
    /// out.
    pub(super) fn note_all(&self, p: &mut Paths, idx: &[u32; LANES], light: &[V3], near: Fx8) {
        let bright = |p: &Paths, l: usize| {
            let i = idx[l] as usize;
            p.is_unmet(i) && p.beside[i] != Beside::Unknown && p.is_bright(i, light[l])
        };
        if !(0..light.len()).any(|l| bright(p, l)) {
            return;
        }
        let shift = self.shift(p, idx, V3x8::load_at(&p.d, idx), near);
        for l in 0..light.len() {
            if bright(p, l) {
                p.note(idx[l] as usize, light[l], shift[l]);
            }
        }
    }
}

/// The random numbers of the samples of a pixel.
pub(crate) fn seed(set: &Settings, x: usize, y: usize) -> u32 {
    combine(combine(x as u32 | (y as u32) << 16, set.seed), 0x51_ab)
}

/// Dimensions of the sampler that a ray takes before it looks for a spark: none
/// of those that the path goes on to use.
pub(crate) const PUPIL: u32 = camera::DIMS - 1;
