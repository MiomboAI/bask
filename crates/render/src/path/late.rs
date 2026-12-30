//! How old light is.
//!
//! Light goes thirty centimetres in a nanosecond. Who asks for it gets not one
//! picture but the pieces it is made of, sorted by how far they have come from
//! their lamp to the lens: so all that a picture shows while light is still
//! under way is a sum over the shorter ways, and paths are followed only once.
//!
//! What light goes through counts by how much it slows light (`Material::slows`).
//! Light from outside has always been there and is told apart.

use super::{by_batches, Errand, Paths, Record, Tracer, BATCH};
use crate::frame::{Part, Settings, PARTS};
use crate::matter::Goal;
use crate::prepare::Prepared;
use em_base::hash::unit;
use em_base::{Fx8, LANES, V3};
use std::array::from_fn;

/// How far light has come that does not come from a lamp.
pub(super) const ALWAYS: f32 = f32::NEG_INFINITY;

/// How far light has come that is asked for at a `goal` which is `dist` from
/// somewhere that lies `way` from the lens.
#[inline(always)]
pub(super) fn since(goal: Goal, way: f32, dist: f32) -> f32 {
    match goal {
        Goal::Lamp(_) | Goal::Place => way + dist,
        Goal::Sun | Goal::Sky => ALWAYS,
    }
}

/// Where light has to be known to the last, paths that still can bring some in
/// time end by chance only when they are worth this much less than others that
/// end so. Late light is faint, and is all there is once the lamps are out.
const PATIENT: f32 = 100.0;

/// A piece of light that a path has found.
struct Find {
    path: u32,
    way: f32,
    /// Whether it has an edge: see `Come::apart`.
    apart: bool,
    /// By `Part`, without the sun in smooth things, which nobody asks for here.
    light: [V3; KINDS],
}

/// `Part::Air`, `Part::Body` and `Part::Gloss`.
pub(crate) const KINDS: usize = 3;
const _: () = assert!(Part::Air as usize == 0 && Part::Body as usize == 1 && Part::Gloss as usize == 2 && PARTS == KINDS + 1);

/// All that a batch of paths has found.
pub(super) struct Log {
    finds: Vec<Find>,
    /// Has left the second rough surface, or was turned in the air.
    wandered: Vec<bool>,
    /// Paths this long end by chance like any others, shorter ones are rather kept.
    until: f32,
}

impl Log {
    fn new(n: usize, until: f32) -> Log {
        Log { finds: Vec::with_capacity(n * 8), wandered: vec![false; n], until }
    }

    /// Path `i` gets a companion, which stands behind all others.
    pub(super) fn split(&mut self, i: usize) {
        self.wandered.push(self.wandered[i]);
    }

    /// What path `i` finds from now on has come by way of more than one rough
    /// thing.
    pub(super) fn wander(&mut self, i: usize) {
        self.wandered[i] = true;
    }

    /// Does what path `i` comes upon by itself have an edge?
    pub(super) fn straight(&self, i: usize) -> bool {
        !self.wandered[i]
    }

    pub(super) fn note(&mut self, i: usize, parts: &[V3; PARTS], way: f32, apart: bool) {
        let light: [V3; KINDS] = from_fn(|k| parts[k]);
        let sum = light.iter().fold(V3::ZERO, |s, l| s + *l);
        if sum != V3::ZERO && sum.is_finite() {
            self.finds.push(Find { path: i as u32, way, apart, light });
        }
    }

    /// The chances of paths `idx` to go on, of which each is `worth` so much and
    /// would `keep` that chance in a picture for which age does not matter.
    pub(super) fn keeps(&self, way: &[f32], idx: &[u32; LANES], worth: Fx8, keep: Fx8) -> Fx8 {
        let early = Fx8::load_at(way, idx).lt(Fx8::splat(self.until));
        early.select((worth * PATIENT).clamp(0.0, 1.0).max(keep), keep)
    }
}

/// The steps in which light is told: what has come at the end of each and not at
/// that of the one before.
pub struct Steps {
    /// Longest ways, cm in air, from step to step longer.
    pub ends: Vec<f32>,
    /// How much longer they get while the shutter is open, with the end in the
    /// middle.
    pub open: f32,
    /// See `late::Gate`.
    pub to_the_last: bool,
}

impl Steps {
    /// Places in which light is kept: one for what has always been there, one for
    /// every step, and one for what comes later than all of them.
    pub fn places(&self) -> usize {
        self.ends.len() + 2
    }

    fn place(&self, way: f32) -> usize {
        if way == ALWAYS { 0 } else { 1 + self.ends.partition_point(|end| *end < way) }
    }
}

/// Light that an edge may run through, and so is never evened out.
#[derive(Copy, Clone)]
pub struct Apart {
    pub place: u32,
    pub pixel: u32,
    pub light: V3,
}

/// What has come to the pixels of a tile.
pub struct Come {
    /// What is seen of lamps themselves, and what comes straight from them, or by
    /// way of glass and mirrors, to the first rough surface: place after place of
    /// `Steps`. From outside only what is seen itself: daylight comes from all sides
    /// and is noisy.
    pub apart: Vec<Apart>,
    /// Whether there is other light, by its kind.
    pub rest: [bool; KINDS],
}

/// Pixels of a tile while light comes.
struct Pool {
    apart: Vec<Apart>,
    rest: [Vec<V3>; KINDS],
    weight: Vec<f32>,
}

