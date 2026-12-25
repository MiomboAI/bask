//! Air dragged under by a falling thread: bubbles that go down with it, are
//! tossed about, rise, gather at the surface and burst.

use crate::bubbles::Bubble;
use crate::eddies::eddies;
use crate::liquid::Liquid;
use crate::vessel::Vessel;
use crate::GRAVITY;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::f32::consts::{PI, TAU};

/// A bubble and what becomes of it.
struct Tossed {
    b: Bubble,
    /// Seconds it lasts once it is at the surface.
    left: f32,
}

/// Where a thread goes under, and how hard.
#[derive(Copy, Clone, Debug)]
pub struct Plunge {
    pub at: V3,
    pub r: f32,
    pub speed: f32,
    /// cm^3 per second.
    pub rate: f32,
}

pub struct Froth {
    all: Vec<Tossed>,
    rng: Rng,
    next: u32,
    /// Air that has gone under but is not yet a bubble, and the size of the
    /// one it will make.
    due: f32,
    size: f32,
    /// How many turns the eddies have made.
    age: f32,
    liquid: Liquid,
}

/// Speed below which a thread slips in without air, cm/s.
const QUIET: f32 = 80.0;
/// Share of a thread's volume that it takes along as air for every metre per
/// second above that.
const AIR: f32 = 0.03;
/// Middle size.
const SIZE: f32 = 0.055;
/// Width in cm of the eddies that carry bubbles about.
const EDDY: f32 = 1.4;

/// Is it at the surface, which is at height `top`?
pub fn afloat(b: &Bubble, top: f32) -> bool {
    b.p.y > top - 1.3 * b.r
}

impl Froth {
    pub fn new(liquid: Liquid) -> Froth {
        Froth { all: vec![], rng: Rng::new(0x62756262), next: 0, due: 0.0, size: SIZE, age: 0.0, liquid }
    }

    /// Go on for `dt` in liquid standing `level` high in `vessel`.
    pub fn advance(&mut self, dt: f32, vessel: &Vessel, level: f32, jets: &[Plunge]) {
        jets.iter().for_each(|j| self.entrain(dt, j));
        let (top, foot) = (vessel.foot.y + level, vessel.foot);
        let churn = jets.iter().map(|j| j.rate * j.speed).sum::<f32>() / vessel.volume(level).max(5.0);
        let nu = self.liquid.viscosity / self.liquid.density;
        let stirred = 1.0 + 2.2 * churn.sqrt();
        self.age += dt * stirred / EDDY;
        let places: Vec<V3> = self.all.iter().map(|t| t.b.p).collect();
        let mut turns = eddies(&places, EDDY, self.age).into_iter();
        self.all.retain_mut(|Tossed { b, left }| {
            if afloat(b, top) {
                *left -= dt;
            }
            // Stokes for the smallest; larger ones flatten and slow down.
            let slow = GRAVITY * b.r * b.r / (4.5 * nu);
            let rise = 1.0 / (slow.powi(-2) + 23f32.powi(-2)).sqrt();
            let mut u = V3::ZERO;
            for j in jets {
                u += flow(j, b.p, top, foot.y, vessel.reach);
            }
            u += turns.next().unwrap_or(V3::ZERO) * (stirred + 0.12 * u.len());
            b.p += (u + V3::Y * rise) * dt;
            // Inside the vessel, under the surface.
            b.p.y = b.p.y.max(foot.y + b.r + 0.02).min(top - 1.05 * b.r);
            let (d, way) = vessel.shore(b.p.y - foot.y, b.p.x, b.p.z);
            let over = b.r + 0.02 - d;
            if over > 0.0 {
                b.p += v3(way.0, 0.0, way.1) * over;
            }
            *left > 0.0
        });
    }

    pub fn bubbles(&self) -> Vec<Bubble> {
        self.all.iter().map(|t| t.b).collect()
    }

    fn entrain(&mut self, dt: f32, j: &Plunge) {
        // Runny liquids catch air; thick ones close around the thread.
        let runny = 1.0 / (1.0 + (self.liquid.viscosity / 0.5).powf(1.5));
        self.due += AIR * ((j.speed - QUIET) / 100.0).clamp(0.0, 1.5) * runny * j.rate * dt;
        loop {
            let r = self.size;
            let volume = 4.0 / 3.0 * PI * r * r * r;
            if self.due < volume {
                break;
            }
            self.due -= volume;
            let (a, q) = (TAU * self.rng.f(), j.r * (0.8 + 0.5 * self.rng.f()));
            let p = j.at + v3(q * a.cos(), -self.rng.f() * 0.4 - r, q * a.sin());
            let left = -self.liquid.foam * self.rng.f().max(1e-4).ln();
            self.all.push(Tossed { b: Bubble { id: self.next, p, r }, left });
            self.next += 1;
            self.size = (SIZE * (0.5 * self.rng.gauss()).exp()).clamp(0.02, 0.17);
        }
    }
}

/// How the liquid moves where a thread shoots down through it: a cone that
/// widens and slows, spreads over the floor and comes up along the walls.
fn flow(j: &Plunge, p: V3, top: f32, floor: f32, wide: f32) -> V3 {
    let deep = (top - floor).max(0.1);
    let down = (top - p.y).clamp(0.0, deep);
    let (dx, dz) = (p.x - j.at.x, p.z - j.at.z);
    let off = dx.hypot(dz).max(1e-3);
    let core = j.r + 0.11 * down;
    let axis = j.speed * (6.0 * j.r / (down + 6.0 * j.r)).min(1.0);
    // The floor turns it aside.
    let near = ((p.y - floor) / (0.35 * deep).max(0.4)).clamp(0.0, 1.0);
    let fall = -axis * (-(off / core).powi(2)).exp() * near;
    let carried = axis * core * core;
    let back = carried / (wide * wide) * (off / wide).min(1.0) * near * (down / deep);
    let out = 0.5 * carried / (off + core) / deep * 2.0;
    // Outwards along the floor and, more gently, along the surface.
    let out = out * ((1.0 - near) + 0.35 * (-down / 0.5).exp());
    v3(dx / off * out, fall + back, dz / off * out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jet_of_water_drags_air_down_and_it_all_comes_back() {
        let c = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 8.0).then(|| 3.5 - o.x.hypot(o.z)) };
        let glass = Vessel::find(v3(0.0, 9.0, 0.0), c).unwrap();
        let run = |visc: f32| {
            let mut b = Froth::new(Liquid::kitchen(0.1 * visc));
            let j = Plunge { at: v3(0.5, 6.0, 0.0), r: 0.25, speed: 150.0, rate: 30.0 };
            (0..240).for_each(|_| b.advance(1.0 / 120.0, &glass, 6.0, &[j]));
            b
        };
        let mut b = run(0.01);
        assert!(b.all.len() > 60 && b.all.len() < 3000, "{}", b.all.len());
        assert!(b.all.windows(2).all(|w| w[0].b.id < w[1].b.id));
        assert!(b.bubbles().iter().any(|b| b.p.y < 2.5), "none reaches the depth");
        assert!(b.bubbles().iter().all(|b| b.p.y > 0.0 && b.p.y < 6.0 && b.p.x.hypot(b.p.z) < 3.51));
        (0..1200).for_each(|_| b.advance(1.0 / 120.0, &glass, 6.0, &[]));
        assert!(b.all.is_empty(), "{} left", b.all.len());
        assert!(run(50.0).all.len() < 10);
    }
}
