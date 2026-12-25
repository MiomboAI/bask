//! Paths that end early because `Bounced` knows what they would go on to look
//! for, and the paths that find out what it has to know.

use super::scatter::{Packet, NARROW, SCATTERED};
use super::{Errand, Paths, Span, Tracer, NOWHERE};
use crate::bounced::Asked;
use crate::frame::{Part, Settings};
use crate::media::offset;
use crate::prepare::Prepared;
use em_base::sampler::evenly;
use em_base::{Fx8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;
use std::ops::Range;

/// Bodies that send on less than this share of the light need not ask for it.
const BLACK: f32 = 0.01;
/// Stands for whatever item a path has met first, where nobody asks.
const THERE: u32 = NOWHERE - 1;

/// A path that sets out to light a place `p` on a surface with normal `n`, at
/// shutter time `s`.
pub(crate) struct Start {
    pub p: V3,
    pub n: V3,
    pub s: f32,
    pub seed: u32,
    pub index: u32,
}

/// What `Bounced` will be asked: some paths go ahead all over the picture and
/// look for the first place where they would. These are the scouts `which`.
pub(crate) fn scout(r: &Prepared, set: &Settings, which: Range<usize>) -> Vec<Asked> {
    // The same ones for every frame.
    let set = Settings { seed: 0xa5c, ..set.clone() };
    let mut tracer = Tracer::new(r, &set, Errand::Scout);
    tracer.batch(&all_over(&set, which));
    tracer.asked
}

/// The paths `which`, spread evenly over the picture.
pub(super) fn all_over(set: &Settings, which: Range<usize>) -> Vec<Span> {
    let span = |i: usize| {
        let [.., x, y] = evenly(set.seed, i as u32);
        let at = |u: f32, n: usize| ((u * n as f32) as usize).min(n - 1);
        Span { pixel: 0, x: at(x, set.w), y: at(y, set.h), first: i as u32, count: 1, half: 0 }
    };
    which.map(span).collect()
}

/// Light that places would send on if they were white and matte, but for what
/// comes to them straight from lamps. Every place has some paths; `None` if
/// none of them could tell.
pub(crate) fn received(r: &Prepared, set: &Settings, places: &[Vec<Start>]) -> Vec<Option<V3>> {
    let mut tracer = Tracer::new(r, set, Errand::Place);
    let starts: Vec<&Start> = places.iter().flatten().collect();
    let mut p = Paths::new(starts.len());
    // They come as if from an eye close above the place, so the surface is
    // looked up and lit like any other. But they are not what the camera
    // sees: things that stay out of the picture are there for them.
    p.item.fill(THERE);
    // Nor do they need to look closely: a sky seen in a puddle would be drawn
    // star by star.
    p.spread.fill(SCATTERED);
    for (i, s) in starts.iter().enumerate() {
        (p.seed[i], p.index[i], p.s[i], p.weight[i]) = (s.seed, s.index, s.s, 1.0);
        p.turn(i, s.p + s.n * (4.0 * offset(s.p)), -s.n);
    }
    tracer.trace(&mut p);
    let mut first = 0;
    let of = |a: &Vec<Start>| {
        let range = first..first + a.len();
        first = range.end;
        let sum = |v: &[V3]| v[range.clone()].iter().fold(V3::ZERO, |s, v| s + *v);
        let (light, albedo) = (sum(&p.light[Part::Body as usize]), sum(&p.body));
        (albedo.luma() > BLACK * a.len() as f32).then(|| light / albedo.max(V3::splat(1e-3 * a.len() as f32)))
    };
    places.iter().map(of).collect()
}

impl Tracer<'_> {
    /// Paths that have been scattered already read what is known of the light
    /// that bodies receive from all around. Those that find it ask the lamps,
    /// and go on only for what the interface reflects: that comes from one
    /// side, and may be much darker or brighter than the rest.
    ///
    /// Not so after a narrow lobe. It would show single places instead of a
    /// mean over many, and what each of them is off by as a spot of light in a
    /// polished floor.
    pub(super) fn settle(&mut self, p: &mut Paths, k: &mut Packet) {
        let scout = self.errand == Errand::Scout;
        if !k.is_opaque() || (self.r.bounced.is_empty() && !scout) {
            return;
        }
        let (body, _) = k.bsdf.albedo();
        let scattered = Fx8::load_at(&p.spread, &k.idx).gt(Fx8::splat(NARROW));
        let ask = k.active & scattered & body.luma().gt(Fx8::splat(BLACK));
        if !ask.any() {
            return;
        }
        let (at, n, foot, u) = (k.at.to_lanes(), k.outward.to_lanes(), k.foot().to_array(), k.between_cells());
        let asked = |l: usize| Asked::new(at[l], n[l], p.s[k.idx[l] as usize], foot[l], u(l));
        if scout {
            self.asked.extend(ask.each().map(asked));
            k.settled = ask;
            return;
        }
        let known: [Option<V3>; LANES] = from_fn(|l| if ask.has(l) { self.r.bounced.at(&asked(l)) } else { None });
        k.settled = Mx8::from_bits((0..LANES).fold(0, |m, l| m | (known[l].is_some() as u32) << l));
        k.known = k.beta * body * V3x8::from_lanes(|l| known[l].unwrap_or(V3::ZERO));
        for l in k.settled.each() {
            p.add(k.idx[l] as usize, k.known.lane(l));
        }
    }
}
