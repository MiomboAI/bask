//! Solid things in a liquid: it carries them, slows them down and climbs them,
//! and they push it aside.

use crate::form::Form;
use crate::liquid::Liquid;
use crate::waves::Waves;
use crate::{Quat, GRAVITY};
use em_base::{v3, V3};
use std::f32::consts::PI;

/// A body as the liquid around it sees it.
#[derive(Copy, Clone)]
pub struct Swimmer<'a> {
    pub form: &'a Form,
    /// Weight in g.
    pub mass: f32,
    /// Centre and turn, velocity and spin.
    pub x: V3,
    pub q: Quat,
    pub v: V3,
    pub w: V3,
}

impl Swimmer<'_> {
    /// Radius of a ball of the same volume.
    pub fn round(&self) -> f32 {
        (self.form.volume * 0.75 / PI).cbrt()
    }
}

/// How a liquid takes hold of a body.
#[derive(Copy, Clone, Debug, Default)]
pub struct Hold {
    /// Weight of the liquid that made way, in dyn, away from the surface, and
    /// where it acts.
    pub lift: V3,
    pub at: V3,
    /// Mass of liquid that has to move along, in g.
    pub along: f32,
    /// Resistance per speed relative to `flow`, and per spin.
    pub drag: f32,
    pub curb: f32,
    pub flow: V3,
}

/// What has passed between a pool and one of the bodies in it.
#[derive(Copy, Clone, Debug, Default)]
pub struct Guest {
    /// Volume under the surface, and momentum the liquid has taken along.
    pub sunk: f32,
    along: f32,
    /// Height of the surface where it is.
    pub top: f32,
}

/// Height in cm to which a liquid climbs a wet side, and how far from it that
/// can be seen.
const CLIMB: (f32, f32) = (0.1, 0.13);

/// The surface around a body: height and slopes at its centre.
#[derive(Copy, Clone, Debug)]
struct Around {
    top: f32,
    lean: (f32, f32),
}

impl Around {
    /// Of a liquid that would stand level at `top`.
    fn new(waves: &Waves, top: f32, b: &Swimmer) -> Around {
        let r = 0.7 * b.round();
        let at = [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].map(|(x, z)| waves.sample(b.x.x + x, b.x.z + z));
        let mean = |f: fn(&(f32, f32, f32)) -> f32| at.iter().map(f).sum::<f32>() / at.len() as f32;
        Around { top: top + mean(|s| s.0), lean: (mean(|s| s.1), mean(|s| s.2)) }
    }

    /// Share of a body that is under the surface, and the middle of that.
    fn dip(&self, b: &Swimmer) -> (f32, V3) {
        let (mut all, mut middle) = (0.0, V3::ZERO);
        for &g in &b.form.grains {
            let g = b.q.turn(g);
            // A grain stands for all that is around it.
            let deep = self.top + self.lean.0 * g.x + self.lean.1 * g.z - (b.x.y + g.y);
            let under = (deep / b.form.grain + 0.5).clamp(0.0, 1.0);
            all += under;
            middle += g * under;
        }
        (all / b.form.grains.len() as f32, b.x + if all > 0.0 { middle / all } else { V3::ZERO })
    }
}

impl Guest {
    /// Let a body and the liquid act on each other for `dt`. `top` is where
    /// the surface would be without waves.
    pub fn meet(&mut self, b: &Swimmer, waves: &mut Waves, liquid: &Liquid, top: f32, dt: f32) -> Hold {
        let around = Around::new(waves, top, b);
        let (share, middle) = around.dip(b);
        // A body that has just come knows nothing of how the surface moves.
        let rises = if self.sunk > 0.0 { (around.top - self.top) / dt } else { 0.0 };
        self.top = around.top;
        let up = v3(-around.lean.0, 1.0, -around.lean.1).norm();
        let flow = V3::Y * rises.clamp(-40.0, 40.0) * (4.0 * share * (1.0 - share)).min(1.0);
        let hold = Hold { flow, at: middle, ..Hold::new(liquid, b, share, up) };
        self.push(b, &hold, share, waves, dt);
        hold
    }

    /// What the body does to the surface.
    fn push(&mut self, b: &Swimmer, hold: &Hold, share: f32, waves: &mut Waves, dt: f32) {
        let r = b.round();
        // What it takes the place of comes up around it.
        let sunk = b.form.volume * share;
        if sunk != self.sunk {
            waves.add(b.x.x, b.x.z, 1.3 * r, sunk - self.sunk);
            self.sunk = sunk;
        }
        // What slows it down drives the liquid; less of that is seen above
        // the deeper it is.
        let fall = -b.v.y;
        let along = hold.along * fall;
        let deep = ((self.top - b.x.y) / r).max(0.0);
        let blow = (along - self.along + hold.drag * (fall + hold.flow.y) * dt) * (-0.8 * deep).exp();
        self.along = along;
        if share > 0.0 {
            waves.press(b.x.x, b.x.z, r, blow / (PI * r * r * dt), dt);
        }
    }
}

impl Hold {
    /// On a body of which `share` is under a surface that faces `up`.
    fn new(liquid: &Liquid, b: &Swimmer, share: f32, up: V3) -> Hold {
        let Liquid { density, viscosity, .. } = *liquid;
        let (r, volume) = (b.round(), b.form.volume);
        let along = 0.5 * density * volume * share;
        let face = PI * r * r * share.powf(0.67);
        // Blunt things drag a wake behind them; bobbing ones spend their swing
        // on waves; and a thick liquid has to be sheared out of the way.
        let wake = 0.3 * density * face * b.v.len();
        let waves = 1.4 * share * (1.0 - share) * (density * GRAVITY * PI * r * r * (b.mass + along)).sqrt();
        Hold {
            lift: up * (density * volume * share * GRAVITY),
            along,
            drag: wake + waves + 6.0 * PI * viscosity * r * share,
            curb: (8.0 * PI * viscosity * r.powi(3) + 0.4 * density * r.powi(5) * b.w.len()) * share + 0.3 * waves * r * r,
            ..Hold::default()
        }
    }

    /// Change the velocity and spin of a body within `dt`, in which its own
    /// weight has pulled it down already. `turning` is its moment of inertia.
    pub fn act(&self, b: &Swimmer, turning: f32, dt: f32) -> (V3, V3) {
        let heavy = b.mass + self.along;
        let v = b.v + (V3::Y * (GRAVITY * self.along) + self.lift) * (dt / heavy);
        let k = 1.0 / (1.0 + dt * self.drag / heavy);
        let twist = (self.at - b.x).cross(self.lift) * (dt / turning);
        (self.flow + (v - self.flow) * k, (b.w + twist) / (1.0 + dt * self.curb / turning))
    }
}

/// How the surface climbs a body at `x`, turned by `q`: height and slopes
/// around `p`, a point of the surface without it.
pub fn collar(form: &Form, (x, q): (V3, Quat), p: V3) -> (f32, f32, f32) {
    let p = p - x;
    if p.len2() > (form.radius + 5.0 * CLIMB.1).powi(2) {
        return (0.0, 0.0, 0.0);
    }
    let (d, n) = form.skin.smooth(q.back().turn(p));
    let n = q.turn(n);
    let up = CLIMB.0 * (-d.max(0.0) / CLIMB.1).exp();
    let k = if d > 0.0 { -up / CLIMB.1 } else { 0.0 };
    (up, k * n.x, k * n.z)
}
