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

/// Points on lights that are compared for every shadow ray.
const LOOKS: usize = 4;

/// Of several looks each lane keeps one, in proportion to the light it would
/// send on if nothing were in the way (Talbot et al. 2005).
struct Choice {
    chance: Fx8,
    /// Light of all looks so far.
    sum: Fx8,
    kept: Looks,
    /// What body and interface make of the kept look, for a radiance of one
    /// and relative to what the look counted for.
    body: V3x8,
    gloss: V3x8,
}

impl Choice {
    /// Weigh another look of the lanes `seen`; `body` and `gloss` are what the
    /// surface makes of a radiance of one.
    #[inline(always)]
    fn offer(&mut self, seen: Mx8, found: &Looks, body: V3x8, gloss: V3x8) {
        let (zero, tiny) = (Fx8::zero(), Fx8::splat(1e-30));
        let counts = seen.select(((body.abs() + gloss) * found.radiance).luma(), zero);
        self.sum += counts;
        let keep = counts / self.sum.max(tiny);
        let take = self.chance.lt(keep);
        // One random number is enough for all decisions.
        self.chance = take.select(self.chance / keep, (self.chance - keep) / keep.inv());
        let per = counts.max(tiny).recip();
        self.body = V3x8::select(take, body * per, self.body);
        self.gloss = V3x8::select(take, gloss * per, self.gloss);
        self.kept = Looks::select(take, found, &self.kept);
    }
}

impl Tracer<'_> {
    /// Each lane looks at a few points on lights and at a lit place, and asks
    /// for a shadow ray to one of them.
    pub(super) fn direct(&mut self, p: &Paths, k: &Packet) {
        let lanes = k.active & !k.bsdf.is_pure_mirror();
        if !lanes.any() {
            return;
        }
        let lit = self.r.lights.at(k.at, k.side());
        let (pick, chance) = k.q.get2(k.base + dim::LIGHT);
        let (u, v) = k.q.get2(k.base + dim::LIGHT_POS);
        let (zero, tiny) = (Fx8::zero(), Fx8::splat(1e-30));
        let mut choice = Choice { chance, sum: zero, kept: Looks::none(), body: V3x8::zero(), gloss: V3x8::zero() };
        for look in 0..LOOKS {
            // The lights in turn, and points on them well apart.
            let turn = |x: Fx8, step: f32| (x + look as f32 * step).fract();
            let found = lit.sample(turn(pick, 1.0 / LOOKS as f32), (turn(u, 0.754_877_7), turn(v, 0.569_840_3)));
            // `Glow` has asked for lamps already where light came from far.
            let seen = lanes & found.pdf.gt(zero) & !(k.far & found.at_lamp());
            if !seen.any() {
                continue;
            }
            let e = k.bsdf.eval(found.d);
            let share = found.pdf * (WORTH * WORTH / LOOKS as f32) / ((found.pdf * WORTH).sq() + e.pdf.sq()).max(tiny);
            let body = self.not_asked(k, &found, e.diffuse);
            choice.offer(seen, &found, k.beta * body * share, k.beta * e.glossy * share);
        }
        if k.wave + 1 < self.set.bounces && !self.r.spots.is_empty() {
            self.places(k, lanes, &mut choice);
        }
        let Choice { sum, kept, body, gloss, .. } = choice;
        let light = lit.exact(&kept) * sum;
        let (body, gloss) = ((body * light).to_lanes(), (gloss * light).to_lanes());
        let o = k.at + k.outward * offsets(k.at).copysign(kept.d.dot(k.outward));
        let (o, d, dist, sun) = (o.to_lanes(), kept.d.to_lanes(), kept.dist.to_array(), kept.sun.bits());
        for l in k.each(lanes & sum.gt(zero)) {
            let i = k.idx[l] as usize;
            let sight = Sight::to_light(o[l], d[l], dist[l], sun >> l & 1 == 1, p.s[i], combine(p.seed[i], p.index[i]));
            self.shadows.push(ShadowRay { sight, path: k.idx[l], light: k.parts(p, l, body[l], gloss[l]) });
        }
    }

    /// Look at a place where the light of lamps is known to fall.
    fn places(&self, k: &Packet, lanes: Mx8, choice: &mut Choice) {
        let asked = self.r.spots.ask(k.at, k.outward, lanes, k.q.get2(k.base + dim::SPOT));
        let seen = lanes & asked.looks.pdf.gt(Fx8::zero());
        if seen.any() {
            let e = k.bsdf.eval(asked.looks.d);
            let share = asked.share(e.pdf);
            choice.offer(seen, &asked.looks, k.beta * e.diffuse * share, k.beta * e.glossy * share);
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
