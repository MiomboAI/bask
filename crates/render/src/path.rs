//! The wavefront path tracer.
//!
//! A tile's paths live in parallel arrays. Every pass of the main loop traces
//! all live rays, resolves what happened along each segment (haze, smoke,
//! absorption, escape), groups surface hits by material and shades each group
//! eight lanes at a time, then traces the shadow rays that shading requested.

use crate::camera;
use crate::frame::{Frame, Settings};
use crate::media::{self, offset};
use crate::prepare::Prepared;
use em_base::hash::{combine, Rng};
use em_base::sampler::Sampler8;
use em_base::{Fx8, Ix8, Mx8, V3x8, V3};
use em_field::{Input, Machine, CHUNK};
use em_geo::{Hit, Ray};
use em_scene::{Material, Slot, SLOTS};
use em_shade::{Bsdf, Surface};
use std::array::from_fn;

/// Paths per pixel handled in one batch; more samples run as further passes.
const PASS: u32 = 16;
const LANES: usize = 8;
const GROUP: usize = CHUNK * LANES;
const NOWHERE: u32 = u32::MAX;

/// Which output buffer a path feeds, decided at its first rough surface.
#[derive(Copy, Clone, PartialEq)]
enum Class {
    Undecided,
    Diffuse,
    Glossy,
}

struct Paths {
    o: Vec<V3>,
    d: Vec<V3>,
    beta: Vec<V3>,
    /// Shutter time in [0, 1].
    s: Vec<f32>,
    /// Density with which `d` was sampled; negative after a mirror, where
    /// light sampling had no chance and emission counts in full.
    pdf: Vec<f32>,
    /// Radius of the ray footprint at `o` and its growth per cm.
    foot: Vec<f32>,
    spread: Vec<f32>,
    /// Clear bodies the path is inside of.
    inside: Vec<[u32; 4]>,
    class: Vec<Class>,
    seed: Vec<u32>,
    index: Vec<u32>,
    // Results.
    diffuse: Vec<V3>,
    glossy: Vec<V3>,
    albedo: Vec<V3>,
    normal: Vec<V3>,
    pos: Vec<V3>,
    depth: Vec<f32>,
    item: Vec<u32>,
}

impl Paths {
    fn new(n: usize) -> Paths {
        let v = || vec![V3::ZERO; n];
        let f = || vec![0.0f32; n];
        Paths {
            o: v(),
            d: v(),
            beta: vec![V3::ONE; n],
            s: f(),
            pdf: vec![-1.0; n],
            foot: f(),
            spread: f(),
            inside: vec![[NOWHERE; 4]; n],
            class: vec![Class::Undecided; n],
            seed: vec![0; n],
            index: vec![0; n],
            diffuse: v(),
            glossy: v(),
            albedo: v(),
            normal: v(),
            pos: v(),
            depth: f(),
            item: vec![NOWHERE; n],
        }
    }

    fn add(&mut self, i: usize, light: V3) {
        match self.class[i] {
            Class::Diffuse => self.diffuse[i] += light,
            _ => self.glossy[i] += light,
        }
    }

    fn sampler(&self, idx: &[u32; LANES]) -> Sampler8 {
        Sampler8 {
            seed: Ix8::from_array(from_fn(|l| self.seed[idx[l] as usize] as i32)),
            index: Ix8::from_array(from_fn(|l| self.index[idx[l] as usize] as i32)),
        }
    }
}

struct ShadowRay {
    ray: Ray,
    s: f32,
    path: u32,
    diffuse: V3,
    glossy: V3,
}

/// Geometry of up to `GROUP` hits that share a material.
struct Points {
    po: [V3x8; CHUNK],
    no: [V3x8; CHUNK],
    uv: [(Fx8, Fx8); CHUNK],
    pw: [V3x8; CHUNK],
    foot: [Fx8; CHUNK],
    id: [Fx8; CHUNK],
    facing: [Fx8; CHUNK],
}

