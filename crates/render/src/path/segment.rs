//! What happens to a path between two surfaces: absorption and scattering in
//! the medium it is in, haze, smoke, escape to the sky, arrival at a lamp.

use super::cone::{Beside, SURE};
use super::shadow::ShadowRay;
use super::{work, Chain, Paths, Tracer, LANES, NOWHERE, WORTH};
use crate::frame::{Part, PARTS};
use crate::matter::Sight;
use crate::media::{self, Scatter};
use em_base::hash::{combine, Rng};
use em_base::sampler::evenly;
use em_base::{Fx8, Ix8, V3x8, V3};
use em_geo::{Hit, Ray};
use std::array::from_fn;

/// Clear air is invisible over shorter distances, cm, and shaded in rooms and
/// under trees.
const NEAR_AIR: f32 = 2_000.0;
/// Points in the haze that are lit on the way from the lens. Shafts of light
/// are made of them.
const AIR: f32 = 8.0;
/// Share of the light that haze takes on the way when that many are worth
/// their while.
const DENSE: f32 = 0.1;
/// One in so many of them also looks at the sky ahead, from where haze passes
/// on most.
const AHEAD: u32 = 4;

/// What stretches of paths have come upon, worked off in eights.
#[derive(Default)]
pub(super) struct Finds {
    /// Paths that leave the scene.
    gone: Vec<u32>,
    lamps: Vec<Glint>,
    /// Points in the air that scatter light.
    motes: Vec<Mote>,
}

/// Light of a lamp that a path has come upon.
struct Glint {
    path: u32,
    lamp: u32,
    /// How far that is from where it was asked for.
    way: f32,
    /// Of a glowing cloud what arrives; of any other lamp what would, were its
    /// radiance one.
    light: V3,
    cloud: bool,
}

/// A point in the air that scatters light towards where a path came from.
struct Mote {
    path: u32,
    at: Scatter,
    /// Direction of the path and what it carried, into which part of the picture.
    d: V3,
    beta: V3,
    part: Part,
    /// Random numbers that pick a point on a light.
    u: [f32; 3],
    /// Looks ahead for each one at a light, on average, and here.
    ahead: (f32, bool),
}

