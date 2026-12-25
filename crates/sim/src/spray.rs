//! What a splash throws into the air: crowns, and drops that come off them and
//! fall back.

use crate::bubbles::Bubble;
use crate::crown::{Blow, Crown, Sheet};
use crate::liquid::Liquid;
use crate::GRAVITY;
use em_base::V3;
use std::f32::consts::PI;

struct Flying {
    ball: Bubble,
    v: V3,
}

/// A drop that has fallen back on a surface.
#[derive(Copy, Clone, Debug)]
pub struct Fallen {
    pub at: V3,
    pub speed: f32,
    pub r: f32,
}

#[derive(Default)]
pub struct Spray {
    crowns: Vec<(u32, Crown)>,
    drops: Vec<Flying>,
    next: u32,
}

/// A spray at the end of a tick.
#[derive(Clone, Debug, Default)]
pub struct Airborne {
    /// Crowns by their numbers.
    pub crowns: Vec<(u32, Sheet)>,
    pub drops: Vec<Bubble>,
}

impl Fallen {
    pub fn volume(&self) -> f32 {
        4.0 / 3.0 * PI * self.r.powi(3)
    }
}

impl Spray {
    /// Something falls in, with as much `room` around it as a crown asks for.
    pub fn splash(&mut self, blow: Blow, liquid: &Liquid, room: impl Fn(f32, (f32, f32)) -> f32) {
        if blow.force(liquid) > 0.0 {
            self.crowns.push((self.next, Crown::new(blow, *liquid, self.next, room)));
            self.next += 1;
        }
    }

    /// Go on for `dt` over a surface at height `top`; what has fallen below it
    /// is no longer part of the spray.
    pub fn advance(&mut self, dt: f32, top: f32) -> Vec<Fallen> {
        let mut off = vec![];
        self.crowns.iter_mut().for_each(|c| c.1.advance(dt, &mut off));
        self.crowns.retain(|c| c.1.up());
        for (p, v, r) in off {
            self.drops.push(Flying { ball: Bubble { id: self.next, p, r }, v });
            self.next += 1;
        }
        let mut fallen = vec![];
        self.drops.retain_mut(|d| {
            d.v.y -= GRAVITY * dt;
            d.ball.p += d.v * dt;
            let under = d.ball.p.y < top;
            if under {
                fallen.push(Fallen { at: d.ball.p, speed: d.v.len(), r: d.ball.r });
            }
            !under
        });
        fallen
    }

    /// Liquid in the air, in cm^3.
    pub fn volume(&self) -> f32 {
        let drops = self.drops.iter().map(|d| 4.0 / 3.0 * PI * d.ball.r.powi(3)).sum::<f32>();
        self.crowns.iter().map(|c| c.1.volume()).sum::<f32>() + drops
    }

    pub fn state(&self) -> Airborne {
        Airborne { crowns: self.crowns.iter().map(|(i, c)| (*i, c.sheet())).collect(), drops: self.drops.iter().map(|d| d.ball).collect() }
    }
}
