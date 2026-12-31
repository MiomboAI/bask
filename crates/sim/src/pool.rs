//! Liquid in a vessel, and what is poured or dropped into it.
//!
//! In something as small as a cup the level is the same everywhere within a
//! frame or two; what is left to see are waves on it, driven by the thread
//! that plunges in, by the eddies it leaves below, by bodies that fall in or
//! float, and by bubbles that come up. The same eddies tear short ripples apart,
//! so that rings run out a few centimetres from where it pours and what sways
//! across the cup are waves as long as that is wide.

use crate::bake::RATE;
use crate::banks::Banks;
use crate::bubbles::{self, Bubble};
use crate::crown::{self, Blow};
use crate::fizz::Fizz;
use crate::form::Form;
use crate::froth::{afloat, Froth, Plunge};
use crate::liquid::Liquid;
use crate::spray::{Airborne, Spray};
use crate::strand::{self, Strand};
use crate::stream::{waver, Spout, Stream};
use crate::swim::{collar, Guest, Hold, Swimmer};
use crate::swirl::Swirl;
use crate::vessel::Vessel;
use crate::waves::{self, Waves};
use crate::Quat;
use em_base::{hash, v3, V3};
use em_geo::Mesh;
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::sync::Arc;

/// Steps of the waves per tick, and of the falling thread in each.
pub const STEPS: usize = 4;
const DT: f32 = 1.0 / (RATE * STEPS as f32);
const FALLS: usize = 3;
/// Points along each side of the square the waves live on, and the distance
/// between rings of the drawn surface in cm.
const POINTS: usize = 128;
const FINE: f32 = 0.08;
/// How wide the eddies are that a plunging thread makes, in cm, and what share
/// of their speed times that they stir as viscosity does.
const EDDY: f32 = 1.0;
const TEARS: f32 = 0.07;
/// How much of what the eddies push with is felt at the surface, over spots of
/// what radius, in cm.
const BOILS: f32 = 1.8;
const SPOT: f32 = 1.2;
/// How far around it a thread's liquid comes up again, in cm for every cm/s
/// that it dives with.
const WELLS: f32 = 0.02;

pub struct Pool {
    vessel: Arc<Vessel>,
    liquid: Liquid,
    streams: Vec<Stream>,
    volume: f32,
    waves: Waves,
    /// Level the shore was last drawn for.
    shored: f32,
    froth: Froth,
    /// What it lets go of by itself, if it sparkles.
    fizz: Option<Fizz>,
    /// What is poured in, if it is something else, and how much there is.
    other: Option<(Swirl, f32)>,
    /// Bodies in it, by number, and what they threw up when they fell in.
    guests: BTreeMap<usize, Guest>,
    spray: Spray,
    blows: Vec<(f32, Blow)>,
    /// Where threads went under in the last step, and how fast the eddies are
    /// that they feed, cm/s.
    jets: Vec<Plunge>,
    eddies: f32,
    time: f32,
}

/// A pool at the end of a tick.
pub struct State {
    /// Height of the liquid over the floor, and of its surface over that.
    pub level: f32,
    pub swell: Vec<f32>,
    pub strands: Vec<Strand>,
    pub bubbles: Vec<Bubble>,
    /// Share of the other liquid over the surface, in 65535ths.
    pub share: Vec<u16>,
    pub spray: Airborne,
}

/// The surface has to move this far, in cm, to wake a body that lies still.
const STIRS: f32 = 0.02;

