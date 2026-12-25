//! The crown: a sheet of liquid thrown up around something that falls in.
//!
//! In every direction the sheet is a chain of bits that leave the edge of the
//! hole one after the other and then fly freely. Surface tension draws the
//! sheet together and pulls its upper end back into a thick rim, which breaks
//! up into beads as any thread of liquid does (Rayleigh and Plateau). Where a
//! bead sits the rim is heavier and stays behind when the rest sinks: these
//! are the points of the crown, and drops come off them.

use crate::liquid::Liquid;
use crate::stream::waver;
use crate::GRAVITY;
use em_base::hash::Rng;
use em_base::{v3, V3};
use em_geo::Mesh;
use std::f32::consts::{PI, TAU};

/// Directions around, and points from the foot of the drawn sheet to its rim.
const AROUND: usize = 192;
const UP: usize = 28;
/// Points around the section of the rim.
const ROUND: usize = 9;
/// How far under the surface the drawn sheet begins, in cm: below any dent.
const SINKS: f32 = 0.5;
/// Steps in which the sheet leaves the surface.
const BITS: f32 = 36.0;

/// What falls in, and how.
#[derive(Copy, Clone, Debug)]
pub struct Blow {
    /// Where on the surface.
    pub at: V3,
    /// Radius and velocity of what falls.
    pub r: f32,
    pub v: V3,
}

impl Blow {
    /// How much of a crown there will be, from 0 to 1: slow or small things
    /// slip in, and thick liquid gives way without one.
    pub fn force(&self, liquid: &Liquid) -> f32 {
        let Liquid { density, viscosity, tension, .. } = *liquid;
        let v = -self.v.y;
        if v <= 0.0 {
            return 0.0;
        }
        let weber = density * v * v * self.r / tension;
        let reynolds = density * v * self.r / viscosity;
        ((weber - 60.0) / 400.0).clamp(0.0, 1.0) * ((reynolds - 40.0) / 160.0).clamp(0.0, 1.0)
    }
}

/// A piece of sheet a radian wide.
#[derive(Copy, Clone, Debug)]
struct Bit {
    /// Distance from the middle and height over the surface, and their speeds.
    p: (f32, f32),
    v: (f32, f32),
    /// In g.
    m: f32,
    /// Section of the sheet, in cm^2: thickness times distance.
    wide: f32,
}

/// The wall of the vessel in some direction: its distance at the surface, and
/// how much farther it is for every cm above.
#[derive(Copy, Clone, Debug)]
struct Wall {
    away: f32,
    lean: f32,
}

impl Wall {
    fn at(&self, y: f32) -> f32 {
        (self.away + self.lean * y - 0.06).max(0.05)
    }
}

pub struct Crown {
    blow: Blow,
    liquid: Liquid,
    force: f32,
    /// Seconds since the blow, and how long liquid keeps leaving.
    age: f32,
    lasts: f32,
    /// In every direction from the rim down, and the wall there.
    chains: Vec<Vec<Bit>>,
    walls: Vec<Wall>,
    /// The beads the rim breaks up into, once it does: direction, share of the
    /// rim, and age at which it comes off.
    beads: Vec<Bead>,
    rng: Rng,
}

#[derive(Copy, Clone, Debug)]
struct Bead {
    a: f32,
    share: f32,
    off: f32,
}

/// A crown at the end of a tick, ready to be drawn: centre line, thickness of
/// the sheet and radius of the rim, direction by direction.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    middle: V3,
    line: Vec<(f32, f32, f32)>,
    rim: Vec<f32>,
}

impl Crown {
    /// `room` tells how far it is to the wall in a level direction, at a height
    /// over the surface.
    pub fn new(blow: Blow, liquid: Liquid, seed: u32, room: impl Fn(f32, (f32, f32)) -> f32) -> Crown {
        let lasts = 2.4 * blow.r / -blow.v.y;
        let force = blow.force(&liquid);
        let wall = |k: usize| {
            let (s, c) = (k as f32 / AROUND as f32 * TAU).sin_cos();
            let away = room(0.0, (c, s));
            Wall { away, lean: ((away - room(-SINKS, (c, s))) / SINKS).clamp(-2.0, 2.0) }
        };
        Crown {
            blow,
            liquid,
            force,
            age: 0.0,
            lasts,
            chains: vec![vec![]; AROUND],
            walls: (0..AROUND).map(wall).collect(),
            beads: vec![],
            rng: Rng::new(seed),
        }
    }

