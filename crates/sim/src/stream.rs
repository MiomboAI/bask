//! Liquid falling through the air as a thread.
//!
//! The thread is a chain of beads on its axis with a known volume between any
//! two. Gravity stretches it, viscosity resists, and its radius follows from
//! the volume: thick at the spout, thin where it lands, with a drop at its
//! head and a tail that thins out when the pouring stops. Surface tension is
//! left out: on a pour it carries about a hundredth of the momentum.

use crate::liquid::Liquid;
use crate::strand::Strand;
use crate::GRAVITY;
use em_base::{v3, V3, V3x8};
use em_field::noise;
use std::collections::VecDeque;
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

    /// Everything that sets it apart from others.
    pub fn numbers(&self) -> impl Iterator<Item = f32> + '_ {
        let path = [&self.fling].into_iter().chain(&self.path).flat_map(|p| [p.x, p.y, p.z]);
        [self.rate, self.from, self.until].into_iter().chain(path)
    }
}

/// A point on the thread's axis.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Bead {
    pub p: V3,
    pub v: V3,
    /// Liquid between this bead and the next one up.
    pub volume: f32,
    /// When it left the spout.
    pub born: f32,
    /// How far the section around it is from round, and how fast that changes.
    pub flat: (f32, f32),
}

/// What went under during a step.
#[derive(Copy, Clone, Debug)]
pub struct Landed {
    pub at: V3,
    pub volume: f32,
    pub speed: f32,
}

/// Seconds a pour takes to swell to its full rate, and to run dry.
const SWELL: f32 = 0.12;
const EBB: f32 = 0.7;
/// Speed at the opening, cm/s: that of a jug tipped by hand. What varies with
/// the rate is how wide the liquid runs over the lip.
const LEAVE: f32 = 14.0;
/// The most it is flung sideways, by a narrow spout.
const FLING: f32 = 70.0;
/// Thinner than this, the thread snaps off the spout.
const THIN: f32 = 0.006;

pub struct Stream {
    liquid: Liquid,
    spout: Spout,
    /// From the lowest bead up.
    pub beads: VecDeque<Bead>,
    /// Liquid gathered in the drop at the lower end.
    pub head: f32,
    pub time: f32,
}

impl Stream {
    pub fn new(liquid: Liquid, spout: Spout) -> Stream {
        Stream { liquid, spout, beads: VecDeque::new(), head: 0.0, time: 0.0 }
    }

    /// Radius of the opening.
    pub fn mouth(&self) -> f32 {
        (self.spout.rate / (PI * LEAVE)).sqrt()
    }

    /// The path is rounded into a curve of steady acceleration (a cubic
    /// B-spline): what falls keeps the speed it left with, so that any jump
    /// in the speed of the spout would grow into a step of the thread.
    fn opening(&self, t: f32) -> V3 {
        let x = (t * crate::RATE).max(0.0);
        let (k, f, path) = (x as usize, x.fract(), &self.spout.path);
        let at = |k: usize| path[k.saturating_sub(1).min(path.len() - 1)];
        let g = 1.0 - f;
        let weights = [g * g * g, 4.0 - 6.0 * f * f + 3.0 * f * f * f, 4.0 - 6.0 * g * g + 3.0 * g * g * g, f * f * f];
        let p = (0..4).fold(V3::ZERO, |p, i| p + at(k + i) * (weights[i] / 6.0));
        // No hand is perfectly still.
        p + v3(waver(t * 1.3, 0.0), 0.0, waver(t * 1.3, 5.0)) * 0.1
    }

    /// cm^3 per second leaving the spout.
    fn rate(&self, t: f32) -> f32 {
        let Spout { rate, from, until, .. } = self.spout;
        let swell = if t < from { 0.0 } else { (0.4 + (t - from) / SWELL).min(1.0) };
        let ebb = (1.0 - (t - until) / EBB).clamp(0.0, 1.0);
        rate * swell * ebb * ebb * (1.0 + 0.12 * waver(t * 2.1, 9.0))
    }

    /// Whether the thread still hangs from the spout.
    pub fn held(&self) -> bool {
        self.rate(self.time) > 0.0
    }

    pub fn strand(&self) -> Strand {
        Strand {
            beads: self.beads.iter().copied().collect(),
            radius: (0..self.beads.len()).map(|i| self.radius(i)).collect(),
            head: self.head,
            held: self.held(),
        }
    }