impl Tracer<'_> {
    /// Everything that happens between a ray's origin and its hit.
    pub(super) fn segment(&mut self, p: &mut Paths, id: u32, hit: &Hit, wave: u32) {
        let i = id as usize;
        let (o, d) = (p.o[i], p.d[i]);
        let mut rng = Rng::new(combine(p.seed[i] ^ p.index[i].wrapping_mul(0x9e37), 77 + wave));

        if let Some(m) = p.inside[i].owner(&self.r.matter).and_then(|m| m.interior) {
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
                    if p.part[i] == Part::Air {
                        // A cloudy drink or wax shows its own body.
                        p.part[i] = Part::Body;
                        p.body[i] = p.beta[i];
                        p.depth[i] += t;
                    }
                    p.turn(i, o + d * t, media::hg_sample(m.g, d, rng.f(), rng.f()));
                    (p.pdf[i], p.chain[i], p.beside[i]) = (-SURE, Chain::Seen, Beside::Unknown);
                    let q = p.beta[i].max_comp().min(1.0);
                    if rng.f() < q {
                        p.beta[i] = p.beta[i] / q;
                        p.goes_on[i] = true;
                    }
                    return;
                }
                p.beta[i] = p.beta[i] * tr / w.dot(tr).max(1e-20);
            }
        } else {
            let [place, pick, look @ ..] = evenly(combine(p.seed[i], 77 + wave), p.index[i]);
            if let Some(h) = &self.r.scene.haze {
                let len = if hit.item == Hit::NONE { self.r.haze_ahead(h, o, d) } else { hit.t };
                let pass = media::through_haze(h, o, d, len);
                let points = ((1.0 - pass.luma()) / DENSE).min(1.0) * if wave == 0 { AIR } else { 1.0 };
                let (n, share) = (points.ceil() as u32, points.min(1.0));
                if wave < 3 && rng.f() < share {
                    for k in 0..n {
                        let place = (k as f32 + (pick + k as f32 * 0.618).fract()) / n as f32;
                        let look = look.map(|u: f32| (u + k as f32 * 0.755).fract());
                        let ahead = if n > 1 { (1.0 / AHEAD as f32, k % AHEAD == 0) } else { (1.0, true) };
                        let at = media::haze(h, o, d, len, place);
                        let at = Scatter { weight: at.weight / (n as f32 * share), ..at };
                        self.finds.motes.push(Mote { ahead, ..p.mote(id, at, look) });
                    }
                }
                p.beta[i] = p.beta[i] * pass;
            }
            if let (Some(sky), true) = (&self.r.sky, hit.item != Hit::NONE && hit.t > NEAR_AIR) {
                let (gain, pass) = sky.between(d, hit.t - NEAR_AIR);
                p.add(i, p.beta[i] * gain);
                p.beta[i] = p.beta[i] * pass;
            }
            self.r.clouds.cross(&Ray { o, d, tmin: 0.0, tmax: hit.t }, wave == 0, [place, pick], |c| {
                let light = p.beta[i] * c.emit;
                match c.lamp {
                    // Nobody could ask for it before the first surface.
                    Some(lamp) if p.pdf[i] >= 0.0 => {
                        if !self.is_known(p.chain[i], lamp) {
                            self.finds.lamps.push(Glint { path: id, lamp, way: 0.0, light, cloud: true });
                        }
                    }
                    _ => p.add(i, light),
                }
                self.finds.motes.extend(c.mote.map(|at| p.mote(id, at, look)));
                p.beta[i] = p.beta[i] * c.trans;
            });
        }

        if p.part[i] == Part::Air {
            p.depth[i] += hit.t.min(1e7);
        }
        if hit.item == Hit::NONE {
            self.finds.gone.push(id);
            if p.item[i] == NOWHERE {
                p.pos[i] = o + d * 1e7;
            }
            return;
        }
        if p.item[i] == NOWHERE {
            p.pos[i] = self.r.matter.world.items[hit.item as usize].inv_at(p.s[i]).point(o + d * hit.t);
            p.item[i] = hit.item;
        }
        if let Some(l) = self.r.scene.items[hit.item as usize].light {
            if !self.is_known(p.chain[i], l) {
                let way = (o + d * hit.t - p.from[i]).len();
                self.finds.lamps.push(Glint { path: id, lamp: l, way, light: p.beta[i], cloud: false });
            }
            return;
        }
        p.work[i] += work::SHADE;
        self.arrived[self.r.matter.material_at(hit) as usize].push(id);
    }

    /// Has the light of a lamp that ends a path been counted beforehand?
    fn is_known(&self, chain: Chain, lamp: u32) -> bool {
        match chain {
            Chain::Crossed => true,
            Chain::Past(item) => self.r.caustics.owns(lamp, item),
            Chain::Seen | Chain::Wide => false,
        }
    }

    /// Collect the light that `segment` has found.
    pub(super) fn collect(&mut self, p: &mut Paths) {
        let mut finds = std::mem::take(&mut self.finds);
        finds.gone.chunks(LANES).for_each(|gone| self.escape(p, gone));
        finds.lamps.chunks(LANES).for_each(|lamps| self.arrive(p, lamps));
        finds.motes.chunks(LANES).for_each(|motes| self.light_air(p, motes));
        finds.gone.clear();
        finds.lamps.clear();
        finds.motes.clear();
        self.finds = finds;
    }

    /// Light from outside that paths leave towards.
    fn escape(&mut self, p: &mut Paths, gone: &[u32]) {
        let idx: [u32; LANES] = from_fn(|l| gone[l.min(gone.len() - 1)]);
        let (from, d) = (V3x8::load_at(&p.from, &idx), V3x8::load_at(&p.d, &idx));
        let lit = self.r.lights.at(from, V3x8::load_at(&p.side, &idx));
        let wide = Fx8::load_at(&p.spread, &idx) + Fx8::load_at(&p.fan, &idx);
        let [sky, sun] = lit.escape(d, wide * 2.0, gone.len());
        let (beta, pdf) = (V3x8::load_at(&p.beta, &idx), Fx8::load_at(&p.pdf, &idx));
        let counts = |(light, chance): (V3x8, Fx8)| (beta * light * mis(pdf, chance)).to_lanes();
        for (&i, light) in gone.iter().zip(counts(sky)) {
            p.add(i as usize, light);
        }
        let Some(lamp) = self.r.lights.sun().filter(|_| sun.0.max_comp().gt(Fx8::zero()).any()) else { return };
        let left = self.r.spots.left(Ix8::splat(lamp as i32), from, d, sun.1, Fx8::load_at(&p.found, &idx));
        let mut shining = vec![];
        for (&i, light) in gone.iter().zip(counts((sun.0 * left, sun.1))) {
            if light != V3::ZERO && !self.is_known(p.chain[i as usize], lamp) {
                let i = i as usize;
                let ray = Ray { o: p.o[i], d: p.d[i], tmin: 0.0, tmax: f32::INFINITY };
                shining.push((i, light, Sight::new(ray, p.s[i])));
            }
        }
        self.r.dim_sun(&mut self.machine, &mut shining.iter_mut().map(|s| &mut s.2).collect::<Vec<_>>());
        for (i, light, sight) in shining {
            p.add(i, light * sight.left);
        }
    }

    /// Light of lamps that paths have come upon.
    fn arrive(&mut self, p: &mut Paths, lamps: &[Glint]) {
        let at = |l: usize| &lamps[l.min(lamps.len() - 1)];
        let idx: [u32; LANES] = from_fn(|l| at(l).path);
        let from = V3x8::load_at(&p.from, &idx);
        let lit = self.r.lights.at(from, V3x8::load_at(&p.side, &idx));
        let mut found = [(V3::ZERO, 0.0); LANES];
        for (l, g) in lamps.iter().enumerate() {
            found[l] = lit.hit(l, g.lamp, p.d[g.path as usize], g.way);
        }
        let (which, pdf) = (Ix8::from_array(from_fn(|l| at(l).lamp as i32)), Fx8::from_array(found.map(|f| f.1)));
        let left = self.r.spots.left(which, from, V3x8::load_at(&p.d, &idx), pdf, Fx8::load_at(&p.found, &idx));
        let share = (mis(Fx8::load_at(&p.pdf, &idx), pdf) * left).to_array();
        for (l, g) in lamps.iter().enumerate() {
            let light = if g.cloud { g.light } else { g.light * found[l].0 };
            p.add(g.path as usize, light * share[l]);
        }
    }

    /// Light points in the air directly.
    fn light_air(&mut self, p: &Paths, motes: &[Mote]) {
        let at = |l: usize| &motes[l.min(motes.len() - 1)];
        let mut rng = Rng::new(combine(p.seed[at(0).path as usize], p.index[at(0).path as usize]));
        let lit = self.r.lights.at(V3x8::from_lanes(|l| at(l).at.p), V3x8::zero());
        let u = |k: usize| Fx8::from_array(from_fn(|l| at(l).u[k]));
        let look = lit.sample(u(0), (u(1), u(2)));
        let wide = !(look.at_lamp() | look.sun);
        let (light, d, dist, pdf) = (lit.exact(&look).to_lanes(), look.d.to_lanes(), look.dist.to_array(), look.pdf.to_array());
        for (l, m) in motes.iter().enumerate().filter(|(l, _)| pdf[*l] > 0.0) {
            let sun = look.sun.has(l);
            let passed = media::hg(m.at.g, m.d.dot(d[l]));
            // Both ways to find the sky share its light.
            let both = if wide.has(l) { pdf[l] + m.ahead.0 * passed } else { pdf[l] };
            let mut ray = m.lit(p, d[l], dist[l], light[l] * (passed / both), rng.u32());
            ray.sight.sun = sun;
            if let (true, Some(shafts)) = (sun, &self.r.shafts) {
                match shafts.lit(m.at.p, &mut rng) {
                    Some(false) => continue,
                    known => ray.sight.open = known.is_some(),
                }
            }
            self.shadows.push(ray);
        }
        if !motes.iter().any(|m| m.ahead.1) {
            return;
        }
        let d: [V3; LANES] = from_fn(|l| media::hg_sample(at(l).at.g, at(l).d, rng.f(), rng.f()));
        let [(sky, pdf), _] = lit.escape(V3x8::from_lanes(|l| d[l]), Fx8::splat(0.02), motes.len());
        let (sky, pdf) = (sky.to_lanes(), pdf.to_array());
        for (l, m) in motes.iter().enumerate().filter(|(l, m)| m.ahead.1 && sky[*l] != V3::ZERO) {
            let passed = media::hg(m.at.g, m.d.dot(d[l]));
            let share = passed / (pdf[l] + m.ahead.0 * passed);
            self.shadows.push(m.lit(p, d[l], f32::INFINITY, sky[l] * share, rng.u32()));
        }
    }
}

impl Mote {
    /// `light` that comes from `dist` away in direction `d` and is passed on
    /// along the path.
    fn lit(&self, p: &Paths, d: V3, dist: f32, light: V3, seed: u32) -> ShadowRay {
        let mut parts = [V3::ZERO; PARTS];
        parts[self.part as usize] = self.beta * self.at.weight * light;
        let turned = self.at.within.map(|w| (w, self.d.dot(d)));
        let sight = Sight { turned, ..Sight::to_light(self.at.p, d, dist, false, p.s[self.path as usize], seed) };
        ShadowRay { sight, path: self.path, light: parts }
    }
}

impl Paths {
    fn mote(&self, path: u32, at: Scatter, u: [f32; 3]) -> Mote {
        let i = path as usize;
        Mote { path, at, d: self.d[i], beta: self.beta[i], part: self.part[i], u, ahead: (0.0, false) }
    }
}

/// Power-heuristic weights for light found by following sampled directions.
fn mis(pdf: Fx8, light: Fx8) -> Fx8 {
    let (a, b) = (pdf.sq(), (light * WORTH).sq());
    a / (a + b).max(Fx8::splat(1e-30))
}
