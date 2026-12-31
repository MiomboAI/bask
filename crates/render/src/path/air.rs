//! Light that paths collect in the air between two surfaces: from haze, clouds
//! and smoke that sky and lamps light up, and from sunbeams.

use super::cone::Beside;
use super::late::{since, ALWAYS};
use super::settle::all_over;
use super::shadow::ShadowRay;
use super::{told_apart, Errand, Paths, Store, Tracer, LANES};
use crate::airlight::Grid;
use crate::frame::{Part, Settings};
use crate::lights::Facing;
use crate::matter::{Goal, Sight};
use crate::media::{Medium, Phase, Scatter, Way, Within, ARRIVES};
use crate::prepare::Prepared;
use em_base::hash::{combine, Rng};
use em_base::sampler::evenly;
use em_base::{Fx8, Mx8, V3x8, V3};
use std::array::from_fn;
use std::ops::Range;

/// Points in the haze that are lit on the way from the lens, and how many if
/// sun or sky are looked after apart from them.
const POINTS: f32 = 4.0;
const FEWER: f32 = 2.0;
/// Share of the light that haze takes on the way when that many are worth
/// their while.
const DENSE: f32 = 0.1;
/// After so many waves only one point in some is lit, for all of them, and so
/// it is for glances.
const EARLY: u32 = 3;
const RARE: f32 = 0.25;

/// Which lights a point in the air still has to be asked about.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Asks {
    All,
    /// All but the sun: `Shafts` knows about that.
    Sunless,
    /// Sky and windows: here `Airlight` does not know.
    Outside,
    /// Lamps: of sky and windows it does.
    Lamps,
}

/// A point in the air that scatters light towards where a path came from.
pub(super) struct Mote {
    path: u32,
    at: Scatter,
    /// How far that is from the lens, as `Paths::way` counts.
    way: f32,
    /// Direction of the path and what it carried, into which parts of the picture.
    d: V3,
    beta: V3,
    body_share: Option<V3>,
    /// Random numbers that pick a point on a light.
    u: [f32; 3],
    /// Looks ahead for each one at a light, on average, and here. From ahead
    /// haze passes on most.
    ahead: (f32, bool),
    pub(super) asks: Asks,
}

/// A point in the haze where paths from the lens will ask for `voxel`, at
/// shutter time `s`.
#[derive(Clone)]
pub(crate) struct Aired {
    pub p: V3,
    /// Of the line of sight on which it lies.
    pub within: Within,
    pub s: f32,
    pub voxel: u32,
}

/// What `Airlight` will be asked: some paths go ahead, all over the picture.
/// These are the ones `which`.
pub(crate) fn air_ahead(r: &Prepared, set: &Settings, grid: &Grid, which: Range<usize>) -> Vec<Aired> {
    let Some(h) = &r.scene.haze else { return vec![] };
    // The same ones for every frame.
    let set = Settings { seed: 0xa19, ..set.clone() };
    let tracer = Tracer::new(r, &set, Errand::Scout(Store::Airlight));
    let mut p = Paths::new(which.len());
    tracer.start(&mut p, &all_over(&set, which));
    let mut out = Vec::with_capacity(p.o.len() * LANES);
    for i in 0..p.o.len() {
        let hit = tracer.meet(&mut p, i);
        let len = if hit.t.is_finite() { hit.t } else { r.haze_ahead(h, p.o[i], p.d[i]) };
        let way = Way::new(h, p.o[i], p.d[i], len);
        if !way.has_depth() {
            continue;
        }
        let mut rng = Rng::new(combine(p.seed[i], p.index[i]));
        let (t, near) = way.positions(along(&mut rng));
        let at_v = way.at(t);
        let u: [Fx8; 3] = from_fn(|_| Fx8::from_array(from_fn(|_| rng.f())));
        let voxels = grid.locate8(at_v, t, u);
        let at = at_v.to_lanes();
        for (l, voxel) in voxels.into_iter().enumerate() {
            if let Some(voxel) = voxel {
                out.push(Aired { p: at[l], within: way.within(near.lane(l), r.haze_high()), s: p.s[i], voxel });
            }
        }
    }
    out
}

