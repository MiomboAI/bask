//! Air dragged under by a falling thread: bubbles that go down with it, are
//! tossed about, rise, gather into rafts at the surface and burst.

use crate::banks::Banks;
use crate::bubbles::Bubble;
use crate::eddies::eddies;
use crate::liquid::Liquid;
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
const AIR: f32 = 0.016;
/// Middle size, and by how much, as a logarithm, most differ from it; the
/// smallest and the largest there are.
const SIZE: f32 = 0.05;
const DIFFER: f32 = 0.6;
const SIZES: (f32, f32) = (0.018, 0.24);
/// A surface has a skin that holds back what floats on it: its speed as a share
/// of what is below.
const SKIN: f32 = 0.35;
/// How far apart bubbles afloat feel each other, and the wall, cm; how fast one
/// a centimetre wide draws another that is a centimetre away, how fast the edge
/// draws one that is next to it, and the most of all that together, cm/s.
const FEEL: f32 = 0.4;
const DRAW: f32 = 40.0;
const CLIMB: f32 = 1.2;
const MOST: f32 = 1.5;
/// How often those that overlap are parted in each step.
const PARTS: usize = 4;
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

    /// Take in a bubble that has come up by itself.
    pub fn add(&mut self, b: Bubble) {
        let left = self.lasts(b.r);
        self.all.push(Tossed { b: Bubble { id: self.next, ..b }, left });
        self.next += 1;
    }

    /// How long one of radius `r` lasts at the surface: many burst at once, a
    /// few stay on. Wide skins tear sooner than narrow ones.
    fn lasts(&mut self, r: f32) -> f32 {
        -self.liquid.foam * (SIZE / r).sqrt() * self.rng.f().max(1e-4).ln()
    }

    /// Go on for `dt` in liquid standing `level` high between `banks`.
    pub fn advance(&mut self, dt: f32, banks: &Banks, level: f32, jets: &[Plunge]) {
        jets.iter().for_each(|j| self.entrain(dt, j));
        let vessel = banks.vessel;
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
            if afloat(b, top) {
                u *= SKIN;
            }
            b.p += (u + V3::Y * rise) * dt;
            *left > 0.0
        });
        self.gather(dt, banks, top);
        // Inside the vessel, beside what lies in it, under the surface.
        for Tossed { b, .. } in &mut self.all {
            b.p.y = b.p.y.max(foot.y + b.r + 0.02).min(top - 1.05 * b.r);
            let (d, way) = banks.shore(b.p);
            b.p += way * (b.r + 0.02 - d).max(0.0);
        }
    }

    /// A bubble afloat lies in a dent of the surface. Others slide into that,
    /// and all of them up the edge along the wall and around what floats; where
    /// they touch they stick side by side.
    fn gather(&mut self, dt: f32, banks: &Banks, top: f32) {
        let cell = |p: V3| ((p.x / FEEL).floor() as i32, (p.z / FEEL).floor() as i32);
        let all = self.all.iter().map(|t| t.b).enumerate();
        let mut up: Vec<((i32, i32), usize)> = all.filter(|(_, b)| afloat(b, top)).map(|(i, b)| (cell(b.p), i)).collect();
        up.sort_unstable();
        // Every two that are near each other, once.
        let mut pairs: Vec<[usize; 2]> = vec![];
        for (k, &((x, z), i)) in up.iter().enumerate() {
            for (first, last) in [((x, z), (x, z + 1)), ((x + 1, z - 1), (x + 1, z + 1))] {
                let from = up.partition_point(|u| u.0 < first).max(k + 1);
                pairs.extend(up[from..].iter().take_while(|u| u.0 <= last).map(|u| [i, u.1]));
            }
        }
        // From one to the other: which way, how far, and how wide the gap is.
        let between = |all: &[Tossed], [i, j]: [usize; 2]| {
            let (b, c) = (all[i].b, all[j].b);
            let way = v3(c.p.x - b.p.x, 0.0, c.p.z - b.p.z);
            let d = way.len().max(1e-4);
            (way / d, d, d - b.r - c.r)
        };
        let mut pull = vec![V3::ZERO; self.all.len()];
        for &[i, j] in &pairs {
            let (way, d, gap) = between(&self.all, [i, j]);
            if d < FEEL && gap > 0.0 {
                pull[i] += way * (DRAW * self.all[j].b.r.powi(2) / d);
                pull[j] -= way * (DRAW * self.all[i].b.r.powi(2) / d);
            }
        }
        for &(_, i) in &up {
            let b = &mut self.all[i].b;
            let (d, way) = banks.shore(b.p);
            let by = pull[i] - way * (CLIMB * (-(d - b.r).max(0.0) / (0.5 * FEEL)).exp());
            b.p += by * (dt * (MOST / by.len().max(1e-6)).min(1.0));
        }
        // The larger of two gives way less.
        for pair in (0..PARTS).flat_map(|_| &pairs) {
            let (way, _, gap) = between(&self.all, *pair);
            if gap < 0.0 {
                let [i, j] = *pair;
                let [bi, bj] = [i, j].map(|k| self.all[k].b.r.powi(2));
                self.all[i].b.p += way * (gap * bj / (bi + bj));
                self.all[j].b.p -= way * (gap * bi / (bi + bj));
            }
        }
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
            let left = self.lasts(r);
            self.all.push(Tossed { b: Bubble { id: self.next, p, r }, left });
            self.next += 1;
            self.size = (SIZE * (DIFFER * self.rng.gauss()).exp()).clamp(SIZES.0, SIZES.1);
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
    // Outwards along the floor and, more gently, along the surface, where the
    // bubbles that come up around it take the liquid along.
    let out = out * (1.0 - near) + 0.045 * j.speed * off / (off + 1.0).powi(2) * (-down / 0.5).exp();
    v3(dx / off * out, fall + back, dz / off * out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vessel::Vessel;

    #[test]
    fn a_jet_of_water_drags_air_down_and_it_all_comes_back() {
        let c = |o: V3, d: V3| if d.y < 0.0 { Some(o.y) } else { (o.y < 8.0).then(|| 3.5 - o.x.hypot(o.z)) };
        let glass = Vessel::find(v3(0.0, 9.0, 0.0), c).unwrap();
        let banks = Banks { vessel: &glass, bodies: &[] };
        let run = |visc: f32| {
            let mut b = Froth::new(Liquid::kitchen(0.1 * visc));
            let j = Plunge { at: v3(0.5, 6.0, 0.0), r: 0.25, speed: 150.0, rate: 30.0 };
            (0..240).for_each(|_| b.advance(1.0 / 120.0, &banks, 6.0, &[j]));
            b
        };
        let mut b = run(0.01);
        // What floats lies side by side, and much of it in company.
        let up: Vec<Bubble> = b.bubbles().into_iter().filter(|b| afloat(b, 6.0)).collect();
        let gap = |a: &Bubble| up.iter().filter(|c| c.id != a.id).map(|c| (c.p.x - a.p.x).hypot(c.p.z - a.p.z) - a.r - c.r).fold(9.0, f32::min);
        let (deep, close) = (up.iter().filter(|b| gap(b) < -0.03).count(), up.iter().filter(|b| gap(b) < 0.03).count());
        assert!(10 * deep < up.len() && 2 * close > up.len(), "of {} afloat {deep} overlap and {close} touch", up.len());
        assert!(b.all.len() > 60 && b.all.len() < 6000, "{}", b.all.len());
        assert!(b.all.windows(2).all(|w| w[0].b.id < w[1].b.id));
        assert!(b.bubbles().iter().any(|b| b.p.y < 2.5), "none reaches the depth");
        assert!(b.bubbles().iter().all(|b| b.p.y > 0.0 && b.p.y < 6.0 && b.p.x.hypot(b.p.z) < 3.51));
        (0..1200).for_each(|_| b.advance(1.0 / 120.0, &banks, 6.0, &[]));
        assert!(b.all.is_empty(), "{} left", b.all.len());
        assert!(run(50.0).all.len() < 10);
    }
}
