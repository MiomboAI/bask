//! Liquid falling through the air as a thread.
//!
//! The thread is a chain of beads on its axis with a known volume between any
//! two. Gravity stretches it, viscosity resists, and its radius follows from
//! the volume: thick where it comes from, thin where it lands, with a drop at
//! its head and a tail that thins out when no more comes. Surface tension does
//! not slow it down: on a pour it carries about a hundredth of the momentum.
//! But it makes the section swing about round, and any waist narrower. What
//! turned slowly in the lip turns the faster the thinner it gets, as a skater
//! does, and winds the whole up like a rope.

use crate::liquid::Liquid;
use crate::strand::Strand;
use crate::stream::waver;
use crate::GRAVITY;
use em_base::{v3, V3};
use std::collections::VecDeque;
use std::f32::consts::PI;

/// A point on the thread's axis.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Bead {
    pub p: V3,
    pub v: V3,
    /// Liquid between this bead and the next one up.
    pub volume: f32,
    /// When it began to fall.
    pub born: f32,
    /// How far the section around it is from round, as an oval and with three
    /// lobes, and how fast that changes.
    pub flat: [(f32, f32); 2],
    /// How far that has turned about the axis.
    pub turned: f32,
    /// How many times over a waist around it has grown e-fold.
    pub grown: f32,
}

/// What went under during a step.
#[derive(Copy, Clone, Debug)]
pub struct Landed {
    pub at: V3,
    pub volume: f32,
    pub speed: f32,
}

/// What a thread is given at its upper end during a step.
#[derive(Copy, Clone, Debug)]
pub struct Feed {
    pub at: V3,
    pub v: V3,
    pub volume: f32,
}

/// Thinner than this, the thread snaps off where it hangs.
const THIN: f32 = 0.006;
/// Beads leave with at least this between them, in cm.
const FINE: f32 = 0.01;
/// How often the section goes in and out, once around.
const LOBES: [f32; 2] = [2.0, 3.0];
/// Turns of runny liquid where it leaves, radians per second, and how fast
/// eddies in the thread wear down what swings far.
const SPIN: f32 = 6.0;
const EDDIES: f32 = 0.3;

pub struct Thread {
    liquid: Liquid,
    /// Radius of the opening it comes from, and how heavy a drop hangs on
    /// there until it falls.
    pub mouth: f32,
    drop: f32,
    /// From the lowest bead up.
    pub beads: VecDeque<Bead>,
    /// Liquid gathered in the drop at the lower end.
    pub head: f32,
    pub time: f32,
    /// Whether it still hangs where it comes from.
    held: bool,
}

impl Thread {
    pub fn new(liquid: Liquid, mouth: f32, drop: f32) -> Thread {
        Thread { liquid, mouth, drop, beads: VecDeque::new(), head: 0.0, time: 0.0, held: false }
    }

    pub fn strand(&self) -> Strand {
        Strand {
            beads: self.beads.iter().copied().collect(),
            radius: (0..self.beads.len()).map(|i| self.radius(i)).collect(),
            head: self.head,
            held: self.held,
        }
    }

    /// Advance by `dt` and return what sank below `floor(x, z)`, the height
    /// of whatever the thread lands on.
    pub fn advance(&mut self, dt: f32, feed: Option<Feed>, floor: impl Fn(f32, f32) -> f32) -> Option<Landed> {
        self.time += dt;
        self.held = feed.is_some();
        if let Some(f) = feed {
            self.take(f);
        }
        self.fall(dt);
        self.throb(dt);
        self.land(floor)
    }

    fn take(&mut self, f: Feed) {
        let n = self.beads.len();
        if n == 0 {
            // It starts as a drop that hangs until it is heavy enough.
            self.head += f.volume;
            if self.head < self.drop {
                return;
            }
        } else if n > 1 && self.beads[n - 1].p.y - self.beads[n - 2].p.y < FINE {
            // One bead per step would be too many for a slow one.
            self.beads.pop_back();
            self.beads[n - 2].volume += f.volume;
        } else {
            self.beads[n - 1].volume = f.volume;
        }
        self.beads.push_back(Bead { p: f.at, v: f.v, volume: 0.0, born: self.time, flat: self.lip().map(|a| (a, 0.0)), turned: 0.0, grown: 0.0 });
    }

    /// Length of thread between bead `i` and the next, never quite nothing.
    fn length(&self, i: usize) -> f32 {
        (self.beads[i + 1].p.y - self.beads[i].p.y).max(1e-3)
    }

