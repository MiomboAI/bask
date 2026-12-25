//! Scattering at a surface, eight paths at a time: emission, cut-outs, light
//! through the body, direct light, and the next direction.

use super::shadow::ShadowRay;
use super::surface::{with, Lane, Slots};
use super::{dim, Class, Paths, Tracer, CAMERA_DIMS, LANES, NOWHERE, WAVE_DIMS};
use crate::lights::LightSample;
use crate::media::{self, offset};
use em_base::hash::{combine, Rng};
use em_base::sampler::Sampler8;
use em_base::{Fx8, Mx8, V3x8, V3};
use em_geo::Ray;
use em_scene::{Material, Slot};
use em_shade::{Bsdf, Surface};
use std::array::from_fn;

/// Eight paths at surfaces of one material. Spare lanes repeat the last path
/// and are masked out.
struct Packet<'l> {
    m: &'l Material,
    lanes: &'l [Lane],
    idx: [u32; LANES],
    active: Mx8,
    wave: u32,
    q: Sampler8,
    /// First sampling dimension of this wave.
    base: u32,
    beta: V3x8,
    bsdf: Bsdf,
    /// Where light leaves the surface and the side it leaves on; differs from
    /// the hit after a walk through the body.
    at: V3x8,
    outward: V3x8,
    /// Lanes whose light went through the body.
    sub: Mx8,
    /// Lanes that have not met a rough surface before.
    first: [bool; LANES],
}

impl Packet<'_> {
    fn lane(&self, l: usize) -> &Lane {
        &self.lanes[l.min(self.lanes.len() - 1)]
    }
    /// Indices of the lanes set in `m`.
    fn each(&self, m: Mx8) -> impl Iterator<Item = usize> {
        let bits = m.bits();
        (0..self.lanes.len()).filter(move |l| bits >> l & 1 == 1)
    }
}

