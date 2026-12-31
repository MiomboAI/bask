//! What happens to a path between two surfaces: absorption and scattering in
//! the medium it is in, haze and smoke (see `air`), escape to the sky, arrival
//! at a lamp.

use super::air::Mote;
use super::cone::{Beside, SURE};
use super::late::ALWAYS;
use super::{work, Chain, Errand, Pane, Paths, Tracer, LANES, NOWHERE, WORTH};
use crate::matter::Sight;
use crate::media::{self, Way};
use em_base::hash::{combine, Rng};
use em_base::sampler::evenly;
use em_base::{Fx8, Ix8, V3x8, V3};
use em_geo::{Hit, Ray};
use std::array::from_fn;

/// Clear air is invisible over shorter distances, cm, and shaded in rooms and
/// under trees.
const NEAR_AIR: f32 = 2_000.0;
/// What stretches of paths have come upon, worked off in eights.
#[derive(Default)]
pub(super) struct Finds {
    /// Paths that leave the scene.
    gone: Vec<u32>,
    lamps: Vec<Glint>,
    /// Points in the air that scatter light.
    pub(super) motes: Vec<Mote>,
}

/// Light of a lamp that a path has come upon.
struct Glint {
    path: u32,
    lamp: u32,
    /// How far that is from where it was asked for, and from the lens as
    /// `Paths::way` has it.
    way: f32,
    since: f32,
    /// Of a glowing cloud what arrives; of any other lamp what would, were its
    /// radiance one.
    light: V3,
    cloud: bool,
}