    /// How fast the thread gets longer at bead `i`, as a share per second.
    fn stretch(&self, i: usize) -> f32 {
        let i = i.min(self.beads.len().saturating_sub(2));
        self.beads.get(i + 1).map_or(0.0, |up| ((up.v.y - self.beads[i].v.y) / self.length(i)).max(0.0))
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
        // Force between beads per speed at which they part.
        let stiff = |i: usize| 3.0 * viscosity * self.beads[i].volume / self.length(i).powi(2);
        let (mut up, mut to) = (vec![0.0f32; n], vec![0.0f32; n]);
        let mut below = 0.0;
        for i in 0..n {
            let above = if i + 1 < n { stiff(i) } else { 0.0 };
            let b = &self.beads[i];
            let near = b.volume + if i > 0 { self.beads[i - 1].volume } else { 2.0 * self.head };
            let m = density * 0.5 * near.max(1e-7) / dt;
            // The opening sets the speed of the newest bead.
            let top = i + 1 == n && self.held;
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
        if !self.held && n > 2 && self.radius(n - 1) < THIN {
            self.beads.pop_back();
            self.beads.back_mut().unwrap().volume = 0.0;
        }
    }

    /// How runny the liquid is where it leaves: 1 swings freely, 0 creeps.
    fn runny(&self) -> f32 {
        let (pull, wear) = restore(&self.liquid, self.mouth, LOBES[0]);
        1.0 / (1.0 + wear / pull.sqrt())
    }

    /// How far from round a lip lets it go: over a rim runny liquid comes as a
    /// flat tongue, thicker on one side, thick liquid gathers first.
    fn lip(&self) -> [f32; 2] {
        [0.05 + 0.33 * self.runny(), 0.14 * self.runny()]
    }

    /// Surface tension wants the section round. Runny liquid overshoots, so
    /// that the thread is wide one way, then the other, all the way down, like
    /// the links of a chain. And it wants drops: it squeezes the thread where
    /// that is thin already.
    fn throb(&mut self, dt: f32) {
        let spin = SPIN * self.runny();
        for i in 0..self.beads.len() {
            let (r, thins) = (self.radius(i).max(THIN), self.stretch(i));
            for (k, lobes) in LOBES.into_iter().enumerate() {
                let (pull, wear) = restore(&self.liquid, r, lobes);
                let (a, v) = self.beads[i].flat[k];
                // As the thread gets thinner, what swings has less far to go
                // and keeps its impulse: it swings the faster.
                self.beads[i].flat[k] = swing((a, v), pull, 2.0 * wear - thins + EDDIES * v.abs(), dt);
            }
            let (pull, wear) = restore(&self.liquid, r, LOBES[0]);
            // Rayleigh's pace for the waist that grows fastest.
            let pace = 0.14 * pull.sqrt();
            let b = &mut self.beads[i];
            b.grown += dt * pace * pace / (pace + wear);
            b.turned += dt * spin * (self.mouth / r).powi(2) * (1.0 + 0.5 * waver(0.6 * b.born, 37.0));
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
            flat: std::array::from_fn(|k| (a.flat[k].0 + (b.flat[k].0 - a.flat[k].0) * f, a.flat[k].1 + (b.flat[k].1 - a.flat[k].1) * f)),
            turned: a.turned + (b.turned - a.turned) * f,
            grown: a.grown + (b.grown - a.grown) * f,
        };
        Some(Landed { at, volume, speed })
    }

    pub fn total(&self) -> f32 {
        self.head + self.beads.iter().map(|b| b.volume).sum::<f32>()
    }
}

/// Square of the pace at which a thread of radius `r` with so many `lobes`
/// swings about round, and the rate at which viscosity wears that down
/// (Rayleigh 1879).
fn restore(l: &Liquid, r: f32, lobes: f32) -> (f32, f32) {
    let m = lobes;
    (m * (m * m - 1.0) * l.tension / (l.density * r.powi(3)), 2.0 * m * (m - 1.0) * l.viscosity / (l.density * r * r))
}

/// Where something that swings is after `dt`, and how fast: exactly, because
/// a thin thread swings about in three steps, and any shortcut would take it
/// for one of honey. `pull` is the square of its pace, `drag` what it loses.
fn swing((a, v): (f32, f32), pull: f32, drag: f32, dt: f32) -> (f32, f32) {
    let half = 0.5 * drag;
    let s2 = half * half - pull;
    let w = s2.abs().sqrt().max(1e-6);
    let (c, s) = if s2 < 0.0 {
        let fade = (-half * dt).exp();
        (fade * (w * dt).cos(), fade * (w * dt).sin() / w)
    } else {
        // It creeps back without overshooting.
        let (slow, fast) = (((w - half) * dt).exp(), ((-w - half) * dt).exp());
        (0.5 * (slow + fast), 0.5 * (slow - fast) / w)
    };
    (a * c + (v + half * a) * s, v * c - (pull * a + half * v) * s)
}