impl Pool {
    fn add(&mut self, p: &Paths, steps: &Steps, pixels: usize) {
        for i in 0..p.own {
            self.weight[p.pixel[i] as usize] += p.weight[i];
        }
        let Some(log) = &p.log else { return };
        for f in &log.finds {
            let i = p.of[f.path as usize] as usize;
            // The paths of a pixel share out the time that the shutter is open.
            let when = (unit(p.seed[i]) + p.index[i] as f32 * 0.618_034).fract() - 0.5;
            let (place, pixel) = (steps.place(f.way + when * steps.open), p.pixel[i]);
            if f.apart {
                self.apart.push(Apart { place: place as u32, pixel, light: f.light.iter().fold(V3::ZERO, |s, l| s + *l) });
                continue;
            }
            for (rest, light) in self.rest.iter_mut().zip(f.light).filter(|(_, l)| *l != V3::ZERO) {
                if rest.is_empty() {
                    rest.resize(steps.places() * pixels, V3::ZERO);
                }
                rest[place * pixels + pixel as usize] += light;
            }
        }
    }

    /// Means in place of the sums, those of other light as `packed` numbers, which
    /// go to where zeros are, place after place.
    fn finish(self, to: [&mut [u32]; KINDS]) -> Come {
        let Pool { mut apart, rest, weight } = self;
        let share: Vec<f32> = weight.iter().map(|w| if *w > 0.0 { 1.0 / w } else { 0.0 }).collect();
        apart.sort_by_key(|a| (a.place, a.pixel));
        let apart = apart.chunk_by(|a, b| (a.place, a.pixel) == (b.place, b.pixel)).map(|same| {
            let light = same.iter().fold(V3::ZERO, |s, a| s + a.light) * share[same[0].pixel as usize];
            Apart { light, ..same[0] }
        });
        for (to, light) in to.into_iter().zip(&rest) {
            for ((to, light), share) in to.iter_mut().zip(light).zip(share.iter().cycle()).filter(|((_, l), _)| **l != V3::ZERO) {
                *to = packed(*light * *share);
            }
        }
        let mut all: Vec<Apart> = apart.collect();
        all.shrink_to_fit();
        Come { apart: all, rest: rest.map(|v| !v.is_empty()) }
    }
}

/// Send paths into the rectangle `[x, y, w, h]` for a picture that is to be told
/// in `steps`; `spp` of them for every pixel. They are added `to` its record like
/// any others. There is room for `rest` by kind, place and pixel, all of it zeros.
pub fn late_tile(r: &Prepared, set: &Settings, steps: &Steps, rect: [usize; 4], rest: [&mut [u32]; KINDS], to: &mut Record) -> Come {
    let pixels = rect[2] * rect[3];
    let last = steps.ends.last().filter(|_| steps.to_the_last);
    let until = last.map_or(0.0, |end| end + steps.open);
    let mut tracer = Tracer { until: Some(until), ..Tracer::new(r, set, Errand::Picture) };
    let mut pool = Pool { apart: vec![], rest: [const { vec![] }; KINDS], weight: vec![0.0; pixels] };
    by_batches(rect, |_, _| (0, set.spp), |spans| {
        let p = tracer.batch(spans);
        pool.add(&p, steps, pixels);
        to.add(&p, set.w, true);
    });
    pool.finish(rest)
}

impl Tracer<'_> {
    /// Paths of this errand keep a log if they have to.
    pub(super) fn log(&self, n: usize) -> Option<Log> {
        debug_assert!(n <= BATCH);
        self.until.map(|until| Log::new(n, until))
    }
}

/// Bits of one colour in a packed number, and the least exponent.
const BITS: i32 = 9;
const LEAST: i32 = -15;

/// Three colours in four bytes: nine bits each, and five for the exponent that
/// they share. The error is no more than two thousandths of the strongest, and evens
/// out in a sum.
pub fn packed(c: V3) -> u32 {
    let c = c.map(|v| v.clamp(0.0, 65408.0));
    let most = c.max_comp();
    if most <= 0.0 {
        return 0;
    }
    let of = |e: i32| ((BITS - e) as f32).exp2();
    let mut e = (((most.to_bits() >> 23) as i32) - 126).max(LEAST);
    if (most * of(e)).round() >= (1 << BITS) as f32 {
        e += 1;
    }
    let bits = |v: f32| (v * of(e)).round() as u32;
    bits(c.x) | bits(c.y) << 9 | bits(c.z) << 18 | ((e - LEAST) as u32) << 27
}

/// The colours in a `packed` number.
#[inline(always)]
pub fn unpacked(p: u32) -> V3 {
    // Two to the power of the exponent less the bits.
    let k = f32::from_bits((((p >> 27) as i32 + LEAST - BITS + 127) as u32) << 23);
    V3::new((p & 511) as f32, (p >> 9 & 511) as f32, (p >> 18 & 511) as f32) * k
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::combine;
    use em_base::v3;

    #[test]
    fn four_bytes_hold_a_colour() {
        for k in 0..4000 {
            let u = |n: u32| unit(combine(k, n));
            let c = v3(u(0), u(1), u(2)) * (u(3) * 28.0 - 13.0).exp2();
            let e = (unpacked(packed(c)) - c).map(f32::abs).max_comp();
            assert!(e <= c.max_comp() / 511.0, "{c:?} comes back as {:?}", unpacked(packed(c)));
        }
        assert_eq!(unpacked(packed(V3::ZERO)), V3::ZERO);
        assert_eq!(unpacked(packed(v3(511.7, 0.0, 1.0))), v3(512.0, 0.0, 1.0));
    }

    #[test]
    fn light_is_told_in_the_step_it_comes_in() {
        let s = Steps { ends: vec![10.0, 20.0, 30.0], open: 0.0, to_the_last: false };
        assert_eq!([ALWAYS, 0.0, 10.0, 10.1, 30.0, 30.1].map(|way| s.place(way)), [0, 1, 1, 2, 3, 4]);
        assert_eq!(s.places(), 5);
    }
}