    /// Whether there is still something of it in the air.
    pub fn up(&self) -> bool {
        self.age < self.lasts || self.chains.iter().any(|c| c[0].p.1 > -0.2)
    }

    /// Liquid in the air, in cm^3.
    pub fn volume(&self) -> f32 {
        let up = self.chains.iter().flatten().filter(|b| b.p.1 > 0.0);
        up.map(|b| b.m).sum::<f32>() / self.liquid.density * TAU / AROUND as f32
    }

    /// Go on for `dt`; drops that come off are added to `off`.
    pub fn advance(&mut self, dt: f32, off: &mut Vec<(V3, V3, f32)>) {
        // Fine enough for the sheet to leave in even bits.
        let steps = (dt * BITS / self.lasts).ceil().clamp(4.0, 24.0);
        for _ in 0..steps as usize {
            self.step(dt / steps);
        }
        if self.age > self.lasts {
            self.break_up(dt, off);
        }
    }

    fn step(&mut self, dt: f32) {
        self.age += dt;
        let leaves = self.age / self.lasts;
        for k in 0..AROUND {
            if leaves < 1.0 {
                let bit = self.leave(k, leaves, dt);
                self.chains[k].push(bit);
            }
            fly(&mut self.chains[k], &self.walls[k], dt, &self.liquid);
        }
    }

    /// Radius of the hole when so much of the time is over.
    fn lip(&self, late: f32) -> f32 {
        self.blow.r * (0.95 + 0.5 * late.min(1.5).powf(0.7))
    }

    /// What leaves the surface in direction `k` when so much of the time is over.
    fn leave(&self, k: usize, late: f32, dt: f32) -> Bit {
        let a = k as f32 / AROUND as f32 * TAU;
        let Blow { at, r, v } = self.blow;
        // Nothing falls in quite square or is quite round.
        let round = |scale: f32, shift: f32| waver(3.0 + scale * a.cos() + at.x, shift + scale * a.sin() + at.z);
        let ahead = (v.x * a.cos() + v.z * a.sin()) / -v.y;
        let uneven = (1.0 + 0.16 * round(0.8, 0.0) + 0.08 * round(2.4, 7.0) + 0.5 * ahead).max(0.3);
        let speed = -v.y * uneven * (0.75 * (1.0 - late).powf(1.4) + 0.1) * self.force.sqrt();
        let steep = 1.18 - 0.12 * late;
        let from = self.lip(late).min(self.walls[k].at(0.0));
        let wide = r * (0.04 + 0.08 * late) * from;
        let m = self.liquid.density * wide * speed * dt;
        Bit { p: (from, 0.0), v: (speed * steep.cos(), speed * steep.sin()), m, wide }
    }

