//! How a hand lets go of things: dice thrown across a table, fruit tipped out
//! of a punnet, ice over the rim of a glass.
//!
//! What comes one by one and straight down looks as if a machine dealt it. A
//! hand takes what it can hold and opens, and all of that is gone within a
//! tenth of a second or two: side by side, at one speed, each with a spin of
//! its own.

use em_base::{v3, Aabb, Xf, V3};
use em_sim::GRAVITY;
use std::f32::consts::TAU;

/// How much one tips out at once, in cm^3 of what things are made of.
const HANDFUL: f32 = 250.0;
/// Seconds from one handful to the next: as many as fit when it is said how
/// long all of it takes.
const NEXT: f32 = 0.85;
/// How far things are meant to go on where they land: so many times their own
/// size, but not farther than this in cm.
const RUN: (f32, f32) = (6.0, 14.0);
/// What stops a brick on its way, and what a ball, as shares of its weight. A
/// brick slides, hops and tumbles, which is a little less than what rubs.
const DRAG: (f32, f32) = (0.30, 0.04);
/// Ways to throw, as far to the right and to the back, the best first: one sits
/// on the near side of a table. These are the cosines and sines of 22, 158, 60,
/// 120, -20 and 200 degrees. A compiler that works them out itself may round
/// the last digit otherwise than the machine does, and dice that begin so much
/// elsewhere end up in another place.
const WAYS: [(f32, f32); 6] = [
    (0.927_183_87, 0.374_606_6),
    (-0.927_183_87, 0.374_606_6),
    (0.5, 0.866_025_4),
    (-0.5, 0.866_025_4),
    (0.939_692_6, -0.342_020_13),
    (-0.939_692_6, -0.342_020_13),
];
/// A thing waits for those before it a tenth of the time in which it falls
/// through its own size, and this often at most: they are far away by then.
const PATIENCE: usize = 1_000;
/// Differences in speed between things that leave one hand, as shares of it:
/// along the way and across.
const UNEVEN: (f32, f32) = (0.08, 0.07);

/// What a hand is about to do.
pub(super) struct Toss {
    /// Middle of the opening that things leave through, and its radius.
    pub lip: V3,
    pub wide: f32,
    /// In cm/s, common to all.
    pub speed: V3,
    /// In turns per second, on top of what each has for itself.
    pub spin: V3,
    pub after: f32,
    pub over: Option<f32>,
}

/// How one thing leaves the hand.
pub(super) struct Leaving {
    pub after: f32,
    /// Moves its middle from the origin to where it is let go.
    pub pose: Xf,
    pub speed: V3,
    /// In turns per second.
    pub spin: V3,
}

/// The place that things are let go for.
pub(super) struct Goal {
    /// Where they are to end up.
    pub at: V3,
    /// Radius of the mouth, if that is in a vessel; what goes in stays there.
    pub mouth: Option<f32>,
    /// How far one can go from there without falling off.
    pub room: f32,
}

impl Goal {
    /// Speed at which things of a `size` go on just far enough after they have
    /// fallen for `fall` seconds, and how far that is. `round` is 1 for balls
    /// and 0 for bricks.
    pub fn speed(&self, size: f32, round: f32, fall: f32) -> (f32, f32) {
        if let Some(r) = self.mouth {
            return (0.5 * r / fall.max(0.1), 0.0);
        }
        let run = (RUN.0 * size).min(RUN.1).min(0.7 * self.room);
        let drag = DRAG.0 + (DRAG.1 - DRAG.0) * round;
        ((2.0 * GRAVITY * drag * run).sqrt(), run)
    }

    /// Where a hand is that lets go `high` over the goal at `speed`, so that
    /// what has fallen and then gone on for `run` ends up there; and the way it
    /// throws. It keeps clear of what stands about.
    pub fn lip(&self, high: f32, speed: f32, run: f32, wide: f32, about: &[Aabb]) -> (V3, V3) {
        let fall = (2.0 * high.max(0.1) / GRAVITY).sqrt();
        let from = |way: V3| self.at + V3::Y * high - way * (speed * fall + run);
        let clear = |way: &V3| {
            let lip = from(*way);
            let flight = (0..=8).map(|k| k as f32 / 8.0 * fall);
            let path = flight.map(|t| lip + *way * (speed * t) - V3::Y * (0.5 * GRAVITY * t * t));
            let margin = V3::splat(wide);
            path.into_iter().all(|p| about.iter().all(|b| !b.meets(&Aabb::new(p - margin, p + margin))))
        };
        let ways = WAYS.map(|(right, back)| v3(right, 0.0, -back));
        let way = ways.iter().find(|w| clear(w)).unwrap_or(&ways[0]);
        (from(*way), *way)
    }
}

/// Radius of the opening for as many things as leave it together.
pub(super) fn opening(size: f32, together: usize) -> f32 {
    0.5 * size * (together as f32).cbrt()
}

