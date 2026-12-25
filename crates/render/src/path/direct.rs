//! Next-event estimation: light that comes to a path vertex straight from
//! lamps and sky, or from places that lamps light up.

use super::scatter::Packet;
use super::shadow::ShadowRay;
use super::{dim, Paths, Tracer, WORTH};
use crate::lights::Looks;
use crate::matter::Sight;
use crate::media::offsets;
use em_base::hash::combine;
use em_base::{Fx8, Mx8, V3x8};
use em_shade::Eval;
use std::f32::consts::FRAC_1_PI;

/// Points on lights that are compared for every shadow ray.
const LOOKS: usize = 4;

/// Looks to choose from.
struct Choice {
    n: usize,
    /// Light that each would send on if nothing were in the way, added up.
    upto: [Fx8; LOOKS + 1],
    looks: [Looks; LOOKS + 1],
    /// What body and interface make of a radiance of one.
    body: [V3x8; LOOKS + 1],
    gloss: [V3x8; LOOKS + 1],
}

impl Choice {
    #[inline(always)]
    fn new() -> Choice {
        let dark = [V3x8::zero(); LOOKS + 1];
        Choice { n: 0, upto: [Fx8::zero(); LOOKS + 1], looks: [Looks::none(); LOOKS + 1], body: dark, gloss: dark }
    }

    /// Weigh another look of the lanes `seen`.
    #[inline(always)]
    fn offer(&mut self, seen: Mx8, found: Looks, body: V3x8, gloss: V3x8) {
        let counts = seen.select(((body.abs() + gloss) * found.radiance).luma(), Fx8::zero());
        self.upto[self.n] = self.sum() + counts;
        (self.looks[self.n], self.body[self.n], self.gloss[self.n]) = (found, body, gloss);
        self.n += 1;
    }

    fn sum(&self) -> Fx8 {
        if self.n > 0 { self.upto[self.n - 1] } else { Fx8::zero() }
    }

    /// Each lane keeps one look, in proportion to its light (Talbot et al.
    /// 2005). In a row, not one against the other as they come: so numbers
    /// `chance` that are spread evenly spread the looks evenly over a lamp.
    /// Also what body and interface make of it, for all of them.
    #[inline(always)]
    fn pick(&self, chance: Fx8) -> (Looks, V3x8, V3x8) {
        let (sum, tiny) = (self.sum(), Fx8::splat(1e-30));
        let at = chance * sum;
        let mut kept = (Looks::none(), V3x8::zero(), V3x8::zero());
        let mut from = Fx8::zero();
        for i in 0..self.n {
            let take = at.ge(from) & at.lt(self.upto[i]);
            let per = sum / (self.upto[i] - from).max(tiny);
            kept.0 = Looks::select(take, &self.looks[i], &kept.0);
            kept.1 = V3x8::select(take, self.body[i] * per, kept.1);
            kept.2 = V3x8::select(take, self.gloss[i] * per, kept.2);
            from = self.upto[i];
        }
        kept
    }
}

impl Packet<'_> {
    /// What the body sends on of a look, less what it would if it sent all light
    /// on alike. Paths that settle know only how much light there is, not where
    /// it comes from; but rough bodies send more of it back there.
    #[inline(always)]
    fn uneven(&self, found: &Looks, e: &Eval) -> V3x8 {
        e.diffuse - self.bsdf.albedo().0 * (found.d.dot(self.bsdf.normal()).max(Fx8::zero()) * FRAC_1_PI)
    }
}

