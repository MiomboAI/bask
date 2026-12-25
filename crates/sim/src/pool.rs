//! Liquid in a vessel, and what is poured into it.
//!
//! In something as small as a cup the level is the same everywhere within a
//! frame or two; what is left to see are waves on it, driven by the thread
//! that plunges in and by the eddies it leaves below.

use crate::bake::{Bake, Process, RATE};
use crate::bubbles::{Bubble, Bubbles, Plunge};
use crate::liquid::Liquid;
use crate::strand::{self, Strand};
use crate::stream::{waver, Spout, Stream};
use crate::swirl::Swirl;
use crate::vessel::Vessel;
use crate::waves::{self, Waves};
use em_geo::{shapes, Mesh};
use std::sync::Arc;

/// Steps of the waves per tick, and of the falling thread in each.
const STEPS: usize = 4;
const FALLS: usize = 3;
/// Points along each side of the square the waves live on, and the distance
/// between rings of the drawn surface in cm.
const POINTS: usize = 128;
const FINE: f32 = 0.08;

pub struct Pool {
    vessel: Arc<Vessel>,
    liquid: Liquid,
    streams: Vec<Stream>,
    volume: f32,
    waves: Waves,
    /// Level the shore was last drawn for.
    shored: f32,
    bubbles: Bubbles,
    /// What is poured in, if it is something else, and how much there is.
    other: Option<(Swirl, f32)>,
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
}

impl Pool {
    /// `volume` of liquid at rest in `vessel`, about to be poured into. Is it
    /// something else that is poured, then the two will mix.
    pub fn new(vessel: Arc<Vessel>, liquid: Liquid, volume: f32, spouts: Vec<Spout>, mixes: bool) -> Pool {
        let half = vessel.reach + waves::MIRRORED;
        let h = 2.0 * half / (POINTS - 1) as f32;
        Pool {
            other: mixes.then(|| (Swirl::new((vessel.foot.x, vessel.foot.z), half), 0.0)),
            waves: Waves::new(liquid, (vessel.foot.x, vessel.foot.z), POINTS, h),
            streams: spouts.into_iter().map(|s| Stream::new(liquid, s)).collect(),
            bubbles: Bubbles::new(liquid),
            shored: f32::NEG_INFINITY,
            time: 0.0,
            vessel,
            liquid,
            volume,
        }
    }

    pub fn level(&self) -> f32 {
        // Full to the brim is as full as it gets.
        self.vessel.level(self.volume).min(0.98 * self.vessel.deep)
    }

    /// Go on for `dt` and return where threads went under.
    fn step(&mut self, dt: f32) -> Vec<Plunge> {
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
                if let Some(l) = s.advance(dt / FALLS as f32, |x, z| top + waves.sample(x, z).0) {
                    let r = if s.beads.len() > 2 { s.radius(1) } else { s.mouth() };
                    let rate = l.volume * FALLS as f32 / dt;
                    landed.push((l.at, r, l.volume));
                    jets.push(Plunge { at: l.at, r, speed: l.speed, rate: rate / FALLS as f32 });
                }
            }
        }
        for (at, r, volume) in landed {
            self.volume += volume;
            if let Some((_, much)) = &mut self.other {
                *much += volume;
            }
            self.waves.add(at.x, at.z, 2.0 * r, volume);
        }
        jets.iter().for_each(|j| self.stir(j, dt / FALLS as f32));
        self.waves.step(dt, level.max(0.05));
        self.bubbles.advance(dt, &self.vessel, level, &jets);
        self.time += dt;
        jets
    }

    /// What a plunging thread does to the surface: it presses a dent as deep
    /// as surface tension allows before it breaks through, and the eddies it
    /// feeds knock from below all around.
    fn stir(&mut self, j: &Plunge, dt: f32) {
        let (t, l) = (self.time, self.liquid);
        let press = (0.5 * l.density * j.speed * j.speed).min(2.0 * l.tension / j.r);
        self.waves.press(j.at.x, j.at.z, 1.5 * j.r, press * (0.6 + 0.5 * waver(t * 13.0, 40.0)), dt);
        let speed = j.speed / (1.0 + 2.0 * l.viscosity);
        let knock = 0.02 * l.density * speed * speed;
        for k in 0..6 {
            let seed = 50.0 + 3.0 * k as f32;
            let wide = 6.0 * j.r;
            let (x, z) = (waver(t * 2.3, seed) * wide, waver(t * 2.3, seed + 1.0) * wide);
            self.waves.press(j.at.x + x, j.at.z + z, 0.4, knock * waver(t * 9.0, seed + 2.0), dt);
        }
    }
}