impl Pool {
    /// `volume` of liquid at rest in `vessel`, about to be poured into. Is it
    /// something else that is poured, then the two will mix.
    pub fn new(vessel: Arc<Vessel>, liquid: Liquid, volume: f32, spouts: Vec<Spout>, mixes: bool) -> Pool {
        let half = vessel.reach + waves::MIRRORED;
        let h = 2.0 * half / (POINTS - 1) as f32;
        // The same pour looks the same in another shot, and any other one does not.
        let seed = spouts.iter().fold(0, |seed, s| {
            let way = s.path.first().map_or(V3::ZERO, |p| (*p - vessel.foot) * 10.0);
            [way.x, way.y, way.z, s.rate * 10.0, (s.until - s.from) * 10.0].iter().fold(seed, |h, v| hash::combine(h, v.round() as i32 as u32))
        });
        Pool {
            other: mixes.then(|| (Swirl::new((vessel.foot.x, vessel.foot.z), half, seed), 0.0)),
            waves: Waves::new(liquid, (vessel.foot.x, vessel.foot.z), POINTS, h),
            streams: spouts.into_iter().map(|s| Stream::new(liquid, s)).collect(),
            froth: Froth::new(liquid),
            fizz: None,
            shored: f32::NEG_INFINITY,
            guests: BTreeMap::new(),
            spray: Spray::default(),
            blows: vec![],
            jets: vec![],
            eddies: 0.0,
            time: 0.0,
            vessel,
            liquid,
            volume,
        }
    }

    /// The same of a drink that sparkles so `much`.
    pub fn sparkling(self, much: f32, seed: u32) -> Pool {
        Pool { fizz: Some(Fizz::new(&self.vessel, much, seed)), ..self }
    }

    pub fn level(&self) -> f32 {
        // What is in it takes up room, what is in the air does not. Full to
        // the brim is as full as it gets.
        let sunk = self.guests.values().map(|g| g.sunk).sum::<f32>();
        self.vessel.level((self.volume + sunk - self.spray.volume()).max(0.0)).min(0.98 * self.vessel.deep)
    }

    /// Whether a body is in here, or close over the surface.
    fn holds(&self, b: &Swimmer) -> bool {
        let (level, r) = (self.level(), b.form.radius);
        let y = b.x.y - self.vessel.foot.y;
        (-0.5 * r..level + 1.5 * r).contains(&y) && self.vessel.shore(y.clamp(0.0, level), b.x.x, b.x.z).0 > 0.0
    }

    /// Whether the liquid has come to body number `k`, or moved around it,
    /// since they last met. One that sparkles is never still.
    pub fn stirs(&self, k: usize, b: &Swimmer) -> bool {
        let top = self.vessel.foot.y + self.level() + self.waves.sample(b.x.x, b.x.z).0;
        self.holds(b) && (self.fizz.is_some() || self.guests.get(&k).is_none_or(|g| (g.top - top).abs() > STIRS))
    }

    /// Let body number `k` and the liquid act on each other for one step, if
    /// it is in here.
    pub fn meet(&mut self, k: usize, b: &Swimmer) -> Option<Hold> {
        if !self.holds(b) {
            self.guests.remove(&k);
            return None;
        }
        let (foot, level) = (self.vessel.foot.y, self.level());
        let top = foot + level;
        let guest = self.guests.entry(k).or_default();
        let dry = guest.sunk == 0.0;
        let mut hold = guest.meet(b, &mut self.waves, &self.liquid, top, DT);
        hold.flow += self.fizz.as_ref().map_or(V3::ZERO, |f| f.current(&[b.x])[0]);
        if dry && guest.sunk > 0.0 && self.time > 0.0 {
            let room = |up: f32, way| self.vessel.room((level + up).max(0.0), (b.x.x, b.x.z), way);
            let blow = Blow { at: v3(b.x.x, top, b.x.z), r: b.round(), v: b.v };
            self.spray.splash(blow, &self.liquid, room);
            self.blows.push((self.time, blow));
        }
        Some(hold)
    }

    /// Everything that has fallen in up to now, and when.
    pub fn blows(&self) -> &[(f32, Blow)] {
        &self.blows
    }