/// Dimension pairs used per wave; the camera uses the first `CAMERA_DIMS`.
const CAMERA_DIMS: u32 = 4;
const WAVE_DIMS: u32 = 8;
mod dim {
    pub const LOBE: u32 = 0;
    pub const DIR: u32 = 1;
    pub const LIGHT: u32 = 2;
    pub const LIGHT_POS: u32 = 3;
    pub const ROULETTE: u32 = 4;
    pub const CUT: u32 = 5;
}

pub fn render_tile(r: &Prepared, set: &Settings, [x0, y0, w, h]: [usize; 4]) -> Frame {
    let mut out = Frame::new(w, h);
    let n = w * h;
    let (mut sq_d, mut sq_g) = (vec![0.0f64; n], vec![0.0f64; n]);
    let mut tracer = Tracer { r, set, machine: Machine::default(), shadows: vec![] };
    let mut done = 0;
    while done < set.spp {
        let spp = PASS.min(set.spp - done);
        let p = tracer.batch([x0, y0, w, h], done, spp);
        for i in 0..n * spp as usize {
            let px = i / spp as usize;
            let (d, g) = (p.diffuse[i], p.glossy[i]);
            if !(d.is_finite() && g.is_finite()) {
                continue;
            }
            out.diffuse[px] += d;
            out.glossy[px] += g;
            sq_d[px] += (d.luma() as f64).powi(2);
            sq_g[px] += (g.luma() as f64).powi(2);
            out.albedo[px] += p.albedo[i];
            out.normal[px] += p.normal[i];
            if done == 0 && i % spp as usize == 0 {
                out.pos[px] = p.pos[i];
                out.depth[px] = p.depth[i];
                out.item[px] = p.item[i];
            }
        }
        done += spp;
    }
    let k = 1.0 / set.spp as f32;
    for px in 0..n {
        out.diffuse[px] *= k;
        out.glossy[px] *= k;
        out.albedo[px] *= k;
        out.normal[px] *= k;
        let var = |sq: f64, mean: f32| {
            ((sq * k as f64 - (mean as f64).powi(2)).max(0.0) / (set.spp.max(2) - 1) as f64) as f32
        };
        out.var_diffuse[px] = var(sq_d[px], out.diffuse[px].luma());
        out.var_glossy[px] = var(sq_g[px], out.glossy[px].luma());
    }
    out
}

struct Tracer<'a> {
    r: &'a Prepared<'a>,
    set: &'a Settings,
    machine: Machine,
    shadows: Vec<ShadowRay>,
}

