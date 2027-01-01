//! Paths that end early because `Bounced` or `Blurred` knows what they would
//! go on to look for, and the paths that find out what these have to know.

use super::cone::Beside;
use super::late::ALWAYS;
use super::scatter::{Packet, NARROW, SCATTERED, WORTHWHILE};
use super::surface::is_opaque;
use super::{dim, Errand, Paths, Span, Store, Tracer, NOWHERE};
use crate::frame::{Part, Settings};
use crate::lights::Sees;
use crate::media::offset;
use crate::places::{Asked, Received};
use crate::prepare::Prepared;
use crate::{blurred, bounced, outlook};
use em_base::sampler::evenly;
use em_base::{Fx8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;
use std::ops::Range;

/// Lobes at least this wide show no more of what is around when they are out of
/// focus than places know.
const ROUGH: f32 = 0.1;
/// Paths that go on for the sake of a dim interface, at least.
const FEW: f32 = 0.05;
/// Angular fan per pixel below which a curved surface spans many pixels (a
/// water surface or glass vessel rather than a small dew bead or drop).
const BROAD: f32 = 0.05;
/// Stands for whatever item a path has met first, where nobody asks.
const THERE: u32 = NOWHERE - 1;

/// What a store will be asked: some paths go ahead all over the picture and
/// look for the first place where they would. These are the scouts `which`.
pub(crate) fn scout(r: &Prepared, set: &Settings, store: Store, which: Range<usize>) -> Vec<Asked> {
    // The same ones for every frame.
    let set = Settings { seed: 0xa5c, ..set.clone() };
    let mut tracer = Tracer::new(r, &set, Errand::Scout(store));
    let mut p = Paths::new(which.len());
    tracer.start(&mut p, &all_over(&set, which));
    // Far from each other, they have no use for company.
    tracer.trace(&mut p);
    tracer.asked
}

/// The paths `which`, spread evenly over the picture.
pub(super) fn all_over(set: &Settings, which: Range<usize>) -> Vec<Span> {
    let span = |i: usize| {
        let [.., x, y] = evenly(set.seed, i as u32);
        let at = |u: f32, n: usize| ((u * n as f32) as usize).min(n - 1);
        Span { pixel: 0, x: at(x, set.w), y: at(y, set.h), first: i as u32, count: 1 }
    };
    which.map(span).collect()
}

/// What places send on when they are lit by so many paths each.
pub(crate) fn received(r: &Prepared, set: &Settings, errand: Errand, places: &[(&[Asked], usize)]) -> Vec<Received> {
    let mut tracer = Tracer::new(r, set, errand);
    let starts = places.iter().flat_map(|&(place, n)| (0..n).map(move |k| (&place[k % place.len()], k)));
    let mut p = Paths::new(places.iter().map(|a| a.1).sum());
    // They come as if from an eye close to the place, so the surface is looked
    // up and lit like any other. But they are not what the camera sees: things
    // that stay out of the picture are there for them.
    p.item.fill(THERE);
    if errand == Errand::Place(Store::Bounced) {
        // Nor do they need to look closely: a sky seen in a puddle would be
        // drawn star by star.
        p.spread.fill(SCATTERED);
    }
    for (i, (a, k)) in starts.enumerate() {
        (p.seed[i], p.index[i], p.s[i], p.weight[i], p.foot[i], p.inside[i]) = (a.cell.key() as u32, k as u32, a.s, 1.0, a.foot, a.inside);
        p.turn(i, a.p - a.d * (4.0 * offset(a.p) / a.d.dot(a.n).abs().max(0.05)), a.d);
    }
    tracer.trace(&mut p);
    let mut first = 0;
    let of = |&(_, n): &(&[Asked], usize)| {
        let range = first..first + n;
        first = range.end;
        let paths = n as f32;
        let mean = |v: &[V3]| v[range.clone()].iter().fold(V3::ZERO, |s, v| s + *v) / paths;
        let albedo = [mean(&p.body), mean(&p.gloss)].map(|a| a.max(V3::splat(1e-3)));
        let light = [Part::Body, Part::Gloss].map(|k| &p.light[k as usize][range.clone()]);
        // A path that has lost its way takes no other with it.
        let sound = |l: &V3| if l.is_finite() { *l } else { V3::ZERO };
        let light: [Vec<V3>; 2] = from_fn(|k| light[k].iter().map(|l| sound(l) / albedo[k]).collect());
        let all = from_fn(|k| light[k].iter().fold(V3::ZERO, |s, l| s + *l) / paths);
        Received {
            light: all,
            paths,
            peak: from_fn(|k| light[k].iter().fold(V3::ZERO, |a, b| if b.luma() > a.luma() { *b } else { a }) / paths),
            var: from_fn(|k| light[k].iter().map(|l| (*l - all[k]).luma().powi(2)).sum::<f32>() / paths),
            body: mean(&p.body).luma(),
        }
    };
    places.iter().map(of).collect()
}

impl Tracer<'_> {
    /// Surfaces that ask for light look up which lights can be seen from there.
    pub(super) fn see(&mut self, p: &Paths, k: &mut Packet) {
        let scout = self.errand == Errand::Scout(Store::Outlook);
        let ask = k.active & !k.bsdf.is_pure_mirror();
        if !(scout || !self.r.outlook.is_empty()) || !ask.any() {
            return;
        }
        let (at, side, foot, u) = (k.at.to_lanes(), k.side().to_lanes(), k.foot().to_array(), k.between_cells());
        let place = |l: usize| outlook::place(at[l], side[l], self.r.view.width(at[l]), foot[l], u(l));
        if scout {
            let asked = |l: usize| k.asked(p, l, place(l), side[l]);
            self.asked.extend(ask.each().map(asked));
        } else {
            k.sees = from_fn(|l| if ask.has(l) { self.r.outlook.at(place(l)) } else { Sees::ALL });
        }
    }

    /// Paths from the lens that meet something far out of focus read what is
    /// known of its light. They go on only for what a smooth interface mirrors,
    /// and seldom if that is little.
    pub(super) fn end_in_blur(&mut self, p: &mut Paths, k: &mut Packet) {
        let scout = self.errand == Errand::Scout(Store::Blurred);
        if !(scout || self.errand == Errand::Picture && !self.r.blurred.is_empty()) {
            return;
        }
        let (disc, pixel) = self.patch(p, &k.idx, k.at);
        // Through a large in-focus curved mesh (such as water or a glass vessel)
        // looking at an in-focus surface, per-triangle curvature jumps would
        // switch the blur cache on and off across straight triangle edges.
        // Keep the store wherever the curved thing is small in the picture
        // (such as a dew bead) or either it or the place behind is out of focus.
        let seam = |i: usize| {
            p.beside[i] == Beside::Curved
                && p.fan[i] < BROAD
                && p.pane[i].disc < blurred::LEAST
                && self.r.view.disc(p.pane[i].d, p.depth[i], p.depth[i]) < blurred::LEAST
        };
        let smooth = Mx8::from_bits((0..LANES).fold(0, |m, l| m | (!seam(k.idx[l] as usize) as u32) << l));
        let ask = k.first & smooth & disc.gt(pixel * (2.0 * blurred::LEAST));
        let (at, n, disc, u) = (k.at.to_lanes(), k.outward.to_lanes(), disc.to_array(), k.between_cells());
        let place = |l: usize| blurred::place(at[l], n[l], self.r.matter.material(k.item(l), 0), p.inside[k.idx[l] as usize], disc[l], u(l));
        if scout {
            let asked = |l: usize| k.asked(p, l, place(l), n[l]);
            self.asked.extend(ask.each().map(asked));
            k.active = k.active & !k.first;
            return;
        }
        let known: [Option<[V3; 2]>; LANES] = from_fn(|l| if ask.has(l) { self.r.blurred.at(place(l)) } else { None });
        let ends = Mx8::from_bits((0..LANES).fold(0, |m, l| m | (known[l].is_some() as u32) << l));
        if !ends.any() {
            return;
        }
        let (body, gloss) = k.bsdf.albedo();
        let light = |part: usize| V3x8::from_lanes(|l| known[l].map_or(V3::ZERO, |k| k[part]));
        let rough = k.bsdf.is_rough(ROUGH);
        let (body_light, gloss_light) = ((k.beta * body * light(0)).to_lanes(), (k.beta * gloss * light(1)).to_lanes());
        for l in ends.each() {
            let i = k.idx[l] as usize;
            p.light[Part::Body as usize][i] += body_light[l];
            if rough.has(l) {
                p.light[Part::Gloss as usize][i] += gloss_light[l];
            }
        }
        k.bsdf.strip(ends);
        let worth = gloss.max_comp() / ((body + gloss).max_comp() * WORTHWHILE).max(Fx8::splat(1e-6));
        let keep = ends.select(worth.clamp(FEW, 1.0), Fx8::one());
        let on = k.q.get2(k.base + dim::ROULETTE).1.lt(keep) & !(ends & rough);
        (k.active, k.beta) = (k.active & on, k.beta / keep);
    }

    /// Paths that have been scattered already read what is known of the light
    /// that bodies receive from all around. Those that find it ask the lamps,
    /// and go on only for what the interface reflects: that comes from one
    /// side, and may be much darker or brighter than the rest.
    ///
    /// Not so after a narrow lobe. It would show single places instead of a
    /// mean over many, and what each of them is off by as a spot of light in a
    /// polished floor.
    pub(super) fn settle(&mut self, p: &mut Paths, k: &mut Packet) {
        let scout = self.errand == Errand::Scout(Store::Bounced);
        if !is_opaque(k.m) || (self.r.bounced.is_empty() && !scout) {
            return;
        }
        let (body, _) = k.bsdf.albedo();
        let scattered = Fx8::load_at(&p.spread, &k.idx).gt(Fx8::splat(NARROW));
        let ask = k.active & scattered & body.luma().gt(Fx8::splat(bounced::BLACK));
        if !ask.any() {
            return;
        }
        let (at, n, foot, u) = (k.at.to_lanes(), k.outward.to_lanes(), k.foot().to_array(), k.between_cells());
        let place = |l: usize| bounced::place(at[l], n[l], p.inside[k.idx[l] as usize], foot[l], u(l));
        if scout {
            let asked = |l: usize| Asked { d: -n[l], ..k.asked(p, l, place(l), n[l]) };
            self.asked.extend(ask.each().map(asked));
            k.settled = ask;
            return;
        }
        let known: [Option<V3>; LANES] = from_fn(|l| if ask.has(l) { self.r.bounced.at(place(l)) } else { None });
        k.settled = Mx8::from_bits((0..LANES).fold(0, |m, l| m | (known[l].is_some() as u32) << l));
        k.known = k.beta * body * V3x8::from_lanes(|l| known[l].unwrap_or(V3::ZERO));
        for l in k.settled.each() {
            // Nobody knows how old that is: who asks has no such stores.
            p.add(k.idx[l] as usize, k.known.lane(l), ALWAYS);
        }
    }
}