    /// Go on for `DT`, with these bodies in the liquid or elsewhere.
    pub fn step(&mut self, bodies: &[(usize, Swimmer)]) {
        let level = self.level();
        if (level - self.shored).abs() > 0.02 * self.vessel.deep {
            self.waves.shore(|x, z| self.vessel.shore(level, x, z));
            self.shored = level;
        }
        let mut jets = vec![];
        let (top, waves) = (self.vessel.foot.y + level, &self.waves);
        let mut landed = vec![];
        for s in &mut self.streams {
            for _ in 0..FALLS {
                if let Some(l) = s.advance(DT / FALLS as f32, |x, z| top + waves.sample(x, z).0) {
                    let r = if s.thread.beads.len() > 2 { s.thread.radius(1) } else { s.thread.mouth };
                    let rate = l.volume * FALLS as f32 / DT;
                    landed.push((l.at, r, l.volume, l.speed));
                    jets.push(Plunge { at: l.at, r, speed: l.speed, rate: rate / FALLS as f32 });
                }
            }
        }
        for (at, r, volume, speed) in landed {
            self.volume += volume;
            if let Some((_, much)) = &mut self.other {
                *much += volume;
            }
            // What dives deep comes up all over, what creeps in where it is.
            self.waves.add(at.x, at.z, 2.0 * r + WELLS * self.dives(speed), volume);
        }
        self.churn(&jets, level);
        jets.iter().for_each(|j| self.stir(j, DT / FALLS as f32));
        self.rain(top);
        self.waves.step(DT, level.max(0.05), TEARS * self.eddies * EDDY);
        let inside: Vec<_> = bodies.iter().filter(|b| self.guests.contains_key(&b.0)).copied().collect();
        let banks = Banks { vessel: &self.vessel, bodies: &inside };
        if let Some(fizz) = &mut self.fizz {
            let waves = &self.waves;
            for b in fizz.advance(DT, &banks, |p| top + waves.sample(p.x, p.z).0) {
                // It lifts the surface before it breaks through.
                self.waves.add(b.p.x, b.p.z, 2.0 * b.r, 4.0 / 3.0 * PI * b.r.powi(3));
                self.froth.add(b);
            }
        }
        self.froth.advance(DT, &banks, level, &jets);
        self.jets = jets;
        self.time += DT;
    }

    /// What a tick does to the mixture.
    pub fn mingle(&mut self) {
        let level = self.level();
        if let Some((swirl, much)) = &mut self.other {
            swirl.advance(1.0 / RATE, &self.vessel, level, *much / self.volume.max(1e-3), &self.jets);
        }
    }

    /// Move what is in the air; what falls back makes rings, and what falls
    /// beside the vessel is lost.
    fn rain(&mut self, top: f32) {
        for d in self.spray.advance(DT, top) {
            if self.vessel.shore(top - self.vessel.foot.y, d.at.x, d.at.z).0 < 0.0 {
                self.volume -= d.volume();
                continue;
            }
            // Most of its momentum is lost in the crater it makes.
            let (wide, blow) = (2.5 * d.r, 0.4 * self.liquid.density * d.volume() * d.speed);
            self.waves.add(d.at.x, d.at.z, wide, d.volume());
            self.waves.press(d.at.x, d.at.z, wide, blow / (PI * wide * wide * DT), DT);
        }
    }

    /// How fast something is under water that came down at `speed`: what is
    /// thick stops it at once.
    fn dives(&self, speed: f32) -> f32 {
        speed / (1.0 + 2.0 * self.liquid.viscosity)
    }

    /// The threads feed eddies, which wear each other down (Kolmogorov): as
    /// much energy as comes in goes from wide ones to narrow ones.
    fn churn(&mut self, jets: &[Plunge], level: f32) {
        let power: f32 = jets.iter().map(|j| 0.5 * j.rate * self.dives(j.speed).powi(2)).sum();
        let fed = power / self.vessel.volume(level).max(10.0);
        let u = self.eddies;
        self.eddies = (u * u + 2.0 * DT * (fed - u.powi(3) / EDDY)).max(0.0).sqrt();
    }

    /// What a plunging thread does to the surface: it presses a dent as deep
    /// as surface tension allows before it breaks through, now more, now less,
    /// which sends out rings; and the eddies it feeds well up all around.
    fn stir(&mut self, j: &Plunge, dt: f32) {
        let (t, l) = (self.time, self.liquid);
        let press = (0.5 * l.density * j.speed * j.speed).min(2.0 * l.tension / j.r);
        let beats = 0.8 + 0.3 * waver(t * 2.7, 40.0) + 0.8 * waver(t * 9.0, 44.0);
        self.waves.press(j.at.x, j.at.z, 1.5 * j.r, press * beats, dt);
        let boil = BOILS * l.density * self.eddies * self.eddies;
        for k in 0..5 {
            let seed = 50.0 + 3.0 * k as f32;
            let wide = 0.5 * self.vessel.reach;
            let (x, z) = (waver(t * 0.9, seed) * wide, waver(t * 0.9, seed + 1.0) * wide);
            self.waves.press(j.at.x + x, j.at.z + z, SPOT, boil * waver(t * 4.5, seed + 2.0), dt);
        }
    }
}

