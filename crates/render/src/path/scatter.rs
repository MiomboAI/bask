//! Scattering at a surface, eight paths at a time: emission, cut-outs, light
//! through the body, direct light, and the next direction.

use super::surface::{surface, Lane, Slots};
use super::{dim, work, Chain, Paths, Tracer, LANES, WAVE_DIMS};
use crate::camera;
use crate::frame::{Part, PARTS};
use crate::media::offset;
use crate::spots::into_body;
use crate::walk::{walk, Body};
use em_base::hash::{combine, Rng};
use em_base::sampler::Sampler8;
use em_base::{Fx8, Mx8, V3x8, V3};
use em_scene::{Material, Slot};
use em_shade::{Bsdf, Surface};
use std::array::from_fn;
use std::f32::consts::FRAC_1_PI;

/// Paths that can still add at least this share of what their first surface
/// reflects are always followed.
const WORTHWHILE: f32 = 0.5;

/// Eight paths at surfaces of one material. Spare lanes repeat the last path
/// and are masked out.
pub(super) struct Packet<'l> {
    m: &'l Material,
    lanes: &'l [Lane],
    pub idx: [u32; LANES],
    pub active: Mx8,
    pub wave: u32,
    pub q: Sampler8,
    /// First sampling dimension of this wave.
    pub base: u32,
    pub beta: V3x8,
    /// Density per area with which the paths came here, as `Paths::found`.
    pub found: Fx8,
    pub bsdf: Bsdf,
    /// Where light leaves the surface and the side it leaves on; differs from
    /// the hit after a walk through the body.
    pub at: V3x8,
    pub outward: V3x8,
    /// What `Spots` takes the brightness of the body to be, for light from the
    /// side the path came from and from the other.
    flat: [V3x8; 2],
    /// Lanes whose light went through the body, and those among them whose
    /// direct light `Glow` knows because they went far.
    sub: Mx8,
    pub far: Mx8,
    /// Lanes at the first surface of their path that shows itself.
    first: [bool; LANES],
}

impl Packet<'_> {
    fn lane(&self, l: usize) -> &Lane {
        &self.lanes[l.min(self.lanes.len() - 1)]
    }
    /// Indices of the lanes set in `m`.
    pub fn each(&self, m: Mx8) -> impl Iterator<Item = usize> {
        let bits = m.bits();
        (0..self.lanes.len()).filter(move |l| bits >> l & 1 == 1)
    }
    /// The side from which light counts; zero where it may come from both.
    pub fn side(&self) -> V3x8 {
        V3x8::select(self.sub | Mx8::splat(!self.m.lets_light_through()), self.outward, V3x8::zero())
    }
    /// What `Spots` takes the body to send on of light that comes in at cosine
    /// `side` from `outward`.
    pub fn assumed(&self, side: Fx8) -> V3x8 {
        V3x8::select(side.gt(Fx8::zero()), self.flat[0], self.flat[1]) * (side.abs() * FRAC_1_PI)
    }
    /// Random numbers by lane for interpolating what is stored in `Cells`.
    fn between_cells(&self) -> impl Fn(usize) -> [f32; 3] {
        let (a, b) = self.q.get2(self.base + dim::BEAM);
        let u = [a, b, self.q.get2(self.base + dim::BEAM + 1).0].map(|u| u.to_array());
        move |l| u.map(|u| u[l])
    }
    /// Sort light that lane `l` sends on, off its body and off its interface,
    /// into the parts of the picture.
    pub fn parts(&self, p: &Paths, l: usize, body: V3, gloss: V3) -> [V3; PARTS] {
        let mut light = [V3::ZERO; PARTS];
        if self.first[l] {
            light[Part::Body as usize] = body;
            light[Part::Gloss as usize] = gloss;
        } else {
            light[p.part[self.idx[l] as usize] as usize] = body + gloss;
        }
        light
    }
}