    /// Liquid gathers in beads along the rim, and the beads come off.
    fn break_up(&mut self, dt: f32, off: &mut Vec<(V3, V3, f32)>) {
        let rims: Vec<Bit> = self.chains.iter().filter_map(|c| c.first().copied()).collect();
        if rims.is_empty() {
            return;
        }
        let n = rims.len() as f32;
        let (m, r) = rims.iter().fold((0.0, 0.0), |s, b| (s.0 + b.m / n, s.1 + b.p.0 / n));
        let thick = (m / (self.liquid.density * PI * r.max(0.1))).sqrt();
        if self.beads.is_empty() {
            let many = (TAU * r / (9.0 * thick)).round().clamp(7.0, 34.0);
            for i in 0..many as usize {
                let a = (i as f32 + self.rng.f()) / many * TAU;
                let off = self.age + (0.012 + 0.035 * self.rng.f()) * (thick / 0.08).powf(1.5);
                self.beads.push(Bead { a, share: 0.2 + 1.5 * self.rng.f().powi(2), off });
            }
        }
        // Every part of the rim runs towards the beads next to it.
        let wide = 0.2 * TAU / self.beads.len() as f32;
        let want: Vec<f32> = (0..AROUND).map(|k| {
            let a = k as f32 / AROUND as f32 * TAU;
            let near = |b: &Bead| {
                let d = (a - b.a + PI).rem_euclid(TAU) - PI;
                b.share * (-0.5 * (d / wide).powi(2)).exp()
            };
            0.3 + self.beads.iter().map(near).sum::<f32>()
        }).collect();
        let (all, sum) = (self.chains.iter().filter_map(|c| Some(c.first()?.m)).sum::<f32>(), want.iter().sum::<f32>());
        let pace = 5.0 * (self.liquid.density * thick.powi(3) / self.liquid.tension).sqrt();
        let ease = 1.0 - (-dt / pace).exp();
        for (c, w) in self.chains.iter_mut().zip(&want) {
            if let Some(b) = c.first_mut() {
                b.m += (all * w / sum - b.m) * ease;
            }
        }
        let step = TAU / AROUND as f32;
        for j in 0..self.beads.len() {
            let Bead { a, off: due, .. } = self.beads[j];
            if self.age < due {
                continue;
            }
            let k = (a / step).round() as usize % AROUND;
            let half = (1.6 * wide / step).round() as usize;
            let near: Vec<usize> = (0..=2 * half).map(|i| (k + AROUND + i - half) % AROUND).collect();
            let Some(tip) = self.chains[k].first().copied().filter(|t| t.p.1 > 0.25) else { continue };
            let mut mass = 0.0;
            for &i in &near {
                if let Some(b) = self.chains[i].first_mut() {
                    mass += 0.6 * b.m * step;
                    b.m *= 0.4;
                }
            }
            let r = (mass / self.liquid.density * 0.75 / PI).cbrt();
            if r > 0.02 {
                let way = v3(a.cos(), 0.0, a.sin());
                let p = self.blow.at + way * tip.p.0 + V3::Y * (tip.p.1 + 0.5 * r);
                let kick = 15.0 + 25.0 * self.rng.f();
                off.push((p, way * (tip.v.0 + 0.5 * kick) + V3::Y * (tip.v.1 + kick), r));
            }
            self.beads[j].off += (0.03 + 0.04 * self.rng.f()) * (thick / 0.08).powf(1.5);
        }
    }

    pub fn sheet(&self) -> Sheet {
        let mut s = Sheet { middle: self.blow.at, line: vec![], rim: vec![] };
        for (c, wall) in self.chains.iter().zip(&self.walls) {
            let (line, rim) = drawn(c, wall, &self.liquid);
            s.line.extend(line);
            s.rim.push(rim);
        }
        s
    }
}

/// Move a chain, whose first bit is the rim.
fn fly(c: &mut Vec<Bit>, wall: &Wall, dt: f32, liquid: &Liquid) {
    let Liquid { density, tension, .. } = *liquid;
    // Which way the sheet runs from the rim, over a stretch of it.
    let down = c.get(4).or(c.last()).map_or((0.0, -1.0), |o| {
        let d = (o.p.0 - c[0].p.0, o.p.1 - c[0].p.1);
        let l = d.0.hypot(d.1);
        if l > 1e-3 { (d.0 / l, d.1 / l) } else { (0.0, -1.0) }
    });
    for (i, b) in c.iter_mut().enumerate() {
        let r = b.p.0.max(0.1);
        let pull = if i == 0 {
            // Both skins of the sheet pull the rim back, its own draws it together.
            let round = PI * (b.m / (density * PI * r)).sqrt() * tension;
            let k = (1.0 / b.m).min(30.0 / (2.0 * tension * r * dt));
            ((2.0 * tension * r * down.0 - round) * k, 2.0 * tension * r * down.1 * k)
        } else {
            (-2.0 * tension / (density * b.wide), 0.0)
        };
        b.v.0 += pull.0 * dt;
        b.v.1 += (pull.1 - GRAVITY) * dt;
        b.p.0 = (b.p.0 + b.v.0 * dt).max(0.05);
        b.p.1 += b.v.1 * dt;
        // What meets the wall runs along it.
        if b.p.0 > wall.at(b.p.1) {
            (b.p.0, b.v.0) = (wall.at(b.p.1), b.v.0.min(wall.lean * b.v.1));
        }
    }
    // The rim takes up the sheet it is drawn over.
    while c.len() > 1 {
        let (a, b) = (c[0], c[1]);
        let on = c.get(2).map_or((0.0, 1.0), |o| (b.p.0 - o.p.0, b.p.1 - o.p.1));
        if (a.p.0 - b.p.0) * on.0 + (a.p.1 - b.p.1) * on.1 > 0.0 {
            break;
        }
        let m = a.m + b.m;
        let mix = |x: f32, y: f32| (x * a.m + y * b.m) / m;
        c[0] = Bit { p: (mix(a.p.0, b.p.0), mix(a.p.1, b.p.1)), v: (mix(a.v.0, b.v.0), mix(a.v.1, b.v.1)), m, wide: b.wide };
        c.remove(1);
    }
    // What has fallen back is part of the pool again; the rim stays where it
    // went under, out of sight.
    while c.len() > 1 && c.last().is_some_and(|b| b.p.1 < 0.0 && b.v.1 < 0.0) {
        c.pop();
    }
    if c[0].p.1 < -SINKS {
        c.truncate(1);
        (c[0].p.1, c[0].v) = (-SINKS, (0.0, 0.0));
    }
}