impl Pool {
    pub fn state(&self) -> State {
        State {
            level: self.level(),
            swell: self.waves.height.clone(),
            strands: self.streams.iter().map(|s| s.thread.strand()).collect(),
            bubbles: self.froth.bubbles().into_iter().chain(self.fizz.iter().flat_map(Fizz::bubbles)).collect(),
            share: self.other.iter().flat_map(|o| o.0.share.iter().map(|c| (c * 65535.0) as u16)).collect(),
            spray: self.spray.state(),
        }
    }
}

/// A pool somewhere between two ticks, and the bodies around it then.
pub struct Sight<'a> {
    pub states: (&'a State, &'a State, f32),
    pub bodies: Vec<(&'a Form, (V3, Quat))>,
}

/// A pool to look at while the shutter is open.
pub struct Drawn {
    pub body: Mesh,
    /// One for each stream, empty before it begins and after it ends.
    pub strands: Vec<Mesh>,
    /// Air in the liquid, and the skins of what floats on it: of what is wide
    /// enough to look through, and of froth.
    pub bubbles: Mesh,
    pub domes: [Mesh; 2],
    /// What a splash has thrown up: crowns by their numbers, and drops.
    pub crowns: Vec<(u32, Mesh)>,
    pub drops: Mesh,
}

impl Pool {
    /// What there is to see between the two moments at which the shutter opens
    /// and closes. If nothing shows through the liquid, no more of bubbles than
    /// stands out of it.
    pub fn exposed(&self, open: &Sight, close: &Sight, opaque: bool) -> Drawn {
        let (from, to) = (open.states, close.states);
        let strands = (0..self.streams.len()).map(|i| {
            let at = |(a, b, f): (&State, &State, f32)| strand::between(&a.strands[i], &b.strands[i], f);
            strand::tube(&at(from), &at(to))
        });
        // What is afloat rides on the waves, half of it above them.
        let foam = |seen: (&State, &State, f32)| {
            let (a, b, f) = seen;
            let top = self.vessel.foot.y + a.level + (b.level - a.level) * f;
            let swell = self.swell(seen);
            let mut all = bubbles::between(&a.bubbles, &b.bubbles, f);
            let mut out = vec![];
            for b in all.iter_mut().filter(|b| afloat(b, top)) {
                b.p.y = top + swell(b.p.x, b.p.z).0 - 0.1 * b.r;
                out.push(*b);
            }
            (all, out)
        };
        let ((under, afloat), (under2, afloat2)) = (foam(from), foam(to));
        let drops = |(a, b, f): (&State, &State, f32)| bubbles::between(&a.spray.drops, &b.spray.drops, f);
        let sheet = |(a, b, f): (&State, &State, f32), id: u32| {
            let find = |s: &State| s.spray.crowns.iter().position(|c| c.0 == id);
            Some(crown::between(&a.spray.crowns[find(a)?].1, &b.spray.crowns[find(b)?].1, f))
        };
        let crowns = from.0.spray.crowns.iter().filter_map(|(id, _)| {
            let there = sheet(from, *id)?;
            Some((*id, crown::shell(&there, &sheet(to, *id).unwrap_or(there.clone()))))
        });
        let rings = self.rings(from);
        Drawn {
            body: moving(self.body(open, rings), self.body(close, rings)),
            strands: strands.collect(),
            bubbles: if opaque { Mesh::default() } else { bubbles::spheres(&under, &under2) },
            domes: bubbles::domes(&afloat, &afloat2),
            crowns: crowns.collect(),
            drops: bubbles::spheres(&drops(from), &drops(to)),
        }
    }

    /// Height of the waves at a place, and their slopes.
    fn swell(&self, (a, b, f): (&State, &State, f32)) -> impl Fn(f32, f32) -> (f32, f32, f32) {
        let swell: Vec<f32> = a.swell.iter().zip(&b.swell).map(|(a, b)| a + (b - a) * f).collect();
        let (n, h, lo) = (self.waves.n, self.waves.h, self.waves.lo);
        move |x, z| waves::smooth(&swell, n, (x - lo.0) / h, (z - lo.1) / h, h)
    }