impl Tracer<'_> {
    /// Each lane looks at a few points on lights and at a lit place, and asks
    /// for a shadow ray to one of them.
    pub(super) fn direct(&mut self, p: &Paths, k: &Packet) {
        let rough = k.active & !k.bsdf.is_pure_mirror();
        let lanes = k.cone.as_ref().map_or(rough, |c| rough | c.lanes);
        if !lanes.any() {
            return;
        }
        let lit = self.r.lights.at(k.at, k.side());
        // Every path has a lamp and a place on it of its own, spread as evenly
        // as can be. The look that finds it is the one to be kept if all send
        // the same; the others go to the other quarters, of the lamps as well
        // as of each lamp.
        let (u, v, lamp) = k.q.get3(k.base + dim::LIGHT);
        let (right, up) = ((u * 2.0).floor(), (v * 2.0).floor());
        let own = right + up * 2.0;
        let chance = (own + k.q.get1(k.base + dim::LOOK)) * (1.0 / LOOKS as f32);
        let (zero, tiny) = (Fx8::zero(), Fx8::splat(1e-30));
        let mut choice = Choice::new();
        for look in 0..LOOKS {
            let place = (u + (-right + (look & 1) as f32) * 0.5, v + (-up + (look >> 1) as f32) * 0.5);
            let turn = (-own + (LOOKS + look) as f32) * (1.0 / LOOKS as f32);
            let found = lit.sample((lamp + turn).fract(), place);
            // `Glow` has asked for lamps already where light came from far.
            let seen = lanes & found.pdf.gt(zero) & !(k.far & found.at_lamp());
            if !seen.any() {
                continue;
            }
            let mut e = k.bsdf.eval(found.d);
            if let Some(cone) = &k.cone {
                e.glossy = V3x8::select(cone.lanes, cone.eval(found.d, found.dist), e.glossy);
                e.pdf = cone.lanes.select(cone.density, e.pdf);
            }
            let share = |pdf: Fx8| found.pdf * (WORTH * WORTH / LOOKS as f32) / ((found.pdf * WORTH).sq() + pdf.sq()).max(tiny);
            // From bodies that have settled no path goes on to look for light.
            let on_body = share(k.settled.select(zero, e.pdf));
            let body = V3x8::select(k.settled & !found.at_lamp(), k.uneven(&found, &e), self.not_asked(k, &found, e.diffuse));
            choice.offer(seen, found, k.beta * body * on_body, k.beta * e.glossy * share(e.pdf));
        }
        if k.wave + 1 < self.set.bounces && !self.r.spots.is_empty() {
            self.places(k, rough, &mut choice);
        }
        let (kept, body, gloss) = choice.pick(chance);
        let light = lit.exact(&kept);
        let (body, gloss) = ((body * light).to_lanes(), (gloss * light).to_lanes());
        let o = k.at + k.outward * offsets(k.at).copysign(kept.d.dot(k.outward));
        let (o, d, dist, place) = (o.to_lanes(), kept.d.to_lanes(), kept.dist.to_array(), kept.at_place());
        for l in (lanes & choice.sum().gt(zero)).each() {
            let i = k.idx[l] as usize;
            let sight = Sight::to_light(o[l], d[l], dist[l], kept.sun.has(l), p.s[i], combine(p.seed[i], p.index[i]));
            let sight = Sight { place: place.has(l), ..sight };
            self.shadows.push(ShadowRay { sight, path: k.idx[l], light: k.parts(p, l, body[l], gloss[l]) });
        }
    }

    /// Look at a place where the light of lamps is known to fall.
    fn places(&self, k: &Packet, lanes: Mx8, choice: &mut Choice) {
        let asked = self.r.spots.ask(k.at, k.outward, lanes, k.q.get2(k.base + dim::SPOT));
        let seen = lanes & asked.looks.pdf.gt(Fx8::zero());
        if seen.any() {
            let e = k.bsdf.eval(asked.looks.d);
            let on_body = asked.share(k.settled.select(Fx8::zero(), e.pdf));
            let body = V3x8::select(k.settled, k.uneven(&asked.looks, &e), e.diffuse);
            choice.offer(seen, asked.looks, k.beta * body * on_body, k.beta * e.glossy * asked.share(e.pdf));
        }
    }

    /// What the body sends on of looks at lights, `all` of it or less: the
    /// vertex before may have asked this place already, and what it has
    /// counted is left out.
    #[inline(always)]
    fn not_asked(&self, k: &Packet, found: &Looks, all: V3x8) -> V3x8 {
        if self.r.spots.is_empty() {
            return all;
        }
        let side = found.d.dot(k.outward);
        let met = k.found / side.abs().max(Fx8::splat(1e-6));
        let left = self.r.spots.left(found.lamp, k.at, found.d, found.pdf, met);
        all - k.assumed(side) * left.inv()
    }
}
