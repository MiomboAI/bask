//! Next-event estimation: light that comes straight from lamps and sky.

use super::scatter::Packet;
use super::shadow::ShadowRay;
use super::{dim, Paths, Tracer, WORTH};
use crate::lights::Looks;
use crate::matter::Sight;
use crate::media::offsets;
use em_base::hash::combine;
use em_base::{Fx8, V3x8};

/// Points on lights that are compared for every shadow ray.
const LOOKS: usize = 4;

impl Tracer<'_> {
    /// Each lane looks at a few points on lights, keeps one in proportion to
    /// the light it would send on if nothing were in the way, and asks for a
    /// shadow ray to that one (Talbot et al. 2005).
    pub(super) fn direct(&mut self, p: &Paths, k: &Packet) {
        let lanes = k.active & !k.bsdf.is_pure_mirror();
        if !lanes.any() {
            return;
        }
        let lit = self.r.lights.at(k.at, k.side());
        let (pick, mut chance) = k.q.get2(k.base + dim::LIGHT);
        let (u, v) = k.q.get2(k.base + dim::LIGHT_POS);
        let (zero, tiny) = (Fx8::zero(), Fx8::splat(1e-30));
        let mut kept = Looks::none();
        // What the surface makes of the kept look, for a radiance of one and
        // relative to what the look counted for.
        let (mut body, mut gloss) = (V3x8::zero(), V3x8::zero());
        let mut sum = zero;
        for look in 0..LOOKS {
            // The lights in turn, and points on them well apart.
            let turn = |x: Fx8, step: f32| (x + look as f32 * step).fract();
            let found = lit.sample(turn(pick, 1.0 / LOOKS as f32), (turn(u, 0.754_877_7), turn(v, 0.569_840_3)));
            // `Glow` has asked for lamps already where light came from far.
            let seen = lanes & found.pdf.gt(zero) & !(k.far & found.lamp);
            if !seen.any() {
                continue;
            }
            let e = k.bsdf.eval(found.d);
            let share = found.pdf * (WORTH * WORTH) / ((found.pdf * WORTH).sq() + e.pdf.sq()).max(tiny);
            let (b, g) = (k.beta * e.diffuse * share, k.beta * e.glossy * share);
            let counts = seen.select(((b + g) * found.radiance).luma(), zero);
            sum += counts;
            let keep = counts / sum.max(tiny);
            let take = chance.lt(keep);
            // One random number is enough for all decisions.
            chance = take.select(chance / keep, (chance - keep) / keep.inv());
            let per = counts.max(tiny).recip();
            (body, gloss) = (V3x8::select(take, b * per, body), V3x8::select(take, g * per, gloss));
            kept = Looks::select(take, &found, &kept);
        }
        let light = lit.exact(&kept) * (sum / LOOKS as f32);
        let (body, gloss) = ((body * light).to_lanes(), (gloss * light).to_lanes());
        let o = k.at + k.outward * offsets(k.at).copysign(kept.d.dot(k.outward));
        let (o, d, dist, sun) = (o.to_lanes(), kept.d.to_lanes(), kept.dist.to_array(), kept.sun.bits());
        for l in k.each(lanes & sum.gt(zero)) {
            let i = k.idx[l] as usize;
            let sight = Sight::to_light(o[l], d[l], dist[l], sun >> l & 1 == 1, p.s[i], combine(p.seed[i], p.index[i]));
            self.shadows.push(ShadowRay { sight, path: k.idx[l], light: k.parts(p, l, body[l], gloss[l]) });
        }
    }
}
