//! What happens to a path between two surfaces: absorption and scattering in
//! the medium it is in, haze, smoke, escape to the sky, arrival at a lamp.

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
const AIR: u32 = 8;

/// What stretches of paths have come upon, worked off in eights.
#[derive(Default)]
pub(super) struct Finds {
    /// Paths that leave the scene.
    gone: Vec<u32>,
    /// Paths that end on a lamp: which, and how far from where it was asked for.
    lamps: Vec<(u32, u32, f32)>,
    /// Points in the air that scatter light.
    motes: Vec<Mote>,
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
                    p.pdf[i] = -1.0;
                    p.chain[i] = Chain::Seen;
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
                let n = if wave == 0 { AIR } else { 1 };
                let mut pass = V3::ONE;
                for k in 0..n {
                    let (tr, s) = media::haze(h, o, d, len, (k as f32 + (pick + k as f32 * 0.618).fract()) / n as f32);
                    if let (Some(at), true) = (s, wave < 3) {
                        let look = look.map(|u: f32| (u + k as f32 * 0.755).fract());
                        self.finds.motes.push(p.mote(id, Scatter { weight: at.weight / n as f32, ..at }, look));
                    }
                    pass = tr;
                }
                p.beta[i] = p.beta[i] * pass;
            }
            if let (Some(sky), true) = (&self.r.sky, hit.item != Hit::NONE && hit.t > NEAR_AIR) {
                let (gain, pass) = sky.between(d, hit.t - NEAR_AIR);
                p.add(i, p.beta[i] * gain);
                p.beta[i] = p.beta[i] * pass;
            }
            self.r.clouds.cross(&Ray { o, d, tmin: 0.0, tmax: hit.t }, wave == 0, [place, pick], |c| {
                p.add(i, p.beta[i] * c.emit);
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
                self.finds.lamps.push((id, l, (o + d * hit.t - p.from[i]).len()));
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
        let [sky, sun] = lit.escape(d, Fx8::load_at(&p.spread, &idx) * 2.0, gone.len());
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

    /// Light of lamps that paths end on.
    fn arrive(&mut self, p: &mut Paths, lamps: &[(u32, u32, f32)]) {
        let at = |l: usize| lamps[l.min(lamps.len() - 1)];
        let idx: [u32; LANES] = from_fn(|l| at(l).0);
        let from = V3x8::load_at(&p.from, &idx);
        let lit = self.r.lights.at(from, V3x8::load_at(&p.side, &idx));
        let mut found = [(V3::ZERO, 0.0); LANES];
        for (l, &(i, lamp, t)) in lamps.iter().enumerate() {
            found[l] = lit.hit(l, lamp, p.d[i as usize], t);
        }
        let (which, pdf) = (Ix8::from_array(from_fn(|l| at(l).1 as i32)), Fx8::from_array(found.map(|f| f.1)));
        let left = self.r.spots.left(which, from, V3x8::load_at(&p.d, &idx), pdf, Fx8::load_at(&p.found, &idx));
        let share = (mis(Fx8::load_at(&p.pdf, &idx), pdf) * left).to_array();
        for (l, &(i, ..)) in lamps.iter().enumerate() {
            let i = i as usize;
            p.add(i, p.beta[i] * found[l].0 * share[l]);
        }
    }

    /// Light points in the air directly.
    fn light_air(&mut self, p: &Paths, motes: &[Mote]) {
        let at = |l: usize| &motes[l.min(motes.len() - 1)];
        let lit = self.r.lights.at(V3x8::from_lanes(|l| at(l).at.p), V3x8::zero());
        let u = |k: usize| Fx8::from_array(from_fn(|l| at(l).u[k]));
        let look = lit.sample(u(0), (u(1), u(2)));
        let (light, d, dist, pdf) = (lit.exact(&look).to_lanes(), look.d.to_lanes(), look.dist.to_array(), look.pdf.to_array());
        for (l, m) in motes.iter().enumerate().filter(|(l, _)| pdf[*l] > 0.0) {
            let i = m.path as usize;
            let mut parts = [V3::ZERO; PARTS];
            let cos = m.d.dot(d[l]);
            parts[m.part as usize] = m.beta * m.at.weight * light[l] * (media::hg(m.at.g, cos) / pdf[l]);
            let sun = look.sun.bits() >> l & 1 == 1;
            let seed = combine(p.seed[i], p.index[i]);
            let turned = m.at.within.map(|w| (w, cos));
            let mut sight = Sight { turned, ..Sight::to_light(m.at.p, d[l], dist[l], sun, p.s[i], seed) };
            if let (true, Some(shafts)) = (sun, &self.r.shafts) {
                match shafts.lit(m.at.p, &mut Rng::new(combine(seed, l as u32))) {
                    Some(false) => continue,
                    known => sight.open = known.is_some(),
                }
            }
            self.shadows.push(ShadowRay { sight, path: m.path, light: parts });
        }
    }
}

impl Paths {
    fn mote(&self, path: u32, at: Scatter, u: [f32; 3]) -> Mote {
        let i = path as usize;
        Mote { path, at, d: self.d[i], beta: self.beta[i], part: self.part[i], u }
    }
}

/// Power-heuristic weights for light found by following sampled directions.
fn mis(pdf: Fx8, light: Fx8) -> Fx8 {
    let (a, b) = (pdf.sq(), (light * WORTH).sq());
    pdf.lt(Fx8::zero()).select(Fx8::one(), a / (a + b).max(Fx8::splat(1e-30)))
}