impl Process for Pool {
    type State = State;

    fn state(&self) -> State {
        State {
            level: self.level(),
            swell: self.waves.height.clone(),
            strands: self.streams.iter().map(|s| s.strand()).collect(),
            bubbles: self.bubbles.all.clone(),
            share: self.other.iter().flat_map(|o| o.0.share.iter().map(|c| (c * 65535.0) as u16)).collect(),
        }
    }

    fn tick(&mut self) {
        let mut jets = vec![];
        (0..STEPS).for_each(|_| jets = self.step(1.0 / (RATE * STEPS as f32)));
        let level = self.level();
        if let Some((swirl, much)) = &mut self.other {
            swirl.advance(1.0 / RATE, &self.vessel, level, *much / self.volume.max(1e-3), &jets);
        }
    }
}

/// A pool to look at while the shutter is open.
pub struct Drawn {
    pub body: Mesh,
    /// One for each stream, empty before it begins and after it ends.
    pub strands: Vec<Mesh>,
    pub bubbles: Mesh,
}

/// If nothing shows through the liquid, only the domes of bubbles afloat do.
pub fn exposed(bake: &mut Bake<Pool>, open: f32, close: f32, opaque: bool) -> Drawn {
    bake.run(close);
    let pool = bake.process();
    let strands = (0..pool.streams.len()).map(|i| {
        let at = |t: f32| {
            let (a, b, f) = bake.get(t);
            strand::between(&a.strands[i], &b.strands[i], f)
        };
        strand::tube(&at(open), &at(close))
    });
    let at = |t: f32| {
        let (a, b, f) = bake.get(t);
        let mut all = meeting(&a.bubbles, &b.bubbles, f);
        if opaque {
            let top = pool.vessel.foot.y + a.level + (b.level - a.level) * f;
            all.retain(|b| b.afloat(top));
            all.iter_mut().for_each(|b| b.p.y = top - 0.1 * b.r);
        }
        all
    };
    let rings = pool.rings(bake.get(open));
    Drawn {
        body: moving(pool.body(bake.get(open), rings), pool.body(bake.get(close), rings)),
        strands: strands.collect(),
        bubbles: beads(&at(open), &at(close)),
    }
}

impl Pool {
    fn rings(&self, (a, b, f): (&State, &State, f32)) -> usize {
        self.vessel.rings(a.level + (b.level - a.level) * f, FINE)
    }