/// Light from outside, but for the sun, that haze sends on towards the lens
/// from some places, for all that it scatters. Each place brings a handful of
/// points from which to look around.
pub(crate) fn lit_air(r: &Prepared, set: &Settings, places: &[Vec<Aired>]) -> Vec<V3> {
    let (Some(h), eye) = (&r.scene.haze, r.view.eye()) else { return vec![] };
    let mut tracer = Tracer::new(r, set, Errand::Place(Store::Airlight));
    let mut p = Paths::new(places.iter().map(|a| a.len()).sum());
    let mut motes = Vec::with_capacity(p.o.len());
    for a in places {
        for (k, a) in a.iter().enumerate() {
            let i = motes.len();
            (p.seed[i], p.index[i], p.s[i]) = (combine(a.voxel, 0xa19), k as u32, a.s);
            p.turn(i, a.p, (a.p - eye).norm());
            let [_, _, look @ ..] = evenly(p.seed[i], p.index[i]);
            let at = Scatter { p: a.p, weight: V3::ONE, phase: Phase::of_haze(h), within: Some(a.within) };
            motes.push(Mote { ahead: (1.0, true), asks: Asks::Outside, ..p.mote(i as u32, at, 0.0, look) });
        }
    }
    motes.chunks(LANES).for_each(|m| tracer.light_air(&p, m));
    tracer.resolve_shadows(&mut p);
    let mut light = p.light[Part::Air as usize].iter();
    places.iter().map(|a| light.by_ref().take(a.len()).fold(V3::ZERO, |s, l| s + *l) / a.len() as f32).collect()
}

/// Eight numbers in [0, 1), one in every eighth.
fn along(rng: &mut Rng) -> Fx8 {
    Fx8::from_array(from_fn(|k| (k as f32 + rng.f()) * ((1.0 - 1e-6) / LANES as f32)))
}