impl Tracer<'_> {
    /// Scatter one packet; surviving paths are queued in `next`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn scatter(&mut self, p: &mut Paths, m: &Material, lanes: &[Lane], slots: &Slots, g: usize, wave: u32, next: &mut Vec<u32>) {
        let lane = |l: usize| &lanes[l.min(lanes.len() - 1)];
        let idx: [u32; LANES] = from_fn(|l| lane(l).path);
        let q = p.sampler(&idx);
        let base = camera::DIMS + wave * WAVE_DIMS;
        let slot = |s: Slot| slots[s as usize][g];
        let vec3 = |s: Slot| V3x8::new(slots[s as usize][g], slots[s as usize + 1][g], slots[s as usize + 2][g]);
        let beta = V3x8::from_lanes(|l| p.beta[idx[l] as usize]);

        // Cut-outs: the ray carries on as if nothing were there.
        let mut active = Mx8::first(lanes.len());
        if m.drives(Slot::Opacity) {
            let solid = q.get2(base + dim::CUT).0.lt(slot(Slot::Opacity));
            let gone = (active & !solid).bits();
            for l in (0..lanes.len()).filter(|l| gone >> l & 1 == 1) {
                p.pass_by(idx[l] as usize, lane(l));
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

        let mut surf = surface(m, slots, g);
        if m.drives(Slot::Haze) {
            surf.pick_lobe(q.get2(base + dim::CUT).1);
        }
        surf.widen(Fx8::from_array(from_fn(|l| p.blur[idx[l] as usize])));
        let wo = -V3x8::from_lanes(|l| p.d[idx[l] as usize]);
        let n = V3x8::from_lanes(|l| lane(l).n);
        let eta = Fx8::from_array(from_fn(|l| lane(l).eta));
        let bsdf = Bsdf::new(&surf, n, V3x8::from_lanes(|l| lane(l).t), wo, eta);
        let shown = (active & !bsdf.is_see_through()).bits();
        let (at, outward) = (V3x8::from_lanes(|l| lane(l).pw), V3x8::from_lanes(|l| lane(l).ng));
        let (pdf, way) = (Fx8::load_at(&p.pdf, &idx), at - V3x8::load_at(&p.from, &idx));
        let r2 = way.len2().max(Fx8::splat(1e-8));
        let met = pdf * way.dot(outward).abs() / (r2 * r2.sqrt());
        let mut k = Packet {
            m,
            lanes,
            idx,
            active,
            wave,
            q,
            base,
            beta,
            found: pdf.lt(Fx8::zero()).select(Fx8::splat(f32::INFINITY), met),
            bsdf,
            at,
            outward,
            flat: [surf.through.inv(), surf.through].map(|side| surf.color * (into_body(&surf) * side)),
            sub: Mx8::splat(false),
            far: Mx8::splat(false),
            first: from_fn(|l| shown >> l & 1 == 1 && p.part[idx[l] as usize] == Part::Air),
        };
        // First rough surface: record what the denoiser should respect.
        if k.first.contains(&true) {
            let (body, gloss) = k.bsdf.albedo();
            let (body, gloss) = ((k.beta * body).to_lanes(), (k.beta * gloss).to_lanes());
            let shown = k.bsdf.normal().to_lanes();
            for l in k.each(k.active).filter(|&l| k.first[l]) {
                let i = idx[l] as usize;
                (p.body[i], p.gloss[i], p.normal[i]) = (body[l], gloss[l], shown[l]);
            }
        }
        if m.drives(Slot::Sss) {
            self.through_body(p, &mut k, &surf, n, slot(Slot::Sss).saturate());
        }

        self.direct(p, &k);
        self.focused(p, &k);
        self.onward(p, &k, next);
    }

    /// Part of the diffuse light travels through the body first: pick lanes
    /// in proportion and move them to where their light comes out.
    fn through_body(&mut self, p: &mut Paths, k: &mut Packet, surf: &Surface, n: V3x8, share: Fx8) {
        self.glow(p, k, surf, share);
        let prob = k.bsdf.p_body() * share;
        let (_, u) = k.q.get2(k.base + dim::LOBE);
        k.sub = k.active & u.lt(prob);
        let straight = k.beta / prob.inv().max(Fx8::splat(1e-6));
        if k.sub.any() {
            let color = surf.color.to_lanes();
            let tint = self.r.lights.at(k.at, V3x8::zero()).tint().to_lanes();
            let (pw, nn) = (k.at.to_lanes(), k.outward.to_lanes());
            let mut gain = [V3::ZERO; LANES];
            let (mut exit_p, mut exit_n) = (pw, nn);
            let mut far = 0;
            for l in k.each(k.sub) {
                let i = k.idx[l] as usize;
                let mut rng = Rng::new(combine(p.seed[i] ^ p.index[i].wrapping_mul(0x51f1), 131 + k.wave));
                let body = Body::new(color[l], k.m.sss_radius);
                let (out, steps) =
                    walk(&self.r.matter.world, k.lane(l).item, p.s[i], (pw[l], nn[l]), &body, p.beta[i] * tint[l], &mut rng);
                p.work[i] += work::STEP * steps as f32;
                if let Some(e) = out {
                    gain[l] = e.weight;
                    exit_p[l] = e.p;
                    exit_n[l] = e.n;
                    let ln = k.lane(l);
                    let way = (ln.inv.point(e.p) - ln.po).len();
                    far |= ((way >= self.r.glow.far(ln.item)) as u32) << l;
                }
            }
            let moved = k.beta * k.bsdf.pass() * V3x8::from_lanes(|l| gain[l]) * (share / prob.max(Fx8::splat(1e-6)));
            k.beta = V3x8::select(k.sub, moved, straight);
            k.far = Mx8::from_bits(far);
            let pass = k.bsdf.pass().max(V3x8::splat(V3::splat(1e-3)));
            let out = V3x8::gray(into_body(surf)) / pass;
            k.flat = [V3x8::select(k.sub, out, k.flat[0]), V3x8::select(k.sub, V3x8::zero(), k.flat[1])];
            k.at = V3x8::select(k.sub, V3x8::from_lanes(|l| exit_p[l]), k.at);
            let out_n = V3x8::select(k.sub, V3x8::from_lanes(|l| exit_n[l]), n);
            k.outward = V3x8::select(k.sub, out_n, k.outward);
            k.bsdf = Bsdf::select(k.sub, &Bsdf::matte(out_n), &k.bsdf);
        } else {
            k.beta = straight;
        }
        let straight = k.sub.select(Fx8::one(), share.inv());
        k.bsdf.dim_body(straight);
        k.flat = k.flat.map(|f| f * straight);
    }

    /// Light that has crossed the body from far away.
    fn glow(&self, p: &mut Paths, k: &Packet, surf: &Surface, share: Fx8) {
        let u = k.between_cells();
        let light = V3x8::from_lanes(|l| {
            let ln = k.lane(l);
            self.r.glow.at(ln.item, ln.po, ln.no, 2.0 * ln.foot_o, u(l))
        });
        let light = k.beta * k.bsdf.pass() * surf.color * light * (share * FRAC_1_PI);
        let lit = k.active & light.max_comp().gt(Fx8::zero());
        let light = light.to_lanes();
        for l in k.each(lit) {
            let parts = k.parts(p, l, light[l], V3::ZERO);
            for (sum, light) in p.light.iter_mut().zip(parts) {
                sum[k.idx[l] as usize] += light;
            }
        }
    }

    /// Light that arrives through glass or off mirrors, followed beforehand.
    fn focused(&self, p: &mut Paths, k: &Packet) {
        let (pos, nn) = (k.at.to_lanes(), k.outward.to_lanes());
        let u = k.between_cells();
        let mut found = [None; LANES];
        for l in k.each(k.active & !k.bsdf.is_pure_mirror()) {
            found[l] = self.r.caustics.at(pos[l], nn[l], 2.0 * k.lane(l).foot, u(l));
        }
        if found.iter().all(|f| f.is_none()) {
            return;
        }
        let e = k.bsdf.eval(V3x8::from_lanes(|l| found[l].map_or(V3::Y, |f| -f.d)));
        let flux = V3x8::from_lanes(|l| found[l].map_or(V3::ZERO, |f| f.flux));
        let (fd, fg) = ((k.beta * e.diffuse * flux).to_lanes(), (k.beta * e.glossy * flux).to_lanes());
        for l in (0..k.lanes.len()).filter(|&l| found[l].is_some()) {
            let light = k.parts(p, l, fd[l], fg[l]);
            for (sum, light) in p.light.iter_mut().zip(light) {
                sum[k.idx[l] as usize] += light;
            }
        }
    }

    /// Choose each path's next direction, or end it.
    fn onward(&mut self, p: &mut Paths, k: &Packet, next: &mut Vec<u32>) {
        let lobe = k.q.get2(k.base + dim::LOBE).0;
        let (du, dv) = k.q.get2(k.base + dim::DIR);
        let s = k.bsdf.sample(lobe, du, dv);
        let mut nb = k.beta * s.weight;
        // Roulette by how much a path can still add to what its first surface
        // shows: light that fell on dark leaves twice is hardly worth a ray.
        let rr = k.q.get2(k.base + dim::ROULETTE).0;
        let shown = Fx8::from_array(k.idx.map(|i| (p.body[i as usize] + p.gloss[i as usize]).max_comp()));
        let worth = nb.max_comp() / (shown * WORTHWHILE).max(Fx8::splat(1e-6));
        let keep = if k.wave == 0 { Fx8::one() } else { worth.clamp(0.0, 1.0) };
        let alive = k.active & s.valid & rr.lt(keep) & nb.max_comp().gt(Fx8::zero());
        nb = nb / keep.max(Fx8::splat(1e-6));
        let (nb, wi, pdf, width) = (nb.to_lanes(), s.wi.to_lanes(), s.pdf.to_array(), s.width.to_array());
        let (pos, nn, side) = (k.at.to_lanes(), k.outward.to_lanes(), k.side().to_lanes());
        let met = k.found.to_array();
        let pure = k.bsdf.is_pure_mirror();
        for l in k.each(alive) {
            let i = k.idx[l] as usize;
            let bit = |m: Mx8| m.bits() >> l & 1 == 1;
            let ln = k.lane(l);
            let crossed = bit(s.crossed) && !bit(k.sub);
            if crossed && k.m.thin && bit(s.mirror) {
                // Straight through a pane, where shadow rays go too.
                p.beta[i] = nb[l];
                p.pass_by(i, ln);
                next.push(k.idx[l]);
                continue;
            }
            if !k.m.drives(Slot::Clear) || bit(s.diffuse) {
                p.turns[i] += 1;
                if p.turns[i] as u32 >= self.set.bounces {
                    continue;
                }
            }
            // A bumped normal can send light through the real surface.
            if (wi[l].dot(nn[l]) < 0.0) != crossed {
                continue;
            }
            if crossed && !k.m.thin && k.m.drives(Slot::Clear) && !bit(s.diffuse) {
                p.inside[i] = ln.far;
            }
            p.turn(i, pos[l] + nn[l] * offset(pos[l]).copysign(if crossed { -1.0 } else { 1.0 }), wi[l]);
            p.beta[i] = nb[l];
            p.pdf[i] = if bit(s.mirror) { -1.0 } else { pdf[l] };
            p.side[i] = side[l];
            p.found[i] = if bit(s.diffuse) { met[l] / wi[l].dot(nn[l]).abs().max(1e-6) } else { f32::INFINITY };
            p.chain[i] = match (bit(pure), p.chain[i]) {
                (true, Chain::Seen) => Chain::Seen,
                (true, _) => Chain::Past(ln.item),
                (false, _) if bit(k.far) => Chain::Crossed,
                (false, _) if bit(s.mirror) => Chain::Seen,
                (false, _) => Chain::Wide,
            };
            p.foot[i] = ln.foot;
            p.blur[i] += (1.0 - p.blur[i]) * self.soften * width[l];
            if !bit(s.mirror) {
                p.spread[i] = p.spread[i].max(if bit(s.diffuse) { 0.15 } else { 0.03 });
            }
            if k.first[l] {
                p.part[i] = if bit(s.diffuse) { Part::Body } else { Part::Gloss };
            }
            next.push(k.idx[l]);
        }
    }
}
