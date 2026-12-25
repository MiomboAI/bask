//! Light that paths collect in the air between two surfaces: from haze, clouds
//! and smoke that sky and lamps light up, and from sunbeams.

use super::shadow::ShadowRay;
use super::{Paths, Tracer, LANES};
use crate::frame::{Part, PARTS};
use crate::matter::{Goal, Sight};
use crate::media::{self, Scatter, Way};
use em_base::hash::{combine, Rng};
use em_base::{Fx8, Mx8, V3x8, V3};
use std::array::from_fn;

/// Points in the haze that are lit on the way from the lens, and how many if
/// the sun is looked after apart from them.
const POINTS: f32 = 4.0;
const SUNLESS: f32 = 2.0;
/// Share of the light that haze takes on the way when that many are worth
/// their while.
const DENSE: f32 = 0.1;
/// After so many waves only one point in some is lit, for all of them.
const EARLY: u32 = 3;
const RARE: f32 = 0.25;

/// A point in the air that scatters light towards where a path came from.
pub(super) struct Mote {
    path: u32,
    at: Scatter,
    /// Direction of the path and what it carried, into which part of the picture.
    d: V3,
    beta: V3,
    part: Part,
    /// Random numbers that pick a point on a light.
    u: [f32; 3],
    /// Looks ahead for each one at a light, on average, and here. From ahead
    /// haze passes on most.
    ahead: (f32, bool),
    /// The sun has been asked for already.
    sunless: bool,
}

impl Tracer<'_> {
    /// Light the haze on the way that path `id` takes.
    pub(super) fn haze(&mut self, p: &Paths, id: u32, way: &Way, wave: u32, (pick, look): (f32, [f32; 3]), rng: &mut Rng) {
        // Still as the lens sees it.
        let seen = p.part[id as usize] == Part::Air;
        let sunless = seen && self.r.shafts.is_some();
        if sunless {
            self.sunbeams(p, id, way, rng);
        }
        let most = if sunless { SUNLESS } else if seen { POINTS } else { 1.0 };
        let points = ((1.0 - way.passes().luma()) / DENSE).min(1.0) * most * if wave < EARLY { 1.0 } else { RARE };
        let (n, share) = (points.ceil(), points.min(1.0));
        if rng.f() >= share {
            return;
        }
        let place = |k: usize| (k as f32 + (pick + k as f32 * 0.618).fract()) / n;
        let (t, weight) = way.points(Fx8::from_array(from_fn(place)).min(Fx8::splat(1.0 - 1e-6)));
        let at = way.at(t);
        for k in 0..n as usize {
            let at = Scatter { p: at.lane(k), weight: weight.lane(k) / (n * share), g: way.g, within: None };
            let look = look.map(|u: f32| (u + k as f32 * 0.755).fract());
            self.finds.motes.push(Mote { ahead: (1.0 / n, k == 0), sunless, ..p.mote(id, at, look) });
        }
    }

    /// Look for the sun all along a way, and ask how much of it gets to one of
    /// the places where it shines.
    fn sunbeams(&mut self, p: &Paths, id: u32, way: &Way, rng: &mut Rng) {
        let Some(shafts) = &self.r.shafts else { return };
        let mut u = || Fx8::from_array(from_fn(|_| rng.f()));
        let (t, weight) = way.points((Fx8::from_array(from_fn(|k| k as f32)) + u()) * ((1.0 - 1e-6) / LANES as f32));
        let at = way.at(t);
        let (known, lit) = shafts.lit(&self.r.matter.world, at, (u(), u()));
        let counts = (lit | !known).select(weight.luma(), Fx8::zero()).to_array();
        let all: f32 = counts.iter().sum();
        let mut left = rng.f() * all;
        let Some(k) = (0..LANES).filter(|&k| counts[k] > 0.0).find(|&k| { left -= counts[k]; left <= 0.0 }) else { return };
        let at = Scatter { p: at.lane(k), weight: weight.lane(k) * (all / (counts[k] * LANES as f32)), g: way.g, within: None };
        let mote = p.mote(id, at, [0.0; 3]);
        let light = shafts.lux * media::hg(way.g, mote.d.dot(shafts.dir));
        let ray = mote.lit(p, (shafts.dir, f32::INFINITY, Goal::Sun), light, rng.u32());
        self.shadows.push(ShadowRay { sight: Sight { open: known.has(k), ..ray.sight }, ..ray });
    }

    /// Light points in the air directly.
    pub(super) fn light_air(&mut self, p: &Paths, motes: &[Mote]) {
        let at = |l: usize| &motes[l.min(motes.len() - 1)];
        let mut rng = Rng::new(combine(p.seed[at(0).path as usize], p.index[at(0).path as usize]));
        let places = V3x8::from_lanes(|l| at(l).at.p);
        let sunless = Mx8::from_bits((0..LANES).fold(0, |m, l| m | (at(l).sunless as u32) << l));
        let lit = self.r.lights.at(places, V3x8::zero()).sunless(sunless);
        let u = |k: usize| Fx8::from_array(from_fn(|l| at(l).u[k]));
        let look = lit.sample(u(0), (u(1), u(2)));
        let wide = !look.at_lamp();
        let (known, shone) = match &self.r.shafts {
            Some(s) if look.sun.any() => s.lit(&self.r.matter.world, places, [0; 2].map(|_| Fx8::from_array(from_fn(|_| rng.f()))).into()),
            _ => (Mx8::splat(false), Mx8::splat(false)),
        };
        let (light, d, dist, pdf) = (lit.exact(&look).to_lanes(), look.d.to_lanes(), look.dist.to_array(), look.pdf.to_array());
        for (l, m) in motes.iter().enumerate().filter(|(l, _)| pdf[*l] > 0.0) {
            let known = look.sun.has(l) && known.has(l);
            if known && !shone.has(l) {
                continue;
            }
            let passed = media::hg(m.at.g, m.d.dot(d[l]));
            // Both ways to find the sky share its light.
            let both = if wide.has(l) { pdf[l] + m.ahead.0 * passed } else { pdf[l] };
            let ray = m.lit(p, (d[l], dist[l], look.goal(l)), light[l] * (passed / both), rng.u32());
            self.shadows.push(ShadowRay { sight: Sight { open: known, ..ray.sight }, ..ray });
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
            self.shadows.push(m.lit(p, (d[l], f32::INFINITY, Goal::Else), sky[l] * share, rng.u32()));
        }
    }
}

impl Mote {
    /// `light` that comes from `goal`, `dist` away in direction `d`, and is
    /// passed on along the path.
    fn lit(&self, p: &Paths, (d, dist, goal): (V3, f32, Goal), light: V3, seed: u32) -> ShadowRay {
        let mut parts = [V3::ZERO; PARTS];
        parts[self.part as usize] = self.beta * self.at.weight * light;
        let turned = self.at.within.map(|w| (w, self.d.dot(d)));
        let sight = Sight { turned, ..Sight::to_light(self.at.p, d, dist, goal, p.s[self.path as usize], seed) };
        ShadowRay { sight, path: self.path, light: parts }
    }
}

impl Paths {
    pub(super) fn mote(&self, path: u32, at: Scatter, u: [f32; 3]) -> Mote {
        let i = path as usize;
        Mote { path, at, d: self.d[i], beta: self.beta[i], part: self.part[i], u, ahead: (0.0, false), sunless: false }
    }
}