impl Tracer<'_> {
    /// Light the haze on the way that path `id` takes, which has come `gone` before.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn haze(&mut self, p: &mut Paths, id: u32, way: &Way, gone: f32, wave: u32, (pick, look): (f32, [f32; 3]), rng: &mut Rng) {
        // Scouts bring no light home, and empty haze segments scatter nothing.
        if matches!(self.errand, Errand::Scout(_)) || !way.has_depth() {
            return;
        }
        // Still as the lens sees it.
        let seen = p.is_unmet(id as usize);
        let mut asks = Asks::All;
        let has_shafts = seen && self.r.shafts.is_some();
        let has_airlight = seen && p.beside[id as usize] == Beside::Lens && !self.r.airlight.is_empty();
        if has_shafts || has_airlight {
            // Sunbeams and diffuse daylight integrate independent light sources
            // along the same segment, so sharing the stratified sample avoids
            // evaluating wisp noise and optical-depth inversion twice per ray.
            let samples = way.points_at(along(rng));
            if has_shafts {
                self.sunbeams(p, id, way, samples, rng);
                asks = Asks::Sunless;
            }
            if has_airlight {
                self.daylight(p, id, way, samples, rng);
                if !self.r.lights.has_lamps() {
                    return;
                }
                asks = Asks::Lamps;
            }
        }
        let most = if asks != Asks::All { FEWER } else if seen { POINTS } else { 1.0 };
        let often = if wave < EARLY { self.often() } else { RARE };
        let points = ((1.0 - way.passes().luma()) / DENSE).min(1.0) * most * often;
        let (n, share) = (points.ceil(), points.min(1.0));
        if rng.f() >= share {
            return;
        }
        let place = |k: usize| (k as f32 + (pick + k as f32 * 0.618).fract()) / n;
        let (t, at, weight, near) = way.points_at(Fx8::from_array(from_fn(place)).min(Fx8::splat(1.0 - 1e-6)));
        // Any of them may look ahead for all: what they see differs.
        let ahead = if asks == Asks::Lamps { n } else { rng.f() * n } as usize;
        for k in 0..n as usize {
            let at = Scatter { p: at.lane(k), weight: weight.lane(k) / (n * share), phase: way.phase, within: Some(way.within(near.lane(k), self.r.haze_high())) };
            let look = look.map(|u: f32| (u + k as f32 * 0.755).fract());
            self.finds.motes.push(Mote { ahead: (1.0 / n, k == ahead), asks, ..p.mote(id, at, gone + t.lane(k), look) });
        }
    }

    /// How often light in the haze is asked for.
    fn often(&self) -> f32 {
        if self.errand == Errand::Glance { RARE } else { 1.0 }
    }

    /// Read how much light from outside the haze gets on the way from the lens,
    /// and ask for it at one of the places where that is not known.
    fn daylight(&mut self, p: &mut Paths, id: u32, way: &Way, (t, at, weight, near): (Fx8, V3x8, V3x8, Fx8), rng: &mut Rng) {
        let i = id as usize;
        let gone = (p.o[i] - p.from[i]).len();
        let u: [Fx8; 3] = from_fn(|_| Fx8::from_array(from_fn(|_| rng.f())));
        let found = self.r.airlight.at8(at, t + gone, u);
        let (at_lanes, w_lanes) = (at.to_lanes(), weight.to_lanes());
        let (mut light, mut unknown) = (V3::ZERO, [0.0; LANES]);
        for (l, (known, unknown)) in found.into_iter().zip(&mut unknown).enumerate() {
            let weight = w_lanes[l] * (1.0 / LANES as f32);
            match known {
                Some(known) => light += weight * known,
                None => *unknown = weight.luma(),
            }
        }
        p.add(i, p.beta[i] * light, ALWAYS);
        let often = self.often();
        if let Some((l, share)) = one_of(&unknown, rng.f() / often) {
            let at = Scatter { p: at_lanes[l], weight: w_lanes[l] / (LANES as f32 * share * often), phase: way.phase, within: Some(way.within(near.lane(l), self.r.haze_high())) };
            let look = from_fn(|_| rng.f());
            self.finds.motes.push(Mote { ahead: (1.0, true), asks: Asks::Outside, ..p.mote(id, at, ALWAYS, look) });
        }
    }

    /// Look for the sun all along a way, and ask how much of it gets to one of
    /// the places where it shines.
    fn sunbeams(&mut self, p: &Paths, id: u32, way: &Way, (_, at, weight, near): (Fx8, V3x8, V3x8, Fx8), rng: &mut Rng) {
        let Some(shafts) = &self.r.shafts else { return };
        let mut u = || Fx8::from_array(from_fn(|_| rng.f()));
        let (known, vis) = shafts.lit(&self.r.matter.world, at, (u(), u()));
        let w_all = weight.luma();
        let counts = (known.select(vis, Fx8::one()) * w_all).to_array();
        let sum_eff: f32 = counts.iter().sum();
        if sum_eff <= 0.0 {
            return;
        }
        // Match binary Shafts' ~min(1, 8 * avg_vis) firing rate in deep shade
        // so heavily occluded haze does not push extra shadow/transmittance rays.
        let sum_all: f32 = w_all.to_array().iter().sum();
        let keep = (sum_eff / sum_all.max(1e-30) * LANES as f32).min(1.0);
        if keep < 1.0 && rng.f() >= keep {
            return;
        }
        let Some((k, share)) = one_of(&counts, rng.f()) else { return };
        let vis_k = if known.has(k) { vis.lane(k) } else { 1.0 };
        let at = Scatter { p: at.lane(k), weight: weight.lane(k) * (vis_k / (LANES as f32 * share * keep)), phase: way.phase, within: Some(way.within(near.lane(k), self.r.haze_high())) };
        let mote = p.mote(id, at, ALWAYS, [0.0; 3]);
        let light = shafts.lux * way.phase.of(mote.d.dot(shafts.dir));
        let ray = mote.lit(p, (shafts.dir, f32::INFINITY, Goal::Sun), light, rng.u32());
        self.shadows.push(ShadowRay { sight: Sight { open: known.has(k), ..ray.sight }, ..ray });
    }

    /// Ask for sunlight that has wandered about in the haze before it comes to
    /// some points there. It comes from all around the sun, so what hides that
    /// does not keep it off.
    fn wandered(&mut self, p: &Paths, motes: &[Mote], rngs: &mut [Rng; LANES]) {
        let Some(shafts) = &self.r.shafts else { return };
        for (l, m) in motes.iter().enumerate() {
            let Some(within) = m.at.within.filter(|w| !matches!(w.of, Medium::Cloud(_))) else { continue };
            let Some(h) = self.r.haze(within.of == Medium::Haze) else { return };
            let way = Way::new(h, m.at.p, shafts.dir, self.r.haze_ahead(h, m.at.p, shafts.dir));
            let light = shafts.lux * way.detours(Phase::wandered, within, m.d.dot(shafts.dir));
            let d = Phase::dust(ARRIVES).sample(shafts.dir, rngs[l].f(), rngs[l].f());
            let ray = m.lit(p, (d, f32::INFINITY, Goal::Sky), light, rngs[l].u32());
            self.shadows.push(ShadowRay { sight: Sight { aired: true, turned: None, ..ray.sight }, ..ray });
        }
    }

    /// Light points in the air directly; all ask for the same. Each lane owns
    /// its own random stream so a place's light never depends on which others
    /// share its packet.
    pub(super) fn light_air(&mut self, p: &Paths, motes: &[Mote]) {
        let at = |l: usize| &motes[l.min(motes.len() - 1)];
        let mut rngs: [Rng; LANES] = from_fn(|l| {
            let m = at(l);
            Rng::new(combine(combine(p.seed[m.path as usize], p.index[m.path as usize]), m.u[0].to_bits()))
        });
        if at(0).asks != Asks::Lamps {
            self.wandered(p, motes, &mut rngs);
        }
        let places = V3x8::from_lanes(|l| at(l).at.p);
        let asks = at(0).asks;
        let around = Facing::matte(V3x8::zero());
        let lit = if asks == Asks::Lamps { self.r.lights.lamps_at(places, &around) } else { self.r.lights.at(places, &around) };
        let lit = lit.sunless(Mx8::splat(asks != Asks::All));
        let u = |k: usize| Fx8::from_array(from_fn(|l| at(l).u[k]));
        let look = lit.sample(u(0), (u(1), u(2)));
        let counts = !look.at_lamp() | Mx8::splat(asks != Asks::Outside);
        let wide = !look.at_lamp() & look.from_afar();
        let (known, shone) = match &self.r.shafts {
            Some(s) if look.sun.any() => s.lit(
                &self.r.matter.world,
                places,
                (Fx8::from_array(from_fn(|l| rngs[l].f())), Fx8::from_array(from_fn(|l| rngs[l].f()))),
            ),
            _ => (Mx8::splat(false), Fx8::zero()),
        };
        let (light, d, dist, pdf) = (lit.exact(&look).to_lanes(), look.d.to_lanes(), look.dist.to_array(), look.pdf.to_array());
        for (l, m) in motes.iter().enumerate().filter(|(l, _)| pdf[*l] > 0.0 && counts.has(*l)) {
            let known = look.sun.has(l) && known.has(l);
            let vis = if known { shone.lane(l) } else { 1.0 };
            if vis <= 0.0 {
                continue;
            }
            let passed = m.at.phase.of(m.d.dot(d[l]));
            // Both ways to find the sky share its light.
            let both = if wide.has(l) { pdf[l] + m.ahead.0 * passed } else { pdf[l] };
            let ray = m.lit(p, (d[l], dist[l], look.goal(l)), light[l] * (vis * passed / both), rngs[l].u32());
            self.shadows.push(ShadowRay { sight: Sight { open: known, ..ray.sight }, ..ray });
        }
        if !motes.iter().any(|m| m.ahead.1) {
            return;
        }
        let d: [V3; LANES] = from_fn(|l| at(l).at.phase.sample(at(l).d, rngs[l].f(), rngs[l].f()));
        // Match the coarsest already-painted dome map (256 around, ~0.0245 rad)
        // so diffuse haze scattering reuses level-0 tiles rather than painting
        // a finer cloud level across the whole hemisphere.
        let (sky, pdf) = lit.sky(V3x8::from_lanes(|l| d[l]), Fx8::splat(0.025), motes.len());
        let (sky, pdf) = (sky.to_lanes(), pdf.to_array());
        for (l, m) in motes.iter().enumerate().filter(|(l, m)| m.ahead.1 && sky[*l] != V3::ZERO) {
            let passed = m.at.phase.of(m.d.dot(d[l]));
            let share = passed / (pdf[l] + m.ahead.0 * passed);
            self.shadows.push(m.lit(p, (d[l], f32::INFINITY, Goal::Sky), sky[l] * share, rngs[l].u32()));
        }
    }
}