impl Tracer<'_> {
    /// Scatter one packet; surviving paths are queued in `next`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn scatter(&mut self, p: &mut Paths, m: &Material, lanes: &[Lane], slots: &Slots, g: usize, wave: u32, next: &mut Vec<u32>) {
        let lane = |l: usize| &lanes[l.min(lanes.len() - 1)];
        let idx: [u32; LANES] = from_fn(|l| lane(l).path);
        let q = p.sampler(&idx);
        let base = CAMERA_DIMS + wave * WAVE_DIMS;
        let slot = |s: Slot| slots[s as usize][g];
        let vec3 = |s: Slot| V3x8::new(slots[s as usize][g], slots[s as usize + 1][g], slots[s as usize + 2][g]);
        let beta = V3x8::from_lanes(|l| p.beta[idx[l] as usize]);

        // Cut-outs: the ray carries on as if nothing were there.
        let mut active = Mx8::first(lanes.len());
        if m.drives(Slot::Opacity) {
            let solid = q.get2(base + dim::CUT).0.lt(slot(Slot::Opacity));
            let gone = (active & !solid).bits();
            for l in (0..lanes.len()).filter(|l| gone >> l & 1 == 1) {
                let i = idx[l] as usize;
                p.o[i] = lane(l).pw + p.d[i] * offset(lane(l).pw);
                next.push(idx[l]);
            }
            active = active & solid;
            if !active.any() {
                return;
            }
        }
        if m.emits() {
            let e = (beta * vec3(Slot::EmitR)).to_lanes();
            for l in (0..lanes.len()).filter(|l| active.bits() >> l & 1 == 1) {
                p.add(idx[l] as usize, e[l]);
            }
        }

        let surf = Surface {
            color: vec3(Slot::ColorR),
            rough: slot(Slot::Rough),
            metal: slot(Slot::Metal),
            spec: slot(Slot::Spec),
            ior: Fx8::splat(m.ior),
            aniso: slot(Slot::Aniso),
            coat: slot(Slot::Coat),
            coat_rough: slot(Slot::CoatRough),
            sheen: slot(Slot::Sheen),
            clear: slot(Slot::Clear),
            through: slot(Slot::Through),
            film: slot(Slot::Film),
            thin: Mx8::splat(m.thin),
        };
        let wo = -V3x8::from_lanes(|l| p.d[idx[l] as usize]);
        let n = V3x8::from_lanes(|l| lane(l).n);
        let eta = Fx8::from_array(from_fn(|l| lane(l).eta));
        let mut k = Packet {
            m,
            lanes,
            idx,
            active,
            wave,
            q,
            base,
            beta,
            bsdf: Bsdf::new(&surf, n, V3x8::from_lanes(|l| lane(l).t), wo, eta),
            at: V3x8::from_lanes(|l| lane(l).pw),
            outward: V3x8::from_lanes(|l| lane(l).ng),
            sub: Mx8::splat(false),
            first: from_fn(|l| l < lanes.len() && p.class[idx[l] as usize] == Class::Undecided),
        };
        let body = k.bsdf.body();
        if m.drives(Slot::Sss) {
            self.through_body(p, &mut k, &surf, n, slot(Slot::Sss).saturate());
        }

        // First rough surface: record what the denoiser should respect.
        let feature = (k.beta * V3x8::select(k.sub, surf.color, body)).to_lanes();
        let shown = k.bsdf.normal().to_lanes();
        for l in k.each(k.active & !k.bsdf.is_pure_mirror()) {
            if k.first[l] {
                p.albedo[idx[l] as usize] = feature[l];
                p.normal[idx[l] as usize] = shown[l];
            }
        }

        self.direct(p, &k);
        if wave + 1 < self.set.bounces {
            self.onward(p, &k, next);
        }
    }

    /// Part of the diffuse light travels through the body first: pick lanes
    /// in proportion and move them to where their light comes out.
    fn through_body(&mut self, p: &Paths, k: &mut Packet, surf: &Surface, n: V3x8, share: Fx8) {
        let prob = k.bsdf.p_body() * share;
        let (_, u) = k.q.get2(k.base + dim::LOBE);
        k.sub = k.active & u.lt(prob);
        let straight = k.beta / prob.inv().max(Fx8::splat(1e-6));
        if k.sub.any() {
            let color = surf.color.to_lanes();
            let (pw, nn) = (k.at.to_lanes(), k.outward.to_lanes());
            let mut gain = [V3::ZERO; LANES];
            let (mut exit_p, mut exit_n) = (pw, nn);
            for l in k.each(k.sub) {
                let i = k.idx[l] as usize;
                let mut rng = Rng::new(combine(p.seed[i] ^ p.index[i].wrapping_mul(0x51f1), 131 + k.wave));
                let out = media::walk(self.r, k.lane(l).item, p.s[i], pw[l], nn[l], color[l], k.m.sss_radius, &mut rng);
                if let Some(e) = out {
                    gain[l] = e.weight;
                    exit_p[l] = e.p;
                    exit_n[l] = e.n;
                }
            }
            // body / color is what the layers above let through.
            let pass = k.bsdf.body() / surf.color.max(V3x8::gray(Fx8::splat(1e-4)));
            let moved = k.beta * pass * V3x8::from_lanes(|l| gain[l]) * (share / prob.max(Fx8::splat(1e-6)));
            k.beta = V3x8::select(k.sub, moved, straight);
            k.at = V3x8::select(k.sub, V3x8::from_lanes(|l| exit_p[l]), k.at);
            let out_n = V3x8::select(k.sub, V3x8::from_lanes(|l| exit_n[l]), n);
            k.outward = V3x8::select(k.sub, out_n, k.outward);
            k.bsdf = Bsdf::select(k.sub, &Bsdf::matte(out_n), &k.bsdf);
        } else {
            k.beta = straight;
        }
        k.bsdf.dim_body(k.sub.select(Fx8::one(), share.inv()));
    }

    /// Next-event estimation: ask one light per lane.
    fn direct(&mut self, p: &Paths, k: &Packet) {
        let pick = k.q.get2(k.base + dim::LIGHT).0.to_array();
        let (lu, lv) = k.q.get2(k.base + dim::LIGHT_POS);
        let (lu, lv) = (lu.to_array(), lv.to_array());
        let pos = k.at.to_lanes();
        let mut light = from_fn::<Option<LightSample>, LANES, _>(|_| None);
        for l in k.each(k.active & !k.bsdf.is_pure_mirror()) {
            light[l] = self.r.lights.sample(pos[l], pick[l], (lu[l], lv[l]));
        }
        if light.iter().all(|l| l.is_none()) {
            return;
        }
        let dir = V3x8::from_lanes(|l| light[l].as_ref().map_or(V3::Y, |s| s.d));
        let e = k.bsdf.eval(dir);
        let pdf = Fx8::from_array(from_fn(|l| light[l].as_ref().map_or(0.0, |s| s.pdf)));
        let weight = pdf / (pdf.sq() + e.pdf.sq()).max(Fx8::splat(1e-30));
        let rad = V3x8::from_lanes(|l| light[l].as_ref().map_or(V3::ZERO, |s| s.radiance)) * weight;
        let (fd, fg) = ((k.beta * e.diffuse * rad).to_lanes(), (k.beta * e.glossy * rad).to_lanes());
        let side = dir.dot(k.outward).to_array();
        let nn = k.outward.to_lanes();
        for l in 0..k.lanes.len() {
            let Some(s) = &light[l] else { continue };
            if (fd[l] + fg[l]).max_comp() <= 0.0 {
                continue;
            }
            let i = k.idx[l] as usize;
            let (diffuse, glossy) = match p.class[i] {
                Class::Undecided => (fd[l], fg[l]),
                Class::Diffuse => (fd[l] + fg[l], V3::ZERO),
                Class::Glossy => (V3::ZERO, fd[l] + fg[l]),
            };
            let o = pos[l] + nn[l] * offset(pos[l]).copysign(side[l]);
            let ray = Ray { o, d: s.d, tmin: 0.0, tmax: s.dist * 0.9999 };
            self.shadows.push(ShadowRay { ray, s: p.s[i], path: k.idx[l], diffuse, glossy });
        }
    }

    /// Choose each path's next direction, or end it.
    fn onward(&mut self, p: &mut Paths, k: &Packet, next: &mut Vec<u32>) {
        let lobe = k.q.get2(k.base + dim::LOBE).0;
        let (du, dv) = k.q.get2(k.base + dim::DIR);
        let s = k.bsdf.sample(lobe, du, dv);
        let mut nb = k.beta * s.weight;
        // Roulette after a few bounces, by how much light is left to carry.
        let rr = k.q.get2(k.base + dim::ROULETTE).0;
        let keep = if k.wave >= 3 { nb.max_comp().clamp(0.0, 0.95) } else { Fx8::one() };
        let alive = k.active & s.valid & rr.lt(keep) & nb.max_comp().gt(Fx8::zero());
        nb = nb / keep.max(Fx8::splat(1e-6));
        let (nb, wi, pdf) = (nb.to_lanes(), s.wi.to_lanes(), s.pdf.to_array());
        let (pos, nn) = (k.at.to_lanes(), k.outward.to_lanes());
        let pure = k.bsdf.is_pure_mirror();
        for l in k.each(alive) {
            let i = k.idx[l] as usize;
            let bit = |m: Mx8| m.bits() >> l & 1 == 1;
            let ln = k.lane(l);
            let crossed = bit(s.crossed) && !bit(k.sub);
            // A bumped normal can send light through the real surface.
            if (wi[l].dot(nn[l]) < 0.0) != crossed {
                continue;
            }
            if crossed && !k.m.thin && k.m.drives(Slot::Clear) && !bit(s.diffuse) {
                let mut rest = p.inside[i];
                rest.iter_mut().filter(|e| **e == ln.item).for_each(|e| *e = NOWHERE);
                p.inside[i] = if ln.outside { with(rest, ln.item) } else { rest };
            }
            p.o[i] = pos[l] + nn[l] * offset(pos[l]).copysign(if crossed { -1.0 } else { 1.0 });
            p.d[i] = wi[l];
            p.beta[i] = nb[l];
            p.pdf[i] = if bit(s.mirror) { -1.0 } else { pdf[l] };
            p.foot[i] = ln.foot;
            if !bit(s.mirror) {
                p.spread[i] = p.spread[i].max(if bit(s.diffuse) { 0.15 } else { 0.03 });
            }
            if k.first[l] && !bit(pure) {
                p.class[i] = if bit(s.diffuse) { Class::Diffuse } else { Class::Glossy };
            }
            next.push(k.idx[l]);
        }
    }
}
