//! Liquid poured from a spout.

use crate::liquid::Liquid;
use crate::thread::{Feed, Landed, Thread};
use crate::GRAVITY;
use em_base::{v3, V3, V3x8};
use em_field::noise;
use std::f32::consts::PI;

/// Where liquid comes from, and when. Seconds count from the first tick.
#[derive(Clone, Debug, Default)]
pub struct Spout {
    /// Position of the opening at every tick; the last one stays.
    pub path: Vec<V3>,
    /// Speed sideways at which it leaves, cm/s.
    pub fling: V3,
    /// cm^3 per second.
    pub rate: f32,
    pub from: f32,
    pub until: f32,
}

impl Spout {
    /// The same tipped so that what leaves it comes down at `place`, as far
    /// as a hand gets it to.
    pub fn aimed(self, place: V3) -> Spout {
        let way = place - self.path[0];
        let falls = ((LEAVE * LEAVE - 2.0 * GRAVITY * way.y).max(0.0).sqrt() - LEAVE) / GRAVITY;
        let fling = v3(way.x, 0.0, way.z) * (1.0 / falls.max(1e-2));
        Spout { fling: fling * (FLING / fling.len().max(FLING)), ..self }
    }

    /// A thread as it will hang from here.
    pub fn thread(&self, liquid: Liquid) -> Thread {
        let mouth = (self.rate / (PI * LEAVE)).sqrt();
        Thread::new(liquid, mouth, 0.7 * PI * mouth.powi(3))
    }

    /// The path is rounded into a curve of steady acceleration (a cubic
    /// B-spline): what falls keeps the speed it left with, so that any jump
    /// in the speed of the spout would grow into a step of the thread.
    fn opening(&self, t: f32) -> V3 {
        let x = (t * crate::RATE).max(0.0);
        let (k, f, path) = (x as usize, x.fract(), &self.path);
        let at = |k: usize| path[k.saturating_sub(1).min(path.len() - 1)];
        let g = 1.0 - f;
        let weights = [g * g * g, 4.0 - 6.0 * f * f + 3.0 * f * f * f, 4.0 - 6.0 * g * g + 3.0 * g * g * g, f * f * f];
        let p = (0..4).fold(V3::ZERO, |p, i| p + at(k + i) * (weights[i] / 6.0));
        // No hand is perfectly still. But a thread flies on with the speed it
        // left with, so a quick tremble would shake it like a stick.
        p + v3(waver(t * 0.8, 0.0), 0.0, waver(t * 0.8, 5.0)) * 0.12 + v3(waver(t * 2.9, 13.0), 0.0, waver(t * 2.9, 17.0)) * 0.012
    }

    /// cm^3 per second leaving the spout.
    fn flow(&self, t: f32) -> f32 {
        let Spout { rate, from, until, .. } = *self;
        let swell = if t < from { 0.0 } else { (0.4 + (t - from) / SWELL).min(1.0) };
        let ebb = (1.0 - (t - until) / EBB).clamp(0.0, 1.0);
        // It gulps a little: air has to get in where liquid comes out.
        rate * swell * ebb * ebb * (1.0 + 0.12 * waver(t * 2.1, 9.0) + 0.06 * waver(t * 8.0, 11.0))
    }

    /// What leaves it in the `dt` seconds before `t`.
    pub fn leaves(&self, t: f32, dt: f32) -> Option<Feed> {
        let q = self.flow(t);
        let (at, before) = (self.opening(t), self.opening(t - dt));
        let sideways = (at - before) / dt + self.fling;
        (q > 0.0).then_some(Feed { at, v: v3(sideways.x, -LEAVE, sideways.z), volume: q * dt })
    }

    /// Everything that sets it apart from others.
    pub fn numbers(&self) -> impl Iterator<Item = f32> + '_ {
        let path = [&self.fling].into_iter().chain(&self.path).flat_map(|p| [p.x, p.y, p.z]);
        [self.rate, self.from, self.until].into_iter().chain(path)
    }
}

/// Seconds a pour takes to swell to its full rate, and to run dry.
const SWELL: f32 = 0.12;
const EBB: f32 = 0.7;
/// Speed at the opening, cm/s: that of a jug tipped by hand. What varies with
/// the rate is how wide the liquid runs over the lip.
const LEAVE: f32 = 14.0;
/// The most it is flung sideways, by a narrow spout.
const FLING: f32 = 70.0;

/// A thread that hangs from a spout.
pub struct Stream {
    spout: Spout,
    pub thread: Thread,
}

impl Stream {
    pub fn new(liquid: Liquid, spout: Spout) -> Stream {
        Stream { thread: spout.thread(liquid), spout }
    }

    /// Advance by `dt` and return what sank below `floor(x, z)`, the height
    /// of whatever the thread lands on.
    pub fn advance(&mut self, dt: f32, floor: impl Fn(f32, f32) -> f32) -> Option<Landed> {
        self.thread.advance(dt, self.spout.leaves(self.thread.time + dt, dt), floor)
    }
}

