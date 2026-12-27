//! Next-event estimation: light that comes to a path vertex straight from
//! lamps and sky, or from places that lamps light up.

use super::scatter::Packet;
use super::shadow::ShadowRay;
use super::{dim, Paths, Tracer, LANES, WORTH};
use crate::frame::Part;
use crate::lights::{Lit, Looks};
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
    /// Light that each is expected to send on, added up.
    upto: [Fx8; LOOKS + 1],
    looks: [Looks; LOOKS + 1],
    /// What body and interface make of a radiance of one.
    body: [V3x8; LOOKS + 1],
    gloss: [V3x8; LOOKS + 1],
}

/// The look that each lane has kept, with what it stands for.
struct Kept {
    looks: Looks,
    body: V3x8,
    gloss: V3x8,
    /// Where it begins in the row of looks: no two begin at the same place.
    from: Fx8,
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
        let counts = seen.select(((body.abs() + gloss) * found.radiance).luma() * found.likely, Fx8::zero());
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
    #[inline(always)]
    fn pick(&self, chance: Fx8) -> Kept {
        let (sum, tiny) = (self.sum(), Fx8::splat(1e-30));
        let at = chance * sum;
        let mut kept = Kept { looks: Looks::none(), body: V3x8::zero(), gloss: V3x8::zero(), from: Fx8::zero() };
        let mut from = Fx8::zero();
        for i in 0..self.n {
            let take = at.ge(from) & at.lt(self.upto[i]);
            let per = sum / (self.upto[i] - from).max(tiny);
            kept.looks = Looks::select(take, &self.looks[i], &kept.looks);
            kept.body = V3x8::select(take, self.body[i] * per, kept.body);
            kept.gloss = V3x8::select(take, self.gloss[i] * per, kept.gloss);
            kept.from = take.select(from, kept.from);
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
    /// for a shadow ray to one of them. Where the path meets the scene first it
    /// asks for two, half a row apart: there a shadow ray is a small part of
    /// what the path costs, and shadows with soft edges most of its noise.
    pub(super) fn direct(&mut self, p: &Paths, k: &Packet) {
        let rough = k.active & !k.bsdf.is_pure_mirror();
        let lanes = k.cone.as_ref().map_or(rough, |c| rough | c.lanes);
        if !lanes.any() {
            return;
        }
        let spot = (k.wave + 1 < self.set.bounces && !self.r.spots.is_empty()).then(|| k.q.get2(k.base + dim::SPOT));
        if let Some((u, _)) = spot {
            self.r.spots.ahead(u);
        }
        let lit = self.r.lights.at(k.at, &k.facing);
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
            let left = self.not_asked(k, &found);
            let body = V3x8::select(k.settled & !found.at_lamp(), k.uneven(&found, &e), e.diffuse * left);
            let gloss = V3x8::select(k.shines & found.sun, V3x8::zero(), e.glossy * k.told.select(left, Fx8::one()));
            choice.offer(seen, found, k.beta * body * on_body, k.beta * gloss * share(e.pdf));
        }
        if let Some(u) = spot {
            self.places(k, u, rough, &mut choice);
        }
        let lanes = lanes & choice.sum().gt(zero);
        let (one, mut part) = (choice.pick(chance), Fx8::one());
        let first = lanes & k.first;
        if first.any() {
            let other = choice.pick((chance + 0.5).fract());
            let two = first & !one.from.eq(other.from);
            part = two.select(part * 0.5, part);
            self.ask(p, k, two, &lit, &other, part);
        }
        self.ask(p, k, lanes, &lit, &one, part);
    }

    /// Request shadow rays for what `lanes` have kept, each worth `part` of the
    /// light from lamps.
    fn ask(&mut self, p: &Paths, k: &Packet, lanes: Mx8, lit: &Lit, kept: &Kept, part: Fx8) {
        let (light, looks) = (lit.exact(&kept.looks) * part, &kept.looks);
        // A look may correct what is known, but not turn it around: one that
        // finds what is hardly ever looked for would weigh far too much.
        let most = V3x8::select(k.settled & !looks.at_lamp(), k.known, V3x8::gray(Fx8::splat(f32::INFINITY)));
        let (body, gloss) = ((kept.body * light).max(-most).min(most).to_lanes(), (kept.gloss * light).to_lanes());
        let o = k.at + k.outward * offsets(k.at).copysign(looks.d.dot(k.outward));
        let (o, d, dist) = (o.to_lanes(), looks.d.to_lanes(), looks.dist.to_array());
        // What is asked for in a mirror may be a spark in it.
        let mut shift = [None; LANES];
        if let Some(cone) = &k.cone {
            let sparks = |l: usize| p.part[k.idx[l] as usize] == Part::Air && p.is_bright(k.idx[l] as usize, gloss[l]);
            if (cone.lanes & lanes).each().any(sparks) {
                let all = cone.shift(looks.d, looks.dist, self.set);
                (cone.lanes & lanes).each().filter(|l| sparks(*l)).for_each(|l| shift[l] = Some(all[l]));
            }
        }
        for l in lanes.each() {
            let i = k.idx[l] as usize;
            let sight = Sight::to_light(o[l], d[l], dist[l], looks.goal(l), p.s[i], combine(p.seed[i], p.index[i]));
            self.shadows.push(ShadowRay { sight, path: k.idx[l], light: k.parts(p, l, body[l], gloss[l]), shift: shift[l] });
        }
    }

    /// Look at a place where the light of lamps is known to fall.
    fn places(&self, k: &Packet, u: (Fx8, Fx8), lanes: Mx8, choice: &mut Choice) {
        let blur = self.softened(k.blur, Fx8::one());
        let asked = self.r.spots.ask(k.at, k.outward, lanes, blur, u);
        let seen = lanes & asked.looks.pdf.gt(Fx8::zero());
        if seen.any() {
            let e = k.bsdf.eval(asked.looks.d);
            let on_body = asked.share(k.settled.select(Fx8::zero(), e.pdf));
            let body = V3x8::select(k.settled, k.uneven(&asked.looks, &e), e.diffuse);
            choice.offer(seen, asked.looks, k.beta * body * on_body, k.beta * e.glossy * asked.share(e.pdf));
        }
    }

    /// Share that is left of what a surface sends on of looks at lights: the
    /// vertex before may have asked this place already.
    #[inline(always)]
    fn not_asked(&self, k: &Packet, found: &Looks) -> Fx8 {
        if self.r.spots.is_empty() {
            return Fx8::one();
        }
        let met = k.found / found.d.dot(k.outward).abs().max(Fx8::splat(1e-6));
        self.r.spots.left(found.lamp, k.at, found.d, found.matte, met)
    }
}