    fn rings(&self, (a, b, f): (&State, &State, f32)) -> usize {
        self.vessel.rings(a.level + (b.level - a.level) * f, FINE)
    }

    fn body(&self, seen: &Sight, rings: usize) -> Mesh {
        let (a, b, f) = seen.states;
        let level = a.level + (b.level - a.level) * f;
        let top = self.vessel.foot.y + level;
        let swell = self.swell(seen.states);
        let feet: Vec<Collar> = a.strands.iter().zip(&b.strands).filter_map(|(a, b)| Collar::between(a, b, f)).collect();
        let near = |b: &&(&Form, (V3, Quat))| (b.1.0.y - top).abs() < b.0.radius + 1.0;
        let bodies: Vec<_> = seen.bodies.iter().filter(near).collect();
        let mut m = self.vessel.body(level, rings, |x, z| {
            let (up, dx, dz) = swell(x, z);
            let mut s = (up.max(-0.8 * level), dx, dz);
            let p = v3(x, top + s.0, z);
            let sides = bodies.iter().map(|(form, pose)| collar(form, *pose, p));
            for (up, dx, dz) in feet.iter().map(|c| c.at(x, z)).chain(sides) {
                s = (s.0 + up, s.1 + dx, s.2 + dz);
            }
            s
        });
        if let Some((swirl, _)) = &self.other {
            // Materials find the mixture where others have their pattern.
            let share = |i: usize| (a.share[i] as f32 + (b.share[i] as f32 - a.share[i] as f32) * f) / 65535.0;
            m.uv = m.p.iter().map(|p| [swirl.sample(share, p.x, p.z), 0.0]).collect();
        }
        m
    }
}

/// How the surface climbs a thread that goes through it.
struct Collar {
    x: f32,
    z: f32,
    r: f32,
    /// As a share of that radius: what comes fast drags the surface under.
    high: f32,
}

impl Collar {
    fn between(a: &Strand, b: &Strand, f: f32) -> Option<Collar> {
        let there = |s: &Strand| s.beads.len() > 2 && s.head == 0.0;
        if !there(a) || !there(b) {
            return None;
        }
        let p = a.beads[0].p.mix(b.beads[0].p, f);
        const FAST: f32 = 60.0;
        let high = 0.9 / (1.0 + (a.beads[0].v.y / FAST).powi(2));
        Some(Collar { x: p.x, z: p.z, r: a.radius[1] + (b.radius[1] - a.radius[1]) * f, high })
    }

    /// Height and slopes.
    fn at(&self, x: f32, z: f32) -> (f32, f32, f32) {
        let (dx, dz) = (x - self.x, z - self.z);
        let d = dx.hypot(dz).max(1e-4);
        let wide = 0.45 * self.r;
        let up = self.high * self.r * (-(d - self.r).max(0.0) / wide).exp();
        let k = if d > self.r { -up / wide / d } else { 0.0 };
        (up, dx * k, dz * k)
    }
}