/// Evenly spaced points along a chain from the foot to the rim, with the
/// thickness of the sheet, and the radius of the rim.
fn drawn(c: &[Bit], wall: &Wall, liquid: &Liquid) -> (Vec<(f32, f32, f32)>, f32) {
    let tip = c[0];
    // The foot goes on below the surface in the direction in which it leans.
    let (last, on) = (c[c.len() - 1], c[c.len().saturating_sub(5)]);
    let lean = if on.p.1 > last.p.1 + 0.05 { ((on.p.0 - last.p.0) / (on.p.1 - last.p.1)).clamp(-1.0, 1.0) } else { 0.0 };
    let root = last.p.0 - lean * last.p.1.max(0.0);
    let foot = |y: f32| (root.min(wall.at(y)), y, 0.05);
    let mut line: Vec<(f32, f32, f32)> = vec![foot(-SINKS), foot(last.p.1.min(-0.05))];
    line.extend(c[1..].iter().rev().map(|b| (b.p.0, b.p.1, b.wide / b.p.0.max(0.1))));
    line.push((tip.p.0, tip.p.1, line[line.len() - 1].2));
    let rim = (tip.m / (liquid.density * PI * tip.p.0.max(0.05))).sqrt();
    let mut along = vec![0.0f32];
    for w in line.windows(2) {
        along.push(along[along.len() - 1] + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1).max(1e-5));
    }
    let whole = along[along.len() - 1];
    let mut k = 0;
    let points = (0..UP).map(|i| {
        let x = whole * i as f32 / (UP - 1) as f32;
        while k + 2 < line.len() && along[k + 1] < x {
            k += 1;
        }
        let f = ((x - along[k]) / (along[k + 1] - along[k])).clamp(0.0, 1.0);
        let (a, b) = (line[k], line[k + 1]);
        let m = |a: f32, b: f32| a + (b - a) * f;
        let (r, y) = (m(a.0, b.0), m(a.1, b.1));
        // Where it leaves the surface the sheet widens into it.
        let flare = 0.16 * (-y.max(0.0) / 0.14).exp();
        (r, y, m(a.2, b.2).clamp(0.014, 0.12) + flare)
    });
    (points.collect(), rim)
}

/// The sheet between two ticks, on its way to where it is at the end of the
/// exposure.
pub fn between(a: &Sheet, b: &Sheet, f: f32) -> Sheet {
    let m = |a: f32, b: f32| a + (b - a) * f;
    Sheet {
        middle: a.middle,
        line: a.line.iter().zip(&b.line).map(|(a, b)| (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))).collect(),
        rim: a.rim.iter().zip(&b.rim).map(|(a, b)| m(*a, *b)).collect(),
    }
}