impl Tracer<'_> {
    /// Everything that happens between a ray's origin and its hit.
    pub(super) fn segment(&mut self, p: &mut Paths, id: u32, hit: &Hit, wave: u32) {
        let i = id as usize;
        let (o, d) = (p.o[i], p.d[i]);
        p.steps[i] = hit.steps;
        p.work[i] += work::STEP * hit.steps;
        let mut rng = Rng::new(combine(p.seed[i] ^ p.index[i].wrapping_mul(0x9e37), 77 + wave));
        let come = p.depth[i];
        let (here, owner) = (p.way[i], p.inside[i].owner(&self.r.matter));
        let slows = owner.map_or(1.0, |m| m.slows());
        p.way[i] = here + hit.t * slows;

        if let Some(m) = owner.and_then(|m| m.interior) {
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
                    if p.is_unmet(i) {
                        // A cloudy drink or wax shows its own body.
                        p.body_share[i] = Some(V3::ONE);
                        p.body[i] = p.beta[i];
                        p.depth[i] += t;
                        p.glance[i] = p.work[i];
                        if self.errand == Errand::Glance {
                            return;
                        }
                    }
                    p.turn(i, o + d * t, media::hg_sample(m.g, d, rng.f(), rng.f()));
                    p.way[i] = here + t * slows;
                    if let Some(log) = &mut p.log {
                        log.wander(i);
                    }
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
            if let Some(h) = self.r.haze(p.is_unmet(i)) {
                let len = if hit.item == Hit::NONE { self.r.haze_ahead(h, o, d) } else { hit.t };
                let way = Way::new(h, o, d, len);
                self.haze(p, id, &way, here, wave, (pick, look), &mut rng);
                p.beta[i] = p.beta[i] * way.passes();
            }
            if let (Some(sky), true) = (&self.r.sky, hit.item != Hit::NONE && hit.t > NEAR_AIR) {
                let (gain, pass) = sky.between(d, hit.t - NEAR_AIR);
                p.add(i, p.beta[i] * gain, ALWAYS);
                p.beta[i] = p.beta[i] * pass;
            }
            self.r.clouds.cross(&Ray { o, d, tmin: 0.0, tmax: hit.t }, wave == 0, [place, pick], |c| {
                self.shows(p, i, come + c.near, come + c.far);
                let light = p.beta[i] * c.emit;
                let since = here + 0.5 * (c.near + c.far);
                match c.lamp {
                    // Nobody could ask for it before the first surface.
                    Some(lamp) if p.pdf[i] >= 0.0 => {
                        if !self.is_known(p.chain[i], lamp) {
                            self.finds.lamps.push(Glint { path: id, lamp, way: 0.0, since, light, cloud: true });
                        }
                    }
                    _ => p.add(i, light, since),
                }
                self.finds.motes.extend(c.mote.map(|at| {
                    let gone = here + (at.p - o).len();
                    p.mote(id, at, gone, look)
                }));
                p.beta[i] = p.beta[i] * c.trans;
            });
        }

        if p.is_unmet(i) {
            p.depth[i] += hit.t.min(1e7);
        }
        if hit.item == Hit::NONE {
            self.shows(p, i, 1e7, 1e7);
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
            self.shows(p, i, come + hit.t, come + hit.t);
            let drawn = p.beside[i] == Beside::Lens && self.r.bokeh.darkens(hit.item);
            if !drawn && !self.is_known(p.chain[i], l) {
                let way = (o + d * hit.t - p.from[i]).len();
                self.finds.lamps.push(Glint { path: id, lamp: l, way, since: p.way[i], light: p.beta[i], cloud: false });
            }
            // Beside its light nobody sees what a lamp is made of. But where light is seen
            // on its way, lamps go out.
            if p.log.is_none() || self.r.scene.items[hit.item as usize].off_camera {
                return;
            }
        }
        let material = self.r.matter.material_at(hit) as usize;
        p.work[i] += work::LOOK * self.r.matter.looks[material];
        self.arrived[material].push(id);
    }

    /// Path `i` comes upon something so far on its way, or somewhere between two
    /// distances, before it has met a rough surface.
    fn shows(&self, p: &mut Paths, i: usize, near: f32, far: f32) {
        if p.is_unmet(i) {
            let straight = p.beside[i] == Beside::Lens;
            p.disc[i] = p.disc[i].min(if straight { self.r.view.disc(p.d[i], near, far) } else { self.image(p, i, far) });
        }
    }

    /// Radius of the smallest blur disc that a thing may have which path `i` has come
    /// upon by way of a mirror or a clear body. Its image is no nearer than that is, nor
    /// further away than the thing itself, whichever way they are curved: only
    /// what gathers light throws one before itself, and close by.
    pub(super) fn image(&self, p: &Paths, i: usize, way: f32) -> f32 {
        let Pane { d, way: first, .. } = p.pane[i];
        self.r.view.disc(d, first.min(way), way)
    }

    /// Has the light of a lamp that ends a path been counted beforehand?
    fn is_known(&self, chain: Chain, lamp: u32) -> bool {
        match chain {
            Chain::Crossed => true,
            Chain::Past(item) => self.r.caustics.owns(lamp, item),
            Chain::Shone => self.r.lights.sun() == Some(lamp),
            Chain::Seen | Chain::Wide => false,
        }
    }

    /// Collect the light that `segment` has found.
    pub(super) fn collect(&mut self, p: &mut Paths) {
        let mut finds = std::mem::take(&mut self.finds);
        finds.gone.chunks(LANES).for_each(|gone| self.escape(p, gone));
        finds.lamps.chunks(LANES).for_each(|lamps| self.arrive(p, lamps));
        // Those that ask for the same lights go together.
        finds.motes.sort_by_key(|m| m.asks);
        for alike in finds.motes.chunk_by(|a, b| a.asks == b.asks) {
            alike.chunks(LANES).for_each(|motes| self.light_air(p, motes));
        }
        finds.gone.clear();
        finds.lamps.clear();
        finds.motes.clear();
        self.finds = finds;
    }

    /// Light from outside that paths leave towards.
    fn escape(&mut self, p: &mut Paths, gone: &[u32]) {
        let idx: [u32; LANES] = from_fn(|l| gone[l.min(gone.len() - 1)]);
        let (from, d) = (V3x8::load_at(&p.from, &idx), V3x8::load_at(&p.d, &idx));
        let lit = self.r.lights.at(from, &p.facing(&idx));
        let split = p.split_sun(&idx);
        let (rest, _) = lit.without_sun(split);
        let wide = Fx8::load_at(&p.spread, &idx) + Fx8::load_at(&p.fan, &idx);
        let (beta, pdf) = (V3x8::load_at(&p.beta, &idx), Fx8::load_at(&p.pdf, &idx));
        let counts = |(light, chance): (V3x8, Fx8)| (beta * light * mis(pdf, chance)).to_lanes();
        let sky = counts(rest.sky(d, wide * 2.0, gone.len()));
        gone.iter().zip(sky).for_each(|(i, light)| p.add(*i as usize, light, ALWAYS));
        self.note_all(p, &idx, &sky[..gone.len()], Fx8::zero());
        let Some(lamp) = self.r.lights.sun() else { return };
        let (light, [pdf, matte]) = lit.sun(lamp, d, split);
        if !light.max_comp().gt(Fx8::zero()).any() {
            return;
        }
        let left = self.r.spots.left(Ix8::splat(lamp as i32), from, d, matte, Fx8::load_at(&p.found, &idx));
        let drawn = self.set.sun_aside || self.r.bokeh.draws_sun();
        let aside = |i: usize| drawn && p.beside[i] == Beside::Lens;
        let mut shining = vec![];
        for (l, (&i, light)) in gone.iter().zip(counts((light * left, pdf))).enumerate() {
            let i = i as usize;
            if light != V3::ZERO && !self.is_known(p.chain[i], lamp) && !aside(i) {
                let ray = Ray { o: p.o[i], d: p.d[i], tmin: 0.0, tmax: f32::INFINITY };
                shining.push((l, light, Sight::new(ray, p.s[i])));
            }
        }
        self.r.dim_sun(&mut self.machine, &mut shining.iter_mut().map(|s| &mut s.2).collect::<Vec<_>>());
        let mut sun = [V3::ZERO; LANES];
        for (l, light, sight) in shining {
            sun[l] = light * sight.left;
            p.add(gone[l] as usize, sun[l], ALWAYS);
        }
        self.note_all(p, &idx, &sun[..gone.len()], Fx8::zero());
    }

    /// Light of lamps that paths have come upon.
    fn arrive(&mut self, p: &mut Paths, lamps: &[Glint]) {
        let at = |l: usize| &lamps[l.min(lamps.len() - 1)];
        let idx: [u32; LANES] = from_fn(|l| at(l).path);
        let from = V3x8::load_at(&p.from, &idx);
        let (lit, _) = self.r.lights.at(from, &p.facing(&idx)).without_sun(p.split_sun(&idx));
        let mut found = [(V3::ZERO, [0.0; 2]); LANES];
        for (l, g) in lamps.iter().enumerate() {
            found[l] = lit.hit(l, g.lamp, p.d[g.path as usize], g.way);
        }
        let which = Ix8::from_array(from_fn(|l| at(l).lamp as i32));
        let [pdf, matte] = [0, 1].map(|k| Fx8::from_array(found.map(|f| f.1[k])));
        let left = self.r.spots.left(which, from, V3x8::load_at(&p.d, &idx), matte, Fx8::load_at(&p.found, &idx));
        let share = (mis(Fx8::load_at(&p.pdf, &idx), pdf) * left).to_array();
        let mut seen = [V3::ZERO; LANES];
        for (l, g) in lamps.iter().enumerate() {
            let light = if g.cloud { g.light } else { g.light * found[l].0 } * share[l];
            p.add(g.path as usize, light, g.since);
            // Clouds glow all over and hardly anywhere more than elsewhere.
            seen[l] = if g.cloud { V3::ZERO } else { light };
        }
        let near = Fx8::from_array(from_fn(|l| at(l).way.max(1e-6))).recip();
        self.note_all(p, &idx, &seen[..lamps.len()], near);
    }
}

/// Power-heuristic weights for light found by following sampled directions.
pub(super) fn mis(pdf: Fx8, light: Fx8) -> Fx8 {
    let (a, b) = (pdf.sq(), (light * WORTH).sq());
    a / (a + b).max(Fx8::splat(1e-30))
}