/// `open` on its way to `close`, which has the same faces.
fn moving(mut open: Mesh, close: Mesh) -> Mesh {
    open.motion = open.p.iter().zip(&close.p).map(|(a, b)| *b - *a).collect();
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;
    use crate::Bake;

    fn alone(p: Pool) -> Bake<World> {
        Bake::new(World::new(None, vec![p]))
    }

    fn glass() -> Arc<Vessel> {
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 9.0).then(|| 3.5 - o.x.hypot(o.z)) };
        Arc::new(Vessel::find(v3(0.0, 10.0, 0.0), cast).unwrap())
    }

    #[test]
    fn liquid_keeps_its_faces_while_the_shutter_is_open() {
        // Wide at the foot, and narrower at every height.
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 9.0).then(|| 4.0 - 0.2 * o.y - o.x.hypot(o.z)) };
        let flask = Arc::new(Vessel::find(v3(0.0, 10.0, 0.0), cast).unwrap());
        let spout = Spout { path: vec![v3(0.0, 18.0, 0.0)], rate: 60.0, from: 0.0, until: 3.0, ..Spout::default() };
        let mut bake = alone(Pool::new(flask, Liquid::kitchen(0.001), 30.0, vec![spout], false));
        let mut sizes = vec![];
        for k in 0..60 {
            let t = k as f32 / 24.0;
            let m = World::exposed(&mut bake, 0, t, t + 0.02, false).body;
            // Were the faces others, points would jump from ring to ring.
            let far = m.motion.iter().map(|v| v.x.hypot(v.z)).fold(0.0, f32::max);
            assert!(m.motion.len() == m.p.len() && far < 0.1, "at {t}: {far}");
            sizes.push(m.p.len());
        }
        assert!(sizes[0] > sizes[59], "the rings did not change");
    }

    #[test]
    fn what_is_mirrored_in_a_cup_moves_on_from_frame_to_frame() {
        let spout = Spout { path: vec![v3(4.0, 20.0, 0.0)], rate: 14.0, from: 0.0, until: 9.0, ..Spout::default() }.aimed(v3(0.0, 5.0, 0.0));
        let mut bake = alone(Pool::new(glass(), Liquid::kitchen(0.001), 200.0, vec![spout], false));
        // Slopes of the surface a centimetre and more from the thread.
        let mut slopes = |t: f32| -> Vec<f32> {
            let p = &bake.at(t).0.pools[0];
            let (n, h) = (POINTS, 2.0 * (3.5 + waves::MIRRORED) / (POINTS - 1) as f32);
            let far = |i: &usize| {
                let (x, z) = ((i % n) as f32 * h - 5.0, (i / n) as f32 * h - 5.0);
                (1.2..3.2).contains(&x.hypot(z))
            };
            (0..n * n).filter(far).map(|i| (p.swell[i + 1] - p.swell[i - 1]) / (2.0 * h)).collect()
        };
        let (mut same, mut all) = (0.0, 0.0);
        for k in 0..24 {
            let (a, b) = (slopes(2.0 + k as f32 / 24.0), slopes(2.0 + (k + 1) as f32 / 24.0));
            same += a.iter().zip(&b).map(|(a, b)| a * b).sum::<f32>();
            all += 0.5 * a.iter().chain(&b).map(|a| a * a).sum::<f32>();
        }
        let steep = (all / 24.0 / slopes(2.0).len() as f32).sqrt();
        assert!(steep > 0.006 && steep < 0.15, "a slope of {steep}");
        assert!(same / all > 0.6, "one frame is like the next by {}", same / all);
    }

    #[test]
    fn a_glass_fills_and_calms_down() {
        let water = Liquid::kitchen(0.001);
        let spout = Spout { path: vec![v3(0.8, 18.0, 0.0)], rate: 40.0, from: 0.0, until: 1.0, ..Spout::default() };
        let mut bake = alone(Pool::new(glass(), water, 30.0, vec![spout], true));
        let high = |s: &State| s.swell.iter().fold(0.0f32, |m, h| m.max(h.abs()));
        let area = std::f32::consts::PI * 3.5 * 3.5;
        let busy = &bake.at(0.9).0.pools[0];
        assert!(high(busy) > 0.03 && high(busy) < 1.0, "waves {}", high(busy));
        let calm = &bake.at(5.0).0.pools[0];
        let poured = calm.level * area - 30.0;
        assert!(poured > 35.0 && poured < 60.0, "{poured} poured");
        assert!(high(calm) < 0.02 && calm.bubbles.len() < 5, "{} and {} bubbles", high(calm), calm.bubbles.len());
        let d = World::exposed(&mut bake, 0, 0.9, 0.92, false);
        assert!(d.body.p.iter().chain(&d.body.motion).all(|p| p.is_finite()));
        assert!(!d.strands[0].tri.is_empty() && !d.bubbles.tri.is_empty());
        assert!(d.body.uv.iter().any(|u| u[0] > 0.3) && d.body.uv.iter().all(|u| (0.0..=1.0).contains(&u[0])));
        assert!(World::exposed(&mut bake, 0, 5.0, 5.02, true).strands[0].tri.is_empty());
    }
}