impl Mote {
    /// `light` that comes from `goal`, `dist` away in direction `d`, and is
    /// passed on along the path.
    fn lit(&self, p: &Paths, (d, dist, goal): (V3, f32, Goal), light: V3, seed: u32) -> ShadowRay {
        let parts = told_apart(self.body_share, self.beta * self.at.weight * light);
        let turned = self.at.within.map(|w| (w, self.d.dot(d)));
        let sight = Sight { turned, ..Sight::to_light(self.at.p, d, dist, goal, p.s[self.path as usize], seed) };
        ShadowRay { sight, path: self.path, light: parts, way: since(goal, self.way, dist, 1.0), edge: false, shift: None }
    }
}

impl Paths {
    pub(super) fn mote(&self, path: u32, at: Scatter, way: f32, u: [f32; 3]) -> Mote {
        let i = path as usize;
        Mote { path, at, way, d: self.d[i], beta: self.beta[i], body_share: self.body_share[i], u, ahead: (0.0, false), asks: Asks::All }
    }
}

/// One of eight things, chosen by their weights, and its share of them. None
/// if `chance` is above one.
fn one_of(weights: &[f32; LANES], chance: f32) -> Option<(usize, f32)> {
    if chance >= 1.0 {
        return None;
    }
    let all: f32 = weights.iter().sum();
    let mut left = chance * all;
    let k = (0..LANES).filter(|&k| weights[k] > 0.0).find(|&k| { left -= weights[k]; left <= 0.0 })?;
    Some((k, weights[k] / all))
}
