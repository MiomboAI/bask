//! How old light is.
//!
//! Light goes thirty centimetres in a nanosecond. Who asks for it gets not one
//! picture but the pieces it is made of, sorted by how far they have come from
//! their lamp to the lens: so all that a picture shows while light is still
//! under way is a sum over the shorter ways, and paths are followed only once.
//!
//! What light goes through counts by how much it slows light (`Material::slows`).
//! Light from outside has always been there and is told apart.

use super::record::spread;
use super::{by_batches, Errand, Paths, Record, Tracer, BATCH};
use crate::frame::{Part, Settings, PARTS};
use crate::matter::Goal;
use crate::prepare::Prepared;
use em_base::hash::unit;
use em_base::{Fx8, LANES, V3};
use std::array::from_fn;

/// How far light has come that does not come from a lamp.
pub(crate) const ALWAYS: f32 = f32::NEG_INFINITY;

/// How far light has come that is asked for at a `goal` which is `dist` from
/// somewhere that lies `way` from the lens, if what is between them `slows` it.
#[inline(always)]
pub(super) fn since(goal: Goal, way: f32, dist: f32, slows: f32) -> f32 {
    match goal {
        Goal::Lamp(_) | Goal::Place => way + dist * slows,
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
    /// Whether it has an edge: see `Come::edges`.
    edge: bool,
    /// By `Part`, without the sun in smooth things, which nobody asks for here.
    light: [V3; KINDS],
}

/// `Part::Air`, `Part::Body` and `Part::Gloss`.
pub(crate) const KINDS: usize = 3;
const _: () = assert!(Part::Air as usize == 0 && Part::Body as usize == 1 && Part::Gloss as usize == 2 && PARTS == KINDS + 1);
/// The latter two come from surfaces.
const LIT: usize = KINDS - 1;

/// All that a batch of paths has found.
pub(super) struct Log {
    finds: Vec<Find>,
    /// How far light has come at least that a path has asked lamps for from the
    /// first rough surface, be there something in its way or not.
    asked: Vec<f32>,
    /// Has left the second rough surface, or was turned in the air.
    wandered: Vec<bool>,
    /// Paths this long end by chance like any others, shorter ones are rather kept.
    until: f32,
}

impl Log {
    fn new(n: usize, until: f32) -> Log {
        Log { finds: Vec::with_capacity(n * 8), asked: vec![f32::INFINITY; n], wandered: vec![false; n], until }
    }

    /// Path `i` gets a companion, which stands behind all others.
    pub(super) fn split(&mut self, i: usize) {
        self.wandered.push(self.wandered[i]);
        self.asked.push(f32::INFINITY);
    }

    /// What path `i` finds from now on has come by way of more than one rough
    /// thing.
    pub(super) fn wander(&mut self, i: usize) {
        self.wandered[i] = true;
    }

    /// Is what path `i` comes upon light that falls on the first rough surface?
    pub(super) fn straight(&self, i: usize) -> bool {
        !self.wandered[i]
    }

    /// Path `i` has asked from there for light that would be `way` old.
    pub(super) fn ask(&mut self, i: usize, way: f32) {
        self.asked[i] = self.asked[i].min(way);
    }

    pub(super) fn note(&mut self, i: usize, parts: &[V3; PARTS], way: f32, edge: bool) {
        let light: [V3; KINDS] = from_fn(|k| parts[k]);
        let sum = light.iter().fold(V3::ZERO, |s, l| s + *l);
        if sum != V3::ZERO && sum.is_finite() {
            self.finds.push(Find { path: i as u32, way, edge, light });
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
    /// How far light has come that is to be known as well as any other; see
    /// `late::Gate`.
    pub until: Option<f32>,
    pub bundles: Bundles,
}

impl Steps {
    /// Where light is kept that has come so far: first what has always been there,
    /// then one place for every step, and one for what comes later than all of them.
    pub fn place(&self, way: f32) -> usize {
        if way == ALWAYS { 0 } else { 1 + self.ends.partition_point(|end| *end < way) }
    }

    /// Where such light is kept if it has no edge.
    fn bundle(&self, place: usize) -> usize {
        match place {
            0 => 0,
            _ if place > self.ends.len() => self.bundles.count() + 1,
            _ => 1 + self.bundles.of(place - 1).0,
        }
    }
}

/// How steps are put together for light that has no edge. It changes slowly, and if
/// there is no room for every step, some of them share theirs: light that has come
/// during these is told as if it had come evenly.
#[derive(Copy, Clone, Debug)]
pub struct Bundles {
    steps: usize,
    /// So many in one, a power of two: then their shares add up without an error.
    each: usize,
}

impl Bundles {
    pub fn new(steps: usize, each: usize) -> Bundles {
        assert!(each.is_power_of_two());
        Bundles { steps, each }
    }

    /// Steps that have a place of their own: what comes before the first picture is no
    /// even stream, and the others have to fill bundles.
    fn single(&self) -> usize {
        self.steps.min(1 + (self.steps.max(1) - 1) % self.each)
    }

    /// Steps in one of them.
    pub fn each(&self) -> usize {
        self.each
    }

    pub fn count(&self) -> usize {
        self.single() + (self.steps - self.single()) / self.each
    }

    /// In which of them step `k` is, and the share of it that comes during that step.
    pub fn of(&self, k: usize) -> (usize, f64) {
        match k.checked_sub(self.single()) {
            None => (k, 1.0),
            Some(k) => (self.single() + k / self.each, 1.0 / self.each as f64),
        }
    }

    /// Places for such light: one for every bundle, one for what has always been
    /// there and one for what comes later.
    pub fn places(&self) -> usize {
        self.count() + 2
    }
}

/// Light that an edge may run through.
#[derive(Copy, Clone)]
pub struct Edge {
    pub place: u32,
    pub pixel: u16,
    /// `Part` to which it belongs.
    pub part: u8,
    pub light: V3,
}

/// What has come to the pixels of a tile.
pub struct Come {
    /// What is seen of lamps themselves, as `Part::Air`; and what comes from them to
    /// the first rough surface, straight or by way of glass and mirrors that beams
    /// have been sent through. Place after place of `Steps`. From outside only what
    /// is seen itself and what glass gathers of the sun: daylight comes from all
    /// sides and is noisy. So is what a path comes upon only later.
    pub edges: Vec<Edge>,
    /// How far that from surfaces may be off by chance: the variance of its mean, added
    /// up over colours.
    pub var: [Vec<f32>; LIT],
    /// Before that place nothing can come to the surfaces that a pixel shows: no way is
    /// shorter than the straight one from a lamp. Zero where nobody asked for that.
    pub first: Vec<u32>,
    /// Whether there is other light, by its kind.
    pub rest: [bool; KINDS],
}

/// Pixels of a tile while light comes.
struct Pool {
    edges: Vec<Edge>,
    squares: [Vec<f32>; LIT],
    rest: [Vec<V3>; KINDS],
    asked: Vec<f32>,
    found: Vec<f32>,
    weight: Vec<f32>,
    count: Vec<u32>,
}

impl Pool {
    fn new(pixels: usize) -> Pool {
        let far = || vec![f32::INFINITY; pixels];
        Pool {
            edges: vec![],
            squares: from_fn(|_| vec![0.0; pixels]),
            rest: [const { vec![] }; KINDS],
            asked: far(),
            found: far(),
            weight: vec![0.0; pixels],
            count: vec![0; pixels],
        }
    }

    fn add(&mut self, p: &Paths, steps: &Steps, pixels: usize) {
        for i in 0..p.own {
            self.weight[p.pixel[i] as usize] += p.weight[i];
            self.count[p.pixel[i] as usize] += 1;
        }
        let Some(log) = &p.log else { return };
        for (asked, pixel) in log.asked.iter().zip(&p.pixel) {
            let least = &mut self.asked[*pixel as usize];
            *least = least.min(*asked);
        }
        let mut lit = vec![[V3::ZERO; LIT]; p.own];
        for f in &log.finds {
            let i = p.of[f.path as usize] as usize;
            // The paths of a pixel share out the time that the shutter is open.
            let when = (unit(p.seed[i]) + p.index[i] as f32 * 0.618_034).fract() - 0.5;
            let (place, pixel) = (steps.place(f.way + when * steps.open), p.pixel[i] as usize);
            if f.way != ALWAYS && f.light[Part::Air as usize] == V3::ZERO {
                self.found[pixel] = self.found[pixel].min(f.way);
            }
            for (part, light) in f.light.into_iter().enumerate().filter(|(_, l)| *l != V3::ZERO) {
                if f.edge {
                    self.edges.push(Edge { place: place as u32, pixel: pixel as u16, part: part as u8, light });
                    part.checked_sub(1).into_iter().for_each(|k| lit[i][k] += light);
                    continue;
                }
                let rest = &mut self.rest[part];
                if rest.is_empty() {
                    rest.resize(steps.bundles.places() * pixels, V3::ZERO);
                }
                rest[steps.bundle(place) * pixels + pixel] += light;
            }
        }
        for (lit, pixel) in lit.iter().zip(&p.pixel) {
            self.squares.iter_mut().zip(lit).for_each(|(s, light)| s[*pixel as usize] += light.len2());
        }
    }

    /// Means in place of the sums, those of light without an edge as `packed` numbers,
    /// which go to where zeros are, place after place.
    fn finish(self, steps: &Steps, to: [&mut [u32]; KINDS]) -> Come {
        let Pool { mut edges, squares, rest, asked, found, weight, count } = self;
        let share: Vec<f32> = weight.iter().map(|w| if *w > 0.0 { 1.0 / w } else { 0.0 }).collect();
        let which = |e: &Edge| (e.place, e.pixel, e.part);
        edges.sort_by_key(which);
        let same = edges.chunk_by(|a, b| which(a) == which(b));
        let edges: Vec<Edge> = same.map(|s| Edge { light: s.iter().fold(V3::ZERO, |s, e| s + e.light) * share[s[0].pixel as usize], ..s[0] }).collect();
        let mut means: [Vec<V3>; LIT] = from_fn(|_| vec![V3::ZERO; share.len()]);
        for e in &edges {
            (e.part as usize).checked_sub(1).into_iter().for_each(|k| means[k][e.pixel as usize] += e.light);
        }
        let var = from_fn(|k| {
            let of = |px: usize| spread(squares[k][px] * (count[px] as f32 * share[px]).powi(2), means[k][px].len2(), count[px] as f32);
            (0..share.len()).map(|px| if count[px] > 0 { of(px) } else { 0.0 }).collect()
        });
        let first = asked.iter().zip(&found).map(|(asked, found)| if asked.is_finite() { steps.place(asked.min(*found) - 0.5 * steps.open) as u32 } else { 0 });
        for (to, light) in to.into_iter().zip(&rest) {
            for ((to, light), share) in to.iter_mut().zip(light).zip(share.iter().cycle()).filter(|((_, l), _)| **l != V3::ZERO) {
                *to = packed(*light * *share);
            }
        }
        Come { edges, var, first: first.collect(), rest: rest.map(|v| !v.is_empty()) }
    }
}

/// Send paths into the rectangle `[x, y, w, h]` for a picture that is to be told
/// in `steps`; `spp` of them for every pixel. They are added `to` its record like
/// any others. There is room for `rest` by kind, place and pixel, all of it zeros.
pub fn late_tile(r: &Prepared, set: &Settings, steps: &Steps, rect: [usize; 4], rest: [&mut [u32]; KINDS], to: &mut Record) -> Come {
    let pixels = rect[2] * rect[3];
    let until = steps.until.map_or(0.0, |end| end + steps.open);
    let mut tracer = Tracer { until: Some(until), ..Tracer::new(r, set, Errand::Picture) };
    let mut pool = Pool::new(pixels);
    by_batches(rect, |_, _| (0, set.spp), |spans| {
        let p = tracer.batch(spans);
        pool.add(&p, steps, pixels);
        to.add(&p, set.w, true);
    });
    pool.finish(steps, rest)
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
        assert_eq!(unpacked(packed(v3(511.7, 0.0, 2.0))), v3(512.0, 0.0, 2.0));
    }

    #[test]
    fn light_is_told_in_the_step_it_comes_in() {
        let of = |each: usize| Steps { ends: vec![10.0, 20.0, 30.0, 40.0], open: 0.0, until: None, bundles: Bundles::new(4, each) };
        let ways = [ALWAYS, 0.0, 10.0, 10.1, 30.0, 30.1, 40.1];
        assert_eq!(ways.map(|way| of(1).place(way)), [0, 1, 1, 2, 3, 4, 5]);
        assert_eq!(ways.map(|way| of(1).bundle(of(1).place(way))), [0, 1, 1, 2, 3, 4, 5]);
        // One by itself, one that is left over, and two together.
        assert_eq!(ways.map(|way| of(2).bundle(of(2).place(way))), [0, 1, 1, 2, 3, 3, 4]);
        assert_eq!([1, 2].map(|each| of(each).bundles.places()), [6, 5]);
    }

    /// Together the steps bring all that is in a bundle, however many are in one.
    #[test]
    fn bundles_hold_all_steps() {
        for (steps, each) in (1..40).flat_map(|n| [1, 2, 4, 8].map(|each| (n, each))) {
            let b = Bundles::new(steps, each);
            let mut held = vec![0.0; b.count()];
            (0..steps).map(|k| b.of(k)).for_each(|(at, share)| held[at] += share);
            assert!(held.iter().all(|h| *h == 1.0) && b.of(0) == (0, 1.0), "{steps} by {each}: {held:?}");
        }
    }
}