/// A slow irregular swing about 0, mostly within 1.
pub fn waver(x: f32, seed: f32) -> f32 {
    let p = V3x8::splat(v3(x, seed * 7.31 + 0.5, seed * 3.17 + 0.25));
    1.6 * noise::gradient::<false>(p).0.lane(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pour(viscosity: f32, seconds: f32) -> (Stream, f32) {
        let liquid = Liquid { density: 1.4, ..Liquid::kitchen(0.1 * viscosity) };
        let spout = Spout { path: vec![v3(0.0, 20.0, 0.0)], rate: 8.0, from: 0.0, until: 2.0, ..Spout::default() };
        let mut s = Stream::new(liquid, spout);
        let mut landed = 0.0;
        for _ in 0..(seconds * 600.0) as usize {
            landed += s.advance(1.0 / 600.0, |_, _| 0.0).map_or(0.0, |l| l.volume);
        }
        (s, landed)
    }

    #[test]
    fn thin_liquid_falls_freely_and_thick_liquid_holds_back() {
        let foot = |mu: f32| {
            let (s, _) = pour(mu, 1.5);
            assert!(s.thread.beads.iter().zip(s.thread.beads.iter().skip(1)).all(|(a, b)| a.p.y < b.p.y));
            (-s.thread.beads[0].v.y, s.thread.radius(3))
        };
        let free = (LEAVE * LEAVE + 2.0 * GRAVITY * 20.0).sqrt();
        let ((thin, _), (thick, wide)) = (foot(0.05), foot(150.0));
        assert!((thin / free - 1.0).abs() < 0.05, "{thin} for {free}");
        assert!(thick < 0.9 * free && thick > 0.4 * free, "{thick} for {free}");
        // What passes the foot is what is poured, more or less as it gulps.
        let flow = PI * wide * wide * thick;
        assert!((flow - 8.0).abs() < 2.0, "{flow}");
    }

    #[test]
    fn a_swinging_spout_lets_go_a_smooth_curve() {
        let x = |t: f32| 5.5 * (5.0 * t).sin();
        let path = (0..90).map(|k| v3(x(k as f32 / crate::RATE), 15.0, 0.0)).collect();
        let spout = Spout { path, rate: 5.0, until: 2.0, ..Spout::default() };
        let mut s = Stream::new(Liquid::kitchen(2.0), spout);
        for _ in 0..600 {
            s.advance(1.0 / 600.0, |_, _| 0.0);
        }
        // Every bit flies on with the speed it had. A hand trembles a little.
        for b in s.thread.beads.iter().filter(|b| b.born > 0.05) {
            let flies = x(b.born) + 27.5 * (5.0 * b.born).cos() * (s.thread.time - b.born);
            assert!((b.p.x - flies).abs() < 0.2, "{} for {flies}", b.p.x);
        }
        // The lowest stretch is cut where it lands, the others are alike.
        let xs: Vec<f32> = s.thread.beads.iter().skip(1).map(|b| b.p.x).collect();
        let bend = xs.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
        assert!(bend < 0.003, "a step of {bend} cm");
    }

    #[test]
    fn an_aimed_stream_comes_down_where_it_should() {
        let place = v3(-4.0, 3.0, 1.0);
        let spout = Spout { path: vec![v3(2.0, 18.0, 0.0)], rate: 30.0, until: 2.0, ..Spout::default() };
        let mut s = Stream::new(Liquid::kitchen(0.001), spout.aimed(place));
        let landed = (0..600).filter_map(|_| s.advance(1.0 / 600.0, |_, _| place.y)).last().unwrap();
        assert!((landed.at - place).len() < 0.4, "{:?}", landed.at);
        // It bends on the way: half way down it is less than half way across.
        let mid = s.thread.beads.iter().find(|b| b.p.y > 10.5).unwrap().p;
        assert!(mid.x < -1.0 - 0.3, "{mid:?}");
    }

    #[test]
    fn coffee_falls_like_a_twisted_chain_and_honey_like_a_rod() {
        // How wide a thread looks from the front, 3 to 8 cm above where it
        // lands, next to the centimetre above and below: the least and the most.
        let seen = |visc: f32| {
            let spout = Spout { path: vec![v3(0.0, 15.0, 0.0)], rate: 14.0, until: 9.0, ..Spout::default() };
            let mut s = Stream::new(Liquid::kitchen(visc), spout);
            (0..600).for_each(|_| {
                s.advance(1.0 / 720.0, |_, _| 0.0);
            });
            let now = s.thread.strand();
            let tube = crate::strand::tube(&crate::strand::between(&now, &now, 0.0), &[]);
            let wide = |k: usize| {
                let y = 3.0 + 0.25 * k as f32;
                let ring = tube.p.iter().filter(|p| (p.y - y).abs() < 0.12).map(|p| p.x);
                ring.clone().fold(f32::MIN, f32::max) - ring.fold(f32::MAX, f32::min)
            };
            let all: Vec<f32> = (0..20).map(wide).collect();
            let against = all.windows(9).map(|w| w[4] / (w.iter().sum::<f32>() / 9.0));
            (against.clone().fold(f32::MAX, f32::min), against.fold(0.0, f32::max))
        };
        let ((thin, wide), (least, most)) = (seen(0.001), seen(8.0));
        assert!(thin < 0.91 && wide > 1.07 && wide / thin < 1.7, "coffee is {thin} to {wide} times as wide");
        assert!(most / least < 1.06, "honey is {least} to {most} times as wide");
    }

    #[test]
    fn every_drop_arrives() {
        let (s, landed) = pour(60.0, 6.0);
        assert!(s.thread.beads.is_empty(), "{} beads left", s.thread.beads.len());
        // Two seconds at 8 cm^3/s, the ebb, less the swell; the first drop.
        assert!(landed > 15.0 && landed < 19.5, "{landed}");
    }
}
