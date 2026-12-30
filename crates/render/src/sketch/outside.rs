//! What stands outside of windows, in the light that there is: from the sun, from the sky
//! as far as each surface sees it, and from what stands beside it.

use super::lamps::{at_sun, shone, Shadows};
use super::meet::Bunch;
use super::places::Pair;
use super::sides::Sides;
use super::MIDDLE;
use crate::bodies::Inside;
use crate::media::offsets;
use crate::prepare::Prepared;
use em_base::sampler::{cosine, plain};
use em_base::{Fx8, Ix8, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Rays};
use std::array::from_fn;

/// Surfaces that a ray may meet where they are cut out, as leaves are.
const HOLES: usize = 3;
/// Footprints of these rays grow by this much per cm.
const SPREAD: f32 = 0.15;

/// What a ray has found there.
#[derive(Clone, Copy)]
pub struct Found {
    /// Light of a surface, or else the ray has come to the sky.
    pub light: V3,
    pub sky: bool,
    /// What the surface sends on, a point right before it, and its normal.
    whole: V3,
    p: V3,
    n: V3,
}

/// Light that surfaces there send on of what comes from all around, and what that would be
/// if nothing hid any of the sky.
#[derive(Clone, Copy, Default)]
pub struct Shade(V3, V3);

impl Shade {
    pub fn and(self, other: Shade) -> Shade {
        Shade(self.0 + other.0, self.1 + other.1)
    }

    /// The share that is left.
    pub fn left(&self) -> V3 {
        let of = |a: f32, b: f32| if b > 1e-9 { (a / b).min(1.0) } else { 1.0 };
        V3::new(of(self.0.x, self.1.x), of(self.0.y, self.1.y), of(self.0.z, self.1.z))
    }
}

/// Follow the rays (from, along) outwards, under a sky that gives `open` to surfaces that
/// see all of it.
pub fn look(r: &Prepared, open: &Sides, rays: &[(V3, V3)]) -> (Vec<Found>, Shade) {
    let mut machine = Machine::default();
    let nothing = Found { light: V3::ZERO, sky: false, whole: V3::ZERO, p: V3::ZERO, n: V3::ZERO };
    let mut found = vec![nothing; rays.len()];
    let mut way: Vec<(u32, V3)> = (0..).zip(rays.iter().map(|r| r.0)).collect();
    for _ in 0..HOLES {
        way = meet(r, &mut machine, rays, &way, &mut found);
    }
    let seen: Vec<usize> = (0..found.len()).filter(|i| found[*i].whole != V3::ZERO).collect();
    // One look from each of them: it finds the sky, or something else of the same kind.
    let mut beside = vec![];
    let (mut around, mut free, mut sent, mut on) = (V3::ZERO, V3::ZERO, V3::ZERO, V3::ZERO);
    for (k, some) in seen.chunks(LANES).enumerate() {
        let of = |l: usize| found[some[l.min(some.len() - 1)]];
        let (p, n) = (V3x8::from_lanes(|l| of(l).p), V3x8::from_lanes(|l| of(l).n));
        let [u, v, _] = plain(Ix8::from_array(from_fn(|l| (k * LANES + l) as i32)), 14);
        let ((t, b), d) = (n.basis(), cosine(u, v));
        let d = t * d.x + b * d.y + n * d.z;
        let all = Rays { o: p, d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) };
        let hits = r.matter.meet(all.only(Mx8::first(some.len())), Fx8::splat(MIDDLE));
        let (sky, whole_sky) = (r.lights.glance(d), open.at(n));
        for (l, i) in some.iter().enumerate() {
            let f = &mut found[*i];
            free += f.whole * whole_sky.lane(l);
            if hits[l].item == Hit::NONE {
                let light = f.whole * sky.lane(l);
                (f.light, around) = (f.light + light, around + light);
            } else {
                (on, _) = (on + f.whole, beside.push(*i));
            }
            sent += f.light;
        }
    }
    // What all of them send on the whole, if some of it goes on from one to the next.
    let count = seen.len() as f32;
    let mean = |sent: f32, on: f32| sent / (count - on).max(count * 0.1).max(1.0);
    let mean = V3::new(mean(sent.x, on.x), mean(sent.y, on.y), mean(sent.z, on.z));
    for i in beside {
        let f = &mut found[i];
        let light = f.whole * mean;
        (f.light, around) = (f.light + light, around + light);
    }
    (found, Shade(around, free))
}

/// Let `rays` go on from where they are on their `way`. Tells where they are once they have
/// come through holes.
fn meet(r: &Prepared, machine: &mut Machine, rays: &[(V3, V3)], way: &[(u32, V3)], found: &mut [Found]) -> Vec<(u32, V3)> {
    let (mut met, mut of, mut on) = (Bunch::default(), vec![], vec![]);
    for some in way.chunks(LANES) {
        let at = |l: usize| some[l.min(some.len() - 1)];
        let (o, d) = (V3x8::from_lanes(|l| at(l).1), V3x8::from_lanes(|l| rays[at(l).0 as usize].1));
        let all = Rays { o, d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) };
        let hits = r.matter.meet(all.only(Mx8::first(some.len())), Fx8::splat(MIDDLE));
        for ((i, o), hit) in some.iter().zip(hits) {
            if hit.item == Hit::NONE {
                found[*i as usize].sky = true;
            } else {
                met.push(*o, rays[*i as usize].1, 0.0, Inside::AIR);
                met.hit.push(hit);
                of.push(*i);
            }
        }
    }
    let mut shadows = Shadows::default();
    met.meet(r, machine, SPREAD, |m| {
        let ((body, gloss), there) = (m.bsdf.albedo(), m.solid());
        let whole = body + gloss;
        let glow = m.glow().unwrap_or(V3x8::zero());
        let (p, off) = (m.faces.at.p, offsets(m.faces.at.p));
        let before = p + m.faces.ng * off;
        for l in m.lanes.each() {
            let i = of[m.idx[l] as usize];
            if there.has(l) {
                found[i as usize] = Found { light: glow.lane(l), sky: false, whole: whole.lane(l), p: before.lane(l), n: m.faces.n.lane(l) };
            } else {
                on.push((i, p.lane(l) + rays[i as usize].1 * (off.lane(l) * 4.0)));
            }
        }
        if r.lights.sun().is_some() {
            let look = at_sun(r, m, (Fx8::splat(0.5), Fx8::splat(0.5)));
            let dull = Pair { body: whole, gloss: V3x8::zero() };
            shadows.ask(m, there, &look, [whole * shone(m, &look, &dull).body, V3x8::zero()]);
        }
    });
    shadows.resolve(r, machine, |i, light, left| found[of[i as usize] as usize].light += light[0] * left);
    on
}
