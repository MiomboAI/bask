//! Next-event estimation: light that comes straight from lamps and sky.

use super::scatter::Packet;
use super::shadow::ShadowRay;
use super::{dim, Paths, Tracer, LANES, WORTH};
use crate::lights::{LightSample, Lit};
use crate::matter::Sight;
use crate::media::offset;
use em_base::{Fx8, V3x8, V3};
use em_base::hash::combine;
use std::array::from_fn;

/// Points on lights that are compared for every shadow ray.
const LOOKS: usize = 4;

impl Tracer<'_> {
    /// Each lane looks at a few points on lights, keeps one in proportion to
    /// the light it would send on if nothing were in the way, and asks for a
    /// shadow ray to that one (Talbot et al. 2005).
    pub(super) fn direct(&mut self, p: &Paths, k: &Packet) {
        let mut lit = from_fn::<Option<Lit>, LANES, _>(|_| None);
        let (pos, side) = (k.at.to_lanes(), k.side());
        for l in k.each(k.active & !k.bsdf.is_pure_mirror()) {
            lit[l] = Some(self.r.lights.at(pos[l], side[l]));
        }
        let (pick, mut chance) = k.q.get2(k.base + dim::LIGHT);
        let (u, v) = k.q.get2(k.base + dim::LIGHT_POS);
        let mut kept = from_fn::<Option<LightSample>, LANES, _>(|_| None);
        // What the surface makes of the kept look, for a radiance of one and
        // relative to what the look counted for.
        let (mut body, mut gloss) = (V3x8::zero(), V3x8::zero());
        let mut sum = Fx8::zero();
        for look in 0..LOOKS {
            // The lights in turn, and points on them well apart.
            let turn = |x: Fx8, step: f32| (x + look as f32 * step).fract().to_array();
            let (pick, u, v) = (turn(pick, 1.0 / LOOKS as f32), turn(u, 0.754_877_7), turn(v, 0.569_840_3));
            let mut found = from_fn::<Option<LightSample>, LANES, _>(|l| lit[l].as_ref()?.sample(pick[l], (u[l], v[l])));
            // Lamps that `Glow` has asked already.
            for l in k.each(k.far) {
                found[l] = found[l].take().filter(|s| s.lamp.is_none());
            }
            if found.iter().all(|s| s.is_none()) {
                continue;
            }
            let dir = V3x8::from_lanes(|l| found[l].as_ref().map_or(V3::Y, |s| s.d));
            let radiance = V3x8::from_lanes(|l| found[l].as_ref().map_or(V3::ZERO, |s| s.radiance));
            let pdf = Fx8::from_array(from_fn(|l| found[l].as_ref().map_or(0.0, |s| s.pdf)));
            let e = k.bsdf.eval(dir);
            let share = pdf * (WORTH * WORTH) / ((pdf * WORTH).sq() + e.pdf.sq()).max(Fx8::splat(1e-30));
            let (b, g) = (k.beta * e.diffuse * share, k.beta * e.glossy * share);
            let counts = ((b + g) * radiance).luma();
            sum = sum + counts;
            let keep = counts / sum.max(Fx8::splat(1e-30));
            let take = chance.lt(keep);
            // One random number is enough for all decisions.
            chance = take.select(chance / keep, (chance - keep) / keep.inv());
            let per = counts.max(Fx8::splat(1e-30)).recip();
            (body, gloss) = (V3x8::select(take, b * per, body), V3x8::select(take, g * per, gloss));
            k.each(take).for_each(|l| kept[l] = found[l].take());
        }
        let gain = sum / LOOKS as f32;
        let (body, gloss) = ((body * gain).to_lanes(), (gloss * gain).to_lanes());
        let out = k.outward.to_lanes();
        for (l, s) in kept.iter().enumerate() {
            let (Some(s), Some(lit)) = (s, &lit[l]) else { continue };
            let i = k.idx[l] as usize;
            let radiance = lit.exact(s);
            let o = pos[l] + out[l] * offset(pos[l]).copysign(s.d.dot(out[l]));
            let light = k.parts(p, l, body[l] * radiance, gloss[l] * radiance);
            let sight = Sight::to(s, o, p.s[i], combine(p.seed[i], p.index[i]));
            self.shadows.push(ShadowRay { sight, path: k.idx[l], light });
        }
    }
}