    fn body(&self, (a, b, f): (&State, &State, f32), rings: usize) -> Mesh {
        let level = a.level + (b.level - a.level) * f;
        let swell: Vec<f32> = a.swell.iter().zip(&b.swell).map(|(a, b)| a + (b - a) * f).collect();
        let (n, h, lo) = (self.waves.n, self.waves.h, self.waves.lo);
        let feet: Vec<Collar> = a.strands.iter().zip(&b.strands).filter_map(|(a, b)| Collar::between(a, b, f)).collect();
        let mut m = self.vessel.body(level, rings, |x, z| {
            let (up, dx, dz) = waves::smooth(&swell, n, (x - lo.0) / h, (z - lo.1) / h, h);
            let mut s = (up.max(-0.8 * level), dx, dz);
            for c in &feet {
                let (up, dx, dz) = c.at(x, z);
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
}

impl Collar {
    fn between(a: &Strand, b: &Strand, f: f32) -> Option<Collar> {
        let there = |s: &Strand| s.beads.len() > 2 && s.head == 0.0;
        if !there(a) || !there(b) {
            return None;
        }
        let p = a.beads[0].p.mix(b.beads[0].p, f);
        Some(Collar { x: p.x, z: p.z, r: a.radius[1] + (b.radius[1] - a.radius[1]) * f })
    }

    /// Height and slopes.
    fn at(&self, x: f32, z: f32) -> (f32, f32, f32) {
        let (dx, dz) = (x - self.x, z - self.z);
        let d = dx.hypot(dz).max(1e-4);
        let wide = 0.45 * self.r;
        let up = 0.9 * self.r * (-(d - self.r).max(0.0) / wide).exp();
        let k = if d > self.r { -up / wide / d } else { 0.0 };
        (up, dx * k, dz * k)
    }
}

/// `open` on its way to `close`, which has the same faces.
fn moving(mut open: Mesh, close: Mesh) -> Mesh {
    open.motion = open.p.iter().zip(&close.p).map(|(a, b)| *b - *a).collect();
    open
}

/// Bubbles between two ticks. One that is there at only one of them counts
/// for the half next to it.
fn meeting(a: &[Bubble], b: &[Bubble], f: f32) -> Vec<Bubble> {
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let (x, y) = (a.get(i), b.get(j));
        match (x, y) {
            (Some(x), Some(y)) if x.id == y.id => {
                let mut between = *x;
                between.p = x.p.mix(y.p, f);
                out.push(between);
                (i, j) = (i + 1, j + 1);
            }
            (Some(x), y) if y.is_none_or(|y| x.id < y.id) => {
                if f < 0.5 {
                    out.push(*x);
                }
                i += 1;
            }
            (_, Some(y)) => {
                if f >= 0.5 {
                    out.push(*y);
                }
                j += 1;
            }
            _ => unreachable!(),
        }
    }
    out
}

/// Bubbles as spheres. Those that would cut into a larger one are left out:
/// a ray can only be inside of one at a time.
fn beads(open: &[Bubble], close: &[Bubble]) -> Mesh {
    let mut order: Vec<&Bubble> = open.iter().collect();
    order.sort_by(|a, b| b.r.total_cmp(&a.r).then(a.id.cmp(&b.id)));
    let mut kept: Vec<&Bubble> = vec![];
    for b in order {
        if kept.iter().all(|k| (k.p - b.p).len2() > (k.r + b.r).powi(2)) {
            kept.push(b);
        }
    }
    let ball = shapes::sphere(1.0, 16);
    let mut m = Mesh::default();
    for b in kept {
        let then = close.binary_search_by_key(&b.id, |c| c.id).map_or(b.p, |k| close[k].p);
        let first = m.p.len() as u32;
        for (p, n) in ball.p.iter().zip(&ball.n) {
            m.push(b.p + *p * b.r, *n, [0.0; 2]);
            m.motion.push(then - b.p);
        }
        m.tri.extend(ball.tri.iter().map(|t| t.map(|i| i + first)));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, V3};

    fn glass() -> Arc<Vessel> {
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 9.0).then(|| 3.5 - o.x.hypot(o.z)) };
        Arc::new(Vessel::find(v3(0.0, 10.0, 0.0), cast).unwrap())
    }

    #[test]
    fn liquid_keeps_its_faces_while_the_shutter_is_open() {
        // Wide at the foot, and narrower at every height.
        let cast = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 9.0).then(|| 4.0 - 0.2 * o.y - o.x.hypot(o.z)) };
        let flask = Arc::new(Vessel::find(v3(0.0, 10.0, 0.0), cast).unwrap());
        let spout = Spout { path: vec![v3(0.0, 18.0, 0.0)], rate: 60.0, from: 0.0, until: 3.0 };
        let mut bake = Bake::new(Pool::new(flask, Liquid::kitchen(0.001), 30.0, vec![spout], false));
        let mut sizes = vec![];
        for k in 0..60 {
            let t = k as f32 / 24.0;
            let m = exposed(&mut bake, t, t + 0.02, false).body;
            // Were the faces others, points would jump from ring to ring.
            let far = m.motion.iter().map(|v| v.x.hypot(v.z)).fold(0.0, f32::max);
            assert!(m.motion.len() == m.p.len() && far < 0.1, "at {t}: {far}");
            sizes.push(m.p.len());
        }
        assert!(sizes[0] > sizes[59], "the rings did not change");
    }

    #[test]
    fn a_glass_fills_and_calms_down() {
        let water = Liquid::kitchen(0.001);
        let spout = Spout { path: vec![v3(0.8, 18.0, 0.0)], rate: 40.0, from: 0.0, until: 1.0 };
        let mut bake = Bake::new(Pool::new(glass(), water, 30.0, vec![spout], true));
        let high = |s: &State| s.swell.iter().fold(0.0f32, |m, h| m.max(h.abs()));
        let area = std::f32::consts::PI * 3.5 * 3.5;
        let (busy, ..) = bake.at(0.9);
        assert!(high(busy) > 0.03 && high(busy) < 1.0, "waves {}", high(busy));
        let (calm, ..) = bake.at(5.0);
        let poured = calm.level * area - 30.0;
        assert!(poured > 35.0 && poured < 60.0, "{poured} poured");
        assert!(high(calm) < 0.02 && calm.bubbles.is_empty(), "{}", high(calm));
        let d = exposed(&mut bake, 0.9, 0.92, false);
        assert!(d.body.p.iter().chain(&d.body.motion).all(|p| p.is_finite()));
        assert!(!d.strands[0].tri.is_empty() && !d.bubbles.tri.is_empty());
        assert!(d.body.uv.iter().any(|u| u[0] > 0.3) && d.body.uv.iter().all(|u| (0.0..=1.0).contains(&u[0])));
        assert!(exposed(&mut bake, 5.0, 5.02, true).strands[0].tri.is_empty());
    }
}