impl Tracer<'_> {
    /// Trace `spp` paths for every pixel of a rectangle to completion.
    fn batch(&mut self, [x0, y0, w, h]: [usize; 4], first: u32, spp: u32) -> Paths {
        let n = w * h * spp as usize;
        let mut p = Paths::new(n);
        self.start(&mut p, [x0, y0, w], first, spp);
        let mut live: Vec<u32> = (0..n as u32).collect();
        let mut hits = vec![Hit::MISS; n];
        let mut order: Vec<(u32, u32)> = vec![];
        // Passing through cut-outs and nested boundaries costs a wave but not
        // a bounce, so allow some extra.
        for wave in 0..self.set.bounces + 8 {
            for &i in &live {
                let i = i as usize;
                let ray = Ray { o: p.o[i], d: p.d[i], tmin: 0.0, tmax: f32::INFINITY };
                hits[i] = self.r.world.hit(ray, p.s[i]);
            }
            let mut next = Vec::with_capacity(live.len());
            order.clear();
            for &i in &live {
                self.segment(&mut p, i, &hits[i as usize], wave, &mut order, &mut next);
            }
            order.sort_unstable();
            let mut k = 0;
            while k < order.len() {
                let mat = order[k].0;
                let end = order[k..].iter().take(GROUP).take_while(|e| e.0 == mat).count() + k;
                let idx: Vec<u32> = order[k..end].iter().map(|e| e.1).collect();
                self.shade(&mut p, &hits, mat, &idx, wave, &mut next);
                k = end;
            }
            self.resolve_shadows(&mut p);
            if next.is_empty() || wave + 1 >= self.set.bounces + 8 {
                break;
            }
            next.sort_unstable();
            live = next;
        }
        p
    }

    fn start(&self, p: &mut Paths, [x0, y0, w]: [usize; 3], first: u32, spp: u32) {
        let set = self.set;
        let cam = &self.r.scene.camera;
        let n = p.o.len();
        for i in 0..n {
            let px = i / spp as usize;
            let (x, y) = (x0 + px % w, y0 + px / w);
            p.seed[i] = combine(combine(x as u32 | (y as u32) << 16, set.seed), 0x51_ab);
            p.index[i] = first + (i % spp as usize) as u32;
        }
        // Angle covered by half a pixel.
        let spread = cam.half_width() / set.w as f32;
        for k in (0..n).step_by(LANES) {
            let idx: [u32; LANES] = from_fn(|l| (k + l).min(n - 1) as u32);
            let q = p.sampler(&idx);
            let at = |f: fn(usize, usize, usize) -> usize, o: usize| {
                Fx8::from_array(from_fn(|l| (o + f(idx[l] as usize / spp as usize, w, 0)) as f32))
            };
            let (px, py) = (at(|p, w, _| p % w, x0), at(|p, w, _| p / w, y0));
            let (jx, jy) = q.get2(0);
            // Tent filter, one pixel either side.
            let tent = |u: Fx8| {
                let a = (u * 2.0).min(Fx8::splat(2.0));
                let lo = a.max(Fx8::zero()).sqrt() - 1.0;
                let hi = Fx8::one() - (Fx8::splat(2.0) - a).max(Fx8::zero()).sqrt();
                a.lt(Fx8::one()).select(lo, hi)
            };
            let s = q.get1(2);
            let rays = camera::rays(cam, set.w, set.h, px + tent(jx) + 0.5, py + tent(jy) + 0.5, q.get2(1), s);
            let (o, d, s) = (rays.o.to_lanes(), rays.d.to_lanes(), s.to_array());
            for l in 0..LANES.min(n - k) {
                p.o[k + l] = o[l];
                p.d[k + l] = d[l];
                p.s[k + l] = s[l];
                p.spread[k + l] = spread;
            }
        }
    }

    /// The clear body with the highest rank among those a path is inside of.
    fn owner(&self, inside: &[u32; 4]) -> Option<&Material> {
        inside.iter().filter(|&&i| i != NOWHERE).map(|&i| self.r.body(i)).max_by_key(|m| m.rank)
    }

    /// Everything that happens between a ray's origin and its hit.
    fn segment(&mut self, p: &mut Paths, id: u32, hit: &Hit, wave: u32, order: &mut Vec<(u32, u32)>, next: &mut Vec<u32>) {
        let i = id as usize;
        let (o, d) = (p.o[i], p.d[i]);
        let mut rng = Rng::new(combine(p.seed[i] ^ p.index[i].wrapping_mul(0x9e37), 77 + wave));

        if let Some(m) = self.owner(&p.inside[i]).and_then(|m| m.interior) {
            if m.scatter.max_comp() <= 0.0 {
                let len = hit.t.min(1e6);
                p.beta[i] = p.beta[i] * m.absorb.map(|a| (-a * len).exp());
            } else {
                let ext = m.absorb + m.scatter;
                let w = p.beta[i] / (p.beta[i].x + p.beta[i].y + p.beta[i].z).max(1e-20);
                let u = rng.f();
                let e = if u < w.x { ext.x } else if u < w.x + w.y { ext.y } else { ext.z };
                let t = -(1.0 - rng.f()).ln() / e.max(1e-9);
                let len = t.min(hit.t);
                let tr = ext.map(|e| (-e * len).exp());
                if t < hit.t {
                    p.beta[i] = p.beta[i] * m.scatter * tr / w.dot(ext * tr).max(1e-20);
                    p.o[i] = o + d * t;
                    p.d[i] = media::hg_sample(m.g, d, rng.f(), rng.f());
                    p.pdf[i] = -1.0;
                    let q = p.beta[i].max_comp().min(1.0);
                    if rng.f() < q {
                        p.beta[i] = p.beta[i] / q;
                        next.push(id);
                    }
                    return;
                }
                p.beta[i] = p.beta[i] * tr / w.dot(tr).max(1e-20);
            }
        } else {
            if let Some(h) = &self.r.scene.haze {
                let (tr, s) = media::haze(h, o, d, hit.t, rng.f());
                if let (Some(s), true) = (s, wave < 3) {
                    self.scatter_light(p, i, d, s, &mut rng);
                }
                p.beta[i] = p.beta[i] * tr;
            }
            for v in &self.r.scene.volumes {
                let ray = Ray { o, d, tmin: 0.0, tmax: hit.t };
                let (tr, emit, s) = media::volume(v, &mut self.machine, &ray, self.r.scene.time, &mut rng);
                p.add(i, p.beta[i] * emit);
                if let Some(s) = s {
                    self.scatter_light(p, i, d, s, &mut rng);
                }
                p.beta[i] = p.beta[i] * tr;
            }
        }

        if wave < 8 && hit.item != Hit::NONE && p.class[i] == Class::Undecided && p.pdf[i] < 0.0 && p.item[i] == NOWHERE {
            // Still on the way from the lens: walk through off-camera objects.
            if self.r.scene.items[hit.item as usize].off_camera {
                p.o[i] = o + d * (hit.t + offset(o + d * hit.t));
                next.push(id);
                return;
            }
        }
        if hit.item == Hit::NONE {
            for (light, pdf) in self.r.lights.escape(o, d) {
                p.add(i, p.beta[i] * light * mis(p.pdf[i], pdf));
            }
            if p.item[i] == NOWHERE && p.depth[i] == 0.0 {
                p.pos[i] = o + d * 1e7;
                p.depth[i] = 1e7;
            }
            return;
        }
        if p.item[i] == NOWHERE && p.depth[i] == 0.0 {
            p.pos[i] = o + d * hit.t;
            p.depth[i] = hit.t;
            p.item[i] = hit.item;
        }
        if let Some(l) = self.r.scene.items[hit.item as usize].light {
            let (light, pdf) = self.r.lights.hit(l, o, d, hit.t);
            p.add(i, p.beta[i] * light * mis(p.pdf[i], pdf));
            return;
        }
        let slot = self.r.world.items[hit.item as usize].shape.mesh.slot_of(hit.tri as usize);
        order.push((self.r.material(hit.item, slot), id));
    }

    /// Light one scattering point in the air directly.
    fn scatter_light(&mut self, p: &Paths, i: usize, d: V3, s: media::Scatter, rng: &mut Rng) {
        if let Some(l) = self.r.lights.sample(s.p, rng.f(), (rng.f(), rng.f())) {
            let f = media::hg(s.g, d.dot(l.d)) / l.pdf;
            let light = p.beta[i] * s.weight * l.radiance * f;
            let (diffuse, glossy) = if p.class[i] == Class::Diffuse { (light, V3::ZERO) } else { (V3::ZERO, light) };
            let ray = Ray { o: s.p, d: l.d, tmin: 0.0, tmax: l.dist * 0.9999 };
            self.shadows.push(ShadowRay { ray, s: p.s[i], path: i as u32, diffuse, glossy });
        }
    }

    fn shade(&mut self, p: &mut Paths, hits: &[Hit], mat: u32, idx: &[u32], wave: u32, next: &mut Vec<u32>) {
        let r = self.r;
        let m = &r.materials[mat as usize];
        let clear = m.drives(Slot::Clear);
        // Resolve boundaries between nested clear bodies first: a lower-ranked
        // surface inside a higher-ranked body does not exist optically.
        let mut lanes: Vec<Lane> = Vec::with_capacity(idx.len());
        for &id in idx {
            let i = id as usize;
            let mut l = self.locate(p, id, &hits[i]);
            if clear && !m.thin {
                let item = hits[i].item;
                let mut rest = p.inside[i];
                rest.iter_mut().filter(|e| **e == item).for_each(|e| *e = NOWHERE);
                let other = self.owner(&rest);
                if other.is_some_and(|o| o.rank > m.rank) {
                    p.inside[i] = if l.outside { with(rest, item) } else { rest };
                    p.o[i] = l.pw + p.d[i] * offset(l.pw);
                    next.push(id);
                    continue;
                }
                let around = other.map_or(1.0, |o| o.ior);
                l.eta = if l.outside { m.ior / around } else { around / m.ior };
            } else {
                l.eta = m.ior / self.owner(&p.inside[i]).map_or(1.0, |o| o.ior);
            }
            lanes.push(l);
        }
        if lanes.is_empty() {
            return;
        }

        let pts = Points::new(&lanes);
        let groups = lanes.len().div_ceil(LANES);
        let mut slots: [[Fx8; CHUNK]; SLOTS] = from_fn(|k| [Fx8::splat(Slot::DEFAULTS[k]); CHUNK]);
        m.program.run(
            &mut self.machine,
            groups,
            |i, g| match i {
                Input::X => pts.po[g].x,
                Input::Y => pts.po[g].y,
                Input::Z => pts.po[g].z,
                Input::Nx => pts.no[g].x,
                Input::Ny => pts.no[g].y,
                Input::Nz => pts.no[g].z,
                Input::U => pts.uv[g].0,
                Input::V => pts.uv[g].1,
                Input::Wx => pts.pw[g].x,
                Input::Wy => pts.pw[g].y,
                Input::Wz => pts.pw[g].z,
                Input::Id => pts.id[g],
                Input::Foot => pts.foot[g],
                Input::Time => Fx8::splat(r.scene.time),
                Input::Facing => pts.facing[g],
            },
            |k, g, v| slots[m.slots[k] as usize][g] = v,
        );
        let relief = m.drives(Slot::ReliefX);
        for (g, lanes) in lanes.chunks_mut(LANES).enumerate() {
            if relief {
                let grad = V3x8::new(slots[Slot::ReliefX as usize][g], slots[Slot::ReliefY as usize][g], slots[Slot::ReliefZ as usize][g]);
                let n = pts.no[g];
                let bent = (n - (grad - n * grad.dot(n))).norm().to_lanes();
                for (l, b) in lanes.iter_mut().zip(bent) {
                    let n = l.inv.normal_by_inverse(b).norm();
                    l.n = if l.outside { n } else { -n };
                }
            }
            self.shade8(p, m, lanes, &slots, g, wave, next);
        }
    }

    /// Surface geometry at a hit.
    fn locate(&self, p: &Paths, id: u32, h: &Hit) -> Lane {
        let i = id as usize;
        let it = &self.r.world.items[h.item as usize];
        let mesh = &it.shape.mesh;
        let t = mesh.tri[h.tri as usize].map(|k| k as usize);
        let w = 1.0 - h.u - h.v;
        let (a, b, c) = (mesh.p[t[0]], mesh.p[t[1]], mesh.p[t[2]]);
        let po = a * w + b * h.u + c * h.v;
        let no = (mesh.n[t[0]] * w + mesh.n[t[1]] * h.u + mesh.n[t[2]] * h.v).norm();
        let (ua, ub, uc) = (mesh.uv[t[0]], mesh.uv[t[1]], mesh.uv[t[2]]);
        let uv = from_fn(|k| ua[k] * w + ub[k] * h.u + uc[k] * h.v);
        let (e1, e2) = (b - a, c - a);
        let (du1, dv1, du2, dv2) = (ub[0] - ua[0], ub[1] - ua[1], uc[0] - ua[0], uc[1] - ua[1]);
        let tangent = (e1 * dv2 - e2 * dv1) * (1.0f32).copysign(du1 * dv2 - du2 * dv1);
        let xf = it.at(p.s[i]);
        let inv = it.inv_at(p.s[i]);
        let ng = inv.normal_by_inverse(e1.cross(e2)).norm();
        let outside = ng.dot(p.d[i]) < 0.0;
        let n = inv.normal_by_inverse(no).norm();
        let flip = |v: V3| if outside { v } else { -v };
        let foot = p.foot[i] + p.spread[i] * h.t;
        Lane {
            path: id,
            item: h.item,
            outside,
            po,
            no,
            uv,
            pw: xf.point(po),
            ng: flip(ng),
            n: flip(n),
            t: xf.vector(tangent),
            inv,
            foot,
            foot_o: foot / xf.mean_scale().max(1e-9),
            id: em_base::hash::unit(em_base::hash::mix32(self.r.scene.items[h.item as usize].id as u32)),
            facing: n.dot(p.d[i]).abs(),
            eta: 1.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn shade8(&mut self, p: &mut Paths, m: &Material, lanes: &[Lane], slots: &[[Fx8; CHUNK]; SLOTS], g: usize, wave: u32, next: &mut Vec<u32>) {
        let r = self.r;
        let count = lanes.len();
        let lane = |l: usize| &lanes[l.min(count - 1)];
        let idx: [u32; LANES] = from_fn(|l| lane(l).path);
        let active = Mx8::first(count);
        let q = p.sampler(&idx);
        let base = CAMERA_DIMS + wave * WAVE_DIMS;
        let slot = |s: Slot| slots[s as usize][g];
        let vec3 = |s: Slot| V3x8::new(slots[s as usize][g], slots[s as usize + 1][g], slots[s as usize + 2][g]);
        let beta = V3x8::from_lanes(|l| p.beta[idx[l] as usize]);
        let wo = -V3x8::from_lanes(|l| p.d[idx[l] as usize]);
        let ng = V3x8::from_lanes(|l| lane(l).ng);
        let mut n = V3x8::from_lanes(|l| lane(l).n);
        let mut at = V3x8::from_lanes(|l| lane(l).pw);

        // Cut-outs: the ray carries on as if nothing were there.
        let (cut, _) = q.get2(base + dim::CUT);
        let solid = if m.drives(Slot::Opacity) { cut.lt(slot(Slot::Opacity)) } else { Mx8::splat(true) };
        let gone = (active & !solid).bits();
        for l in (0..count).filter(|l| gone >> l & 1 == 1) {
            let i = idx[l] as usize;
            p.o[i] = lane(l).pw + p.d[i] * offset(lane(l).pw);
            next.push(idx[l]);
        }
        let active = active & solid;
        if !active.any() {
            return;
        }

        if m.emits() {
            let e = (beta * vec3(Slot::EmitR)).to_lanes();
            for l in (0..count).filter(|l| active.bits() >> l & 1 == 1) {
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
        let t = V3x8::from_lanes(|l| lane(l).t);
        let eta = Fx8::from_array(from_fn(|l| lane(l).eta));
        let mut bsdf = Bsdf::new(&surf, n, t, wo, eta);
        let mut beta = beta;
        let body = bsdf.body();
        let (lobe, sub_u) = q.get2(base + dim::LOBE);
        let mut outward = ng;

        // Part of the diffuse light travels through the body first.
        let mut sub = Mx8::splat(false);
        if m.drives(Slot::Sss) {
            let share = slot(Slot::Sss).saturate();
            let prob = bsdf.p_body() * share;
            sub = active & sub_u.lt(prob);
            let mut w = beta / prob.inv().max(Fx8::splat(1e-6));
            if sub.any() {
                let color = surf.color.to_lanes();
                let (pw, nn) = (at.to_lanes(), ng.to_lanes());
                let mut gain = [V3::ZERO; LANES];
                let (mut exit_p, mut exit_n) = (pw, nn);
                for l in (0..count).filter(|l| sub.bits() >> l & 1 == 1) {
                    let i = idx[l] as usize;
                    let mut rng = Rng::new(combine(p.seed[i] ^ p.index[i].wrapping_mul(0x51f1), 131 + wave));
                    if let Some(e) = media::walk(r, lane(l).item, p.s[i], pw[l], nn[l], color[l], m.sss_radius, &mut rng) {
                        gain[l] = e.weight;
                        exit_p[l] = e.p;
                        exit_n[l] = e.n;
                    }
                }
                // body / color is what the layers above let through.
                let pass = body / surf.color.max(V3x8::gray(Fx8::splat(1e-4)));
                let ws = beta * pass * V3x8::from_lanes(|l| gain[l]) * (share / prob.max(Fx8::splat(1e-6)));
                w = V3x8::select(sub, ws, w);
                at = V3x8::select(sub, V3x8::from_lanes(|l| exit_p[l]), at);
                n = V3x8::select(sub, V3x8::from_lanes(|l| exit_n[l]), n);
                outward = V3x8::select(sub, n, outward);
                bsdf = Bsdf::select(sub, &Bsdf::matte(n), &bsdf);
            }
            beta = w;
            bsdf.dim_body(sub.select(Fx8::one(), share.inv()));
        }

        // First rough surface: record what the denoiser should respect.
        let pure = bsdf.is_pure_mirror();
        let first = from_fn::<bool, LANES, _>(|l| l < count && p.class[idx[l] as usize] == Class::Undecided);
        let feature = (beta * V3x8::select(sub, surf.color, body)).to_lanes();
        let shown = bsdf.normal().to_lanes();
        for l in (0..count).filter(|l| (active & !pure).bits() >> l & 1 == 1 && first[*l]) {
            let i = idx[l] as usize;
            p.albedo[i] = feature[l];
            p.normal[i] = shown[l];
        }

        // Next-event estimation.
        let (pick, _) = q.get2(base + dim::LIGHT);
        let (lu, lv) = q.get2(base + dim::LIGHT_POS);
        let (pick, lu, lv) = (pick.to_array(), lu.to_array(), lv.to_array());
        let pos = at.to_lanes();
        let ask = (active & !pure).bits();
        let mut light = from_fn::<_, LANES, _>(|_| None);
        for l in (0..count).filter(|l| ask >> l & 1 == 1) {
            light[l] = r.lights.sample(pos[l], pick[l], (lu[l], lv[l]));
        }
        if light.iter().any(|l| l.is_some()) {
            let get = |f: &dyn Fn(&crate::lights::LightSample) -> f32| {
                Fx8::from_array(from_fn(|l| light[l].as_ref().map_or(0.0, f)))
            };
            let dir = V3x8::from_lanes(|l| light[l].as_ref().map_or(V3::Y, |s| s.d));
            let e = bsdf.eval(dir);
            let pdf = get(&|s| s.pdf);
            let weight = pdf / (pdf.sq() + e.pdf.sq()).max(Fx8::splat(1e-30));
            let rad = V3x8::from_lanes(|l| light[l].as_ref().map_or(V3::ZERO, |s| s.radiance)) * weight;
            let (fd, fg) = ((beta * e.diffuse * rad).to_lanes(), (beta * e.glossy * rad).to_lanes());
            let side = dir.dot(outward).to_array();
            let nn = outward.to_lanes();
            for l in 0..count {
                let Some(s) = &light[l] else { continue };
                if (fd[l] + fg[l]).max_comp() <= 0.0 {
                    continue;
                }
                let i = idx[l] as usize;
                let (diffuse, glossy) = match p.class[i] {
                    Class::Undecided => (fd[l], fg[l]),
                    Class::Diffuse => (fd[l] + fg[l], V3::ZERO),
                    Class::Glossy => (V3::ZERO, fd[l] + fg[l]),
                };
                let o = pos[l] + nn[l] * offset(pos[l]).copysign(side[l]);
                let ray = Ray { o, d: s.d, tmin: 0.0, tmax: s.dist * 0.9999 };
                self.shadows.push(ShadowRay { ray, s: p.s[i], path: idx[l], diffuse, glossy });
            }
        }

        if wave + 1 >= self.set.bounces {
            return;
        }
        let (du, dv) = q.get2(base + dim::DIR);
        let s = bsdf.sample(lobe, du, dv);
        let mut nb = beta * s.weight;
        let (rr, _) = q.get2(base + dim::ROULETTE);
        let keep = if wave >= 3 { nb.max_comp().clamp(0.0, 0.95) } else { Fx8::one() };
        let alive = active & s.valid & rr.lt(keep) & nb.max_comp().gt(Fx8::zero());
        nb = nb / keep.max(Fx8::splat(1e-6));
        let (nb, wi, pdf) = (nb.to_lanes(), s.wi.to_lanes(), s.pdf.to_array());
        let nn = outward.to_lanes();
        for l in (0..count).filter(|l| alive.bits() >> l & 1 == 1) {
            let i = idx[l] as usize;
            let bit = |m: Mx8| m.bits() >> l & 1 == 1;
            let ln = lane(l);
            let crossed = bit(s.crossed) && !bit(sub);
            // A bumped normal can send light through the real surface.
            if (wi[l].dot(nn[l]) < 0.0) != crossed {
                continue;
            }
            if crossed && !m.thin && m.drives(Slot::Clear) && !bit(s.diffuse) {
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
            if first[l] && !bit(pure) {
                p.class[i] = if bit(s.diffuse) { Class::Diffuse } else { Class::Glossy };
            }
            next.push(idx[l]);
        }
    }

    fn resolve_shadows(&mut self, p: &mut Paths) {
        let jobs = std::mem::take(&mut self.shadows);
        for j in &jobs {
            if self.r.world.blocked(j.ray, j.s) {
                continue;
            }
            let i = j.path as usize;
            let mut tr = V3::ONE;
            for v in &self.r.scene.volumes {
                let mut rng = Rng::new(combine(p.seed[i], p.index[i]));
                tr = tr * media::volume(v, &mut self.machine, &j.ray, self.r.scene.time, &mut rng).0;
            }
            p.diffuse[i] += j.diffuse * tr;
            p.glossy[i] += j.glossy * tr;
        }
        self.shadows = jobs;
        self.shadows.clear();
    }
}

/// One hit, in both object and world space, seen from the viewer's side.
struct Lane {
    path: u32,
    item: u32,
    /// The ray arrived from outside the object.
    outside: bool,
    po: V3,
    no: V3,
    uv: [f32; 2],
    pw: V3,
    /// Geometric and shading normals, facing the viewer.
    ng: V3,
    n: V3,
    t: V3,
    inv: em_base::Xf,
    foot: f32,
    foot_o: f32,
    id: f32,
    facing: f32,
    eta: f32,
}

impl Points {
    fn new(lanes: &[Lane]) -> Points {
        let n = lanes.len();
        let at = |g: usize, l: usize| &lanes[(g * LANES + l).min(n - 1)];
        let v = |f: fn(&Lane) -> V3| from_fn(|g| V3x8::from_lanes(|l| f(at(g, l))));
        let s = |f: fn(&Lane) -> f32| from_fn(|g| Fx8::from_array(from_fn(|l| f(at(g, l)))));
        let (u, w): ([Fx8; CHUNK], [Fx8; CHUNK]) = (s(|l| l.uv[0]), s(|l| l.uv[1]));
        Points {
            po: v(|l| l.po),
            no: v(|l| l.no),
            uv: from_fn(|g| (u[g], w[g])),
            pw: v(|l| l.pw),
            foot: s(|l| l.foot_o),
            id: s(|l| l.id),
            facing: s(|l| l.facing),
        }
    }
}

fn with(mut set: [u32; 4], item: u32) -> [u32; 4] {
    if let Some(e) = set.iter_mut().find(|e| **e == NOWHERE) {
        *e = item;
    }
    set
}

/// Power-heuristic weight for light found by following a sampled direction.
fn mis(pdf: f32, light: f32) -> f32 {
    if pdf < 0.0 {
        1.0
    } else {
        let (a, b) = (pdf * pdf, light * light);
        a / (a + b).max(1e-30)
    }
}