pub fn shell(open: &Sheet, close: &Sheet) -> Mesh {
    let mut m = Mesh::default();
    if open.rim.is_empty() || open.line.iter().all(|l| l.1 < 0.03) {
        return m;
    }
    let rows = 2 * UP + ROUND;
    let place = |s: &Sheet| -> Vec<V3> {
        let mut out = Vec::with_capacity(AROUND * rows);
        for k in 0..AROUND {
            let a = k as f32 / AROUND as f32 * TAU;
            let way = v3(a.cos(), 0.0, a.sin());
            let line = &s.line[k * UP..(k + 1) * UP];
            let at = |r: f32, y: f32| s.middle + way * r + V3::Y * y;
            // Across the sheet, outwards.
            let across = |i: usize| {
                let (p, q) = (line[i.saturating_sub(1)], line[(i + 1).min(UP - 1)]);
                let d = (q.0 - p.0, q.1 - p.1);
                let l = d.0.hypot(d.1).max(1e-6);
                (d.1 / l, -d.0 / l)
            };
            for (i, &(r, y, e)) in line.iter().enumerate() {
                let n = across(i);
                out.push(at(r - 0.5 * e * n.0, y - 0.5 * e * n.1));
            }
            let (tip, n) = (line[UP - 1], across(UP - 1));
            let on = (-n.1, n.0);
            let b = s.rim[k].max(0.6 * tip.2);
            for j in 0..ROUND {
                // From the inner side over the top to the outer one.
                let t = PI * (1.25 - 1.5 * j as f32 / (ROUND - 1) as f32);
                let (c, u) = (t.cos(), t.sin());
                let mid = (tip.0 + on.0 * 0.7 * b, tip.1 + on.1 * 0.7 * b);
                out.push(at(mid.0 + b * (n.0 * c + on.0 * u), mid.1 + b * (n.1 * c + on.1 * u)));
            }
            for (i, &(r, y, e)) in line.iter().enumerate().rev() {
                let n = across(i);
                out.push(at(r + 0.5 * e * n.0, y + 0.5 * e * n.1));
            }
        }
        out
    };
    let (p, q) = (place(open), if close.rim.is_empty() { place(open) } else { place(close) });
    for (a, b) in p.iter().zip(&q) {
        m.push(*a, V3::ZERO, [a.x, a.z]);
        m.motion.push(*b - *a);
    }
    for k in 0..AROUND {
        let (a, b) = ((k * rows) as u32, ((k + 1) % AROUND * rows) as u32);
        // The foot is closed as well, out of sight.
        for i in 0..rows as u32 {
            let j = (i + 1) % rows as u32;
            m.quad(a + i, b + i, b + j, a + j);
        }
    }
    let mut n = vec![V3::ZERO; m.p.len()];
    for t in &m.tri {
        let [a, b, c] = t.map(|i| m.p[i as usize]);
        let w = (b - a).cross(c - a);
        t.iter().for_each(|&i| n[i as usize] += w);
    }
    m.n = n.into_iter().map(V3::norm).collect();
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crown_rises_throws_drops_and_sinks_back() {
        let blow = Blow { at: v3(1.0, 5.0, 0.0), r: 1.4, v: v3(10.0, -220.0, 0.0) };
        let water = Liquid::kitchen(0.001);
        assert!(blow.force(&water) == 1.0 && blow.force(&Liquid::kitchen(5.0)) == 0.0);
        let mut c = Crown::new(blow, water, 7, |_, _| 4.0);
        let (mut off, mut highest, mut last) = (vec![], 0.0f32, 0);
        for k in 0..60 {
            c.advance(1.0 / 60.0, &mut off);
            let s = c.sheet();
            let m = shell(&s, &s);
            if !c.up() {
                last = k;
                break;
            }
            let b = m.bounds();
            highest = highest.max(b.hi.y - 5.0);
            assert!(m.p.iter().all(|p| p.is_finite() && (p.x - 1.0).hypot(p.z) < 4.1));
            if !m.tri.is_empty() {
                // Its faces look outwards, and it holds what is in the air
                // besides what is drawn under the surface.
                let signed = |t: usize| { let [a, b, c] = m.corners(t, 0.0).map(|p| p - blow.at); a.dot(b.cross(c)) / 6.0 };
                let seen: f32 = (0..m.tri.len()).map(signed).sum();
                assert!(seen > 0.7 * c.volume() && seen < 3.0 * c.volume() + 6.0, "{seen} for {}", c.volume());
            }
        }
        assert!(highest > 2.0 && highest < 8.0, "{highest} cm high");
        assert!(off.len() > 5 && last > 4 && last < 20, "{} drops, over after {last}", off.len());
    }
}