    /// Advance by `dt` and return what sank below `floor(x, z)`, the height
    /// of whatever the thread lands on.
    pub fn advance(&mut self, dt: f32, floor: impl Fn(f32, f32) -> f32) -> Option<Landed> {
        self.time += dt;
        self.pour(dt);
        self.fall(dt);
        self.throb(dt);
        self.land(floor)
    }

    fn pour(&mut self, dt: f32) {
        let (t, q) = (self.time, self.rate(self.time));
        if q <= 0.0 {
            return;
        }
        let (p, before) = (self.opening(t), self.opening(t - dt));
        let sideways = (p - before) / dt + self.spout.fling;
        match self.beads.back_mut() {
            Some(b) => b.volume = q * dt,
            // It starts as a drop that hangs until it is heavy enough.
            None => {
                self.head += q * dt;
                if self.head < 0.7 * PI * self.mouth().powi(3) {
                    return;
                }
            }
        }
        let v = v3(sideways.x, -LEAVE, sideways.z);
        self.beads.push_back(Bead { p, v, volume: 0.0, born: t, flat: (self.lip(), 0.0) });
    }

    /// Length of thread between bead `i` and the next, never quite nothing.
    fn length(&self, i: usize) -> f32 {
        (self.beads[i + 1].p.y - self.beads[i].p.y).max(1e-3)
    }

    /// Radius of the thread around bead `i`.
    pub fn radius(&self, i: usize) -> f32 {
        let (lo, hi) = (i.saturating_sub(1), (i + 1).min(self.beads.len() - 1));
        let volume: f32 = (lo..hi).map(|k| self.beads[k].volume).sum();
        let length: f32 = (lo..hi).map(|k| self.length(k)).sum();
        if length > 0.0 { (volume / (PI * length)).sqrt() } else { 0.0 }
    }

    /// The point of the axis with so much of the liquid below it, and the
    /// radius there.
    pub fn above(&self, below: f32) -> Option<(V3, f32)> {
        let mut left = below - self.head;
        if left < 0.0 {
            return self.beads.front().map(|b| (b.p, (self.head * 0.75 / PI).cbrt()));
        }
        for (i, b) in self.beads.iter().enumerate().take(self.beads.len().saturating_sub(1)) {
            if left < b.volume {
                let f = left / b.volume;
                return Some((b.p.mix(self.beads[i + 1].p, f), self.radius(i) * (1.0 - f) + self.radius(i + 1) * f));
            }
            left -= b.volume;
        }
        None
    }

    /// New speeds from weight and stretching, all at once (backward Euler, a
    /// tridiagonal system), then new places.
    fn fall(&mut self, dt: f32) {
        let n = self.beads.len();
        if n == 0 {
            return;
        }
        let Liquid { density, viscosity, .. } = self.liquid;
        let held = self.held();
        // Force between beads per speed at which they part.
        let stiff = |i: usize| 3.0 * viscosity * self.beads[i].volume / self.length(i).powi(2);
        let (mut up, mut to) = (vec![0.0f32; n], vec![0.0f32; n]);
        let mut below = 0.0;
        for i in 0..n {
            let above = if i + 1 < n { stiff(i) } else { 0.0 };
            let b = &self.beads[i];
            let near = b.volume + if i > 0 { self.beads[i - 1].volume } else { 2.0 * self.head };
            let m = density * 0.5 * near.max(1e-7) / dt;
            // The spout sets the speed of the newest bead.
            let top = i + 1 == n && held;
            let (link, diag, rhs) = if top { (0.0, 1.0, b.v.y) } else { (below, m + above + below, m * (b.v.y - GRAVITY * dt)) };
            // Forward elimination.
            let (pu, pt) = if i > 0 { (up[i - 1], to[i - 1]) } else { (0.0, 0.0) };
            let d = diag + link * pu;
            up[i] = -above / d;
            to[i] = (rhs + link * pt) / d;
            below = above;
        }
        for i in (0..n).rev() {
            let next = if i + 1 < n { to[i + 1] } else { 0.0 };
            to[i] -= up[i] * next;
            let b = &mut self.beads[i];
            b.v.y = to[i];
            b.p += b.v * dt;
        }
        // Once dry, the thread hangs on until it is too thin.
        if !held && n > 2 && self.radius(n - 1) < THIN {
            self.beads.pop_back();
            self.beads.back_mut().unwrap().volume = 0.0;
        }
    }