/// How many handfuls `n` things make that fill so many cm^3.
pub(super) fn handfuls(n: usize, volume: f32, over: Option<f32>) -> usize {
    let full = (volume / HANDFUL).ceil();
    let often = over.map_or(1.0, |o| (o / NEXT).round());
    (full.max(often) as usize).clamp(1, n.max(1))
}

impl Toss {
    /// How things of these `sizes` leave, in `hands` handfuls. No two are in the
    /// same place.
    pub fn leave(&self, sizes: &[f32], hands: usize, mut draw: impl FnMut() -> f32) -> Vec<Leaving> {
        let n = sizes.len();
        let mut out: Vec<Leaving> = Vec::with_capacity(n);
        let each = self.over.map_or(NEXT, |o| o / hands as f32);
        for h in 0..hands {
            let (from, to) = (h * n / hands, (h + 1) * n / hands);
            let begin = self.after + each * (h as f32 + if h > 0 { 0.3 * (draw() - 0.5) } else { 0.0 });
            // A hand is not twice in the same place.
            let off = v3(draw() - 0.5, 0.3 * (draw() - 0.5), draw() - 0.5) * if h > 0 { 0.7 * self.wide } else { 0.0 };
            let first = out.len();
            let mut clock = begin;
            for size in &sizes[from..to] {
                let one = self.next(self.lip + off, *size, &out[first..], &sizes[from..], &mut clock, &mut draw);
                out.push(one);
            }
            // One handful takes as long as it is said to.
            if let (1, Some(over)) = (hands, self.over) {
                let slower = (over / (clock - begin).max(1e-3)).max(1.0);
                out[first..].iter_mut().for_each(|l| l.after = begin + (l.after - begin) * slower);
            }
        }
        out
    }

    /// The next to leave after those that are `gone`, as soon as there is room.
    /// So late that the clock no longer tells tenths of a second there never is.
    fn next(&self, lip: V3, size: f32, gone: &[Leaving], sizes: &[f32], clock: &mut f32, draw: &mut impl FnMut() -> f32) -> Leaving {
        let v = self.speed.len();
        let along = if v > 1.0 { self.speed / v } else { -V3::Y };
        let (u, w) = along.basis();
        // Time in which it falls through its own size.
        let pace = (size / GRAVITY).sqrt();
        let wait = pace * (0.3 + 0.9 * draw());
        // The first goes when it is said to.
        *clock += if gone.is_empty() { 0.0 } else { wait };
        let mut patience = PATIENCE;
        let place = loop {
            patience -= 1;
            let spot = (0..6).find_map(|_| {
                let (d, a) = (self.wide * draw().sqrt(), draw() * TAU);
                let p = lip + (u * a.cos() + w * a.sin()) * d;
                let clear = |(g, s): (&Leaving, &f32)| {
                    let t = *clock - g.after;
                    let there = g.pose.o + g.speed * t - V3::Y * (0.5 * GRAVITY * t * t);
                    (there - p).len() > 0.52 * (size + s)
                };
                (patience == 0 || gone.iter().zip(sizes).all(clear)).then_some(p)
            });
            match spot {
                Some(p) => break p,
                None => *clock += 0.1 * pace,
            }
        };
        let mut odd = || 2.0 * draw() - 1.0;
        let speed = self.speed * (1.0 + UNEVEN.0 * odd()) + (u * odd() + w * odd()) * (UNEVEN.1 * v);
        // It rolls off the fingers, and besides turns its own way.
        let own = v3(odd(), odd(), odd()).norm();
        let rolls = V3::Y.cross(along) * (v / (0.5 * TAU * size));
        let spin = self.spin + rolls * (0.6 + 0.2 * odd()) + own * (0.7 + 0.5 * odd() + 0.1 * rolls.len());
        let turn = Xf::rotate(own, 0.5 * TAU * odd());
        Leaving { after: *clock, pose: Xf::translate(place) * turn, speed, spin }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_opens_wherever_and_whenever_it_is() {
        let goal = Goal { at: V3::ZERO, mouth: None, room: 40.0 };
        for (high, after) in [(20.0, 0.0), (-5.0, 0.0), (0.0, 3_000.0), (20.0, 1e8)] {
            let (lip, way) = goal.lip(high, 30.0, 6.0, 2.0, &[]);
            let toss = Toss { lip, wide: 2.0, speed: way * 30.0, spin: V3::ZERO, after, over: None };
            let mut rng = em_base::hash::Rng::new(5);
            let gone = toss.leave(&[1.4; 12], 1, || rng.f());
            assert!(gone.len() == 12 && gone.iter().all(|l| l.after >= after && l.pose.o.len() < 100.0), "from {high} after {after}");
        }
    }

    #[test]
    fn the_ways_to_throw_are_the_angles_they_are_said_to_be() {
        for ((right, back), degrees) in WAYS.into_iter().zip([22.0f32, 158.0, 60.0, 120.0, -20.0, 200.0]) {
            let a = degrees.to_radians();
            assert!((right - a.cos()).hypot(back - a.sin()) < 1e-6, "{degrees}");
        }
    }
}