    /// How runny the liquid is where it leaves: 1 swings freely, 0 creeps.
    fn runny(&self) -> f32 {
        let (pull, wear) = restore(&self.liquid, self.mouth());
        1.0 / (1.0 + wear / pull.sqrt())
    }

    /// How far from round a lip lets it go. Thick liquids gather first.
    fn lip(&self) -> f32 {
        0.05 + 0.2 * self.runny()
    }

    /// Surface tension wants the section round. Runny liquid overshoots, so
    /// that the thread is wide one way, then the other, all the way down.
    fn throb(&mut self, dt: f32) {
        for i in 0..self.beads.len() {
            let (pull, wear) = restore(&self.liquid, self.radius(i).max(THIN));
            let (a, v) = self.beads[i].flat;
            // Both laws at the end of the step, solved together.
            let v = (v - dt * pull * a) / (1.0 + 2.0 * dt * wear + dt * dt * pull);
            self.beads[i].flat = (a + dt * v, v);
        }
    }

    fn land(&mut self, floor: impl Fn(f32, f32) -> f32) -> Option<Landed> {
        let first = *self.beads.front()?;
        let y = floor(first.p.x, first.p.z);
        if first.p.y >= y {
            return None;
        }
        let (at, speed) = (v3(first.p.x, y, first.p.z), -first.v.y);
        let mut volume = std::mem::take(&mut self.head);
        while self.beads.len() > 1 && self.beads[1].p.y <= y {
            volume += self.beads.pop_front().unwrap().volume;
        }
        if self.beads.len() == 1 {
            self.beads.clear();
            return Some(Landed { at, volume, speed });
        }
        // The lowest stretch is cut where it goes under.
        let (a, b) = (self.beads[0], self.beads[1]);
        let f = ((y - a.p.y) / (b.p.y - a.p.y)).clamp(0.0, 1.0);
        volume += a.volume * f;
        self.beads[0] = Bead {
            p: a.p.mix(b.p, f),
            v: a.v.mix(b.v, f),
            volume: a.volume * (1.0 - f),
            born: a.born + (b.born - a.born) * f,
            flat: (a.flat.0 + (b.flat.0 - a.flat.0) * f, a.flat.1 + (b.flat.1 - a.flat.1) * f),
        };
        Some(Landed { at, volume, speed })
    }

    pub fn total(&self) -> f32 {
        self.head + self.beads.iter().map(|b| b.volume).sum::<f32>()
    }
}

/// Square of the pace at which a flattened thread of radius `r` swings about
/// round, and the rate at which viscosity wears that down.
fn restore(l: &Liquid, r: f32) -> (f32, f32) {
    (6.0 * l.tension / (l.density * r.powi(3)), 4.0 * l.viscosity / (l.density * r * r))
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
            assert!(s.beads.iter().zip(s.beads.iter().skip(1)).all(|(a, b)| a.p.y < b.p.y));
            (-s.beads[0].v.y, s.radius(3))
        };
        let free = (LEAVE * LEAVE + 2.0 * GRAVITY * 20.0).sqrt();
        let ((thin, _), (thick, wide)) = (foot(0.05), foot(150.0));
        assert!((thin / free - 1.0).abs() < 0.05, "{thin} for {free}");
        assert!(thick < 0.9 * free && thick > 0.4 * free, "{thick} for {free}");
        // What passes the foot is what is poured.
        let flow = PI * wide * wide * thick;
        assert!((flow - 8.0).abs() < 1.5, "{flow}");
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
        for b in s.beads.iter().filter(|b| b.born > 0.05) {
            let flies = x(b.born) + 27.5 * (5.0 * b.born).cos() * (s.time - b.born);
            assert!((b.p.x - flies).abs() < 0.2, "{} for {flies}", b.p.x);
        }
        // The lowest stretch is cut where it lands, the others are alike.
        let xs: Vec<f32> = s.beads.iter().skip(1).map(|b| b.p.x).collect();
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
        let mid = s.beads.iter().find(|b| b.p.y > 10.5).unwrap().p;
        assert!(mid.x < -1.0 - 0.3, "{mid:?}");
    }

    #[test]
    fn every_drop_arrives() {
        let (s, landed) = pour(60.0, 6.0);
        assert!(s.beads.is_empty(), "{} beads left", s.beads.len());
        // Two seconds at 8 cm^3/s, the ebb, less the swell; the first drop.
        assert!(landed > 15.0 && landed < 19.5, "{landed}");
    }
}
