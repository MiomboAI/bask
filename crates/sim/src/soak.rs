//! Liquid that goes into the ground: around a puddle of syrup a cake is wet for
//! some millimetres.
//!
//! What is porous sucks a film in, fast at first and ever slower the farther it
//! has to come (Washburn), until it holds no more, and passes it on sideways to
//! where it is drier. It has no surface of its own there: it only makes the
//! ground darker.

use crate::film::Film;
use crate::ground::Ground;
use em_base::V3;
use em_geo::Mesh;
use std::sync::Arc;

pub struct Soak {
    ground: Arc<Ground>,
    /// Every vertex that has got some, in that order, and how much of what
    /// it can hold.
    wet: Vec<u32>,
    full: Vec<f32>,
    /// Position in `wet`, or `DRY`.
    rank: Vec<u32>,
    /// Square of the depth it goes in, and of the way it goes sideways, that it
    /// gains per second, cm^2.
    drinks: f32,
    creeps: f32,
}

const DRY: u32 = u32::MAX;
/// Both of those for a liquid of 1 g/(cm s), and the most that a tick can do.
const DRINKS: f32 = 5e-3;
const CREEPS: f32 = 6e-2;
const FAST: f32 = 0.1;
/// How far from the ground the stain is drawn, cm: over its roughness.
const OVER: f32 = 0.03;

impl Soak {
    pub fn new(ground: Arc<Ground>, viscosity: f32) -> Soak {
        let rate = |of: f32| (of / viscosity).min(FAST * ground.dx.powi(2) * crate::RATE);
        let (drinks, creeps) = (DRINKS / viscosity, rate(CREEPS));
        Soak { rank: vec![DRY; ground.len()], wet: vec![], full: vec![], ground, drinks, creeps }
    }

    /// How full of it the ground is, on every vertex of `reached` so far.
    pub fn state(&self) -> Vec<f32> {
        self.full.clone()
    }

    /// Let the ground drink from `film` for `dt` seconds.
    pub fn drink(&mut self, dt: f32, film: &mut Film) {
        let g = self.ground.clone();
        if g.soaks.is_empty() {
            return;
        }
        for r in 0..film.reached.len() {
            let i = film.reached[r];
            let holds = g.soaks[i as usize];
            if holds == 0.0 {
                continue;
            }
            let k = self.at(i);
            let has = self.full[k] * holds;
            // Its depth grows as the root of time.
            let more = ((has * has + 2.0 * self.drinks * dt).sqrt() - has).min(holds - has);
            self.full[k] += film.drain_at(r, more * g.area[i as usize]) / g.area[i as usize] / holds;
        }
        // Then on from pore to pore.
        let mut gains: Vec<(u32, f32)> = vec![];
        for k in 0..self.wet.len() {
            let i = self.wet[k] as usize;
            for l in g.links(i).iter().filter(|l| g.soaks[l.to as usize] > 0.0) {
                let to = self.rank[l.to as usize];
                let there = if to == DRY { 0.0 } else { self.full[to as usize] };
                let v = self.creeps * dt * l.w * (self.full[k] - there);
                if v > 0.0 {
                    gains.push((i as u32, -v / g.area[i]));
                    gains.push((l.to, v / g.area[l.to as usize]));
                }
            }
        }
        for (i, v) in gains {
            let k = self.at(i);
            self.full[k] = (self.full[k] + v).clamp(0.0, 1.0);
        }
    }

    fn at(&mut self, vertex: u32) -> usize {
        let r = &mut self.rank[vertex as usize];
        if *r == DRY {
            *r = self.wet.len() as u32;
            self.wet.push(vertex);
            self.full.push(0.0);
        }
        *r as usize
    }

    /// The stain a share `f` of the way between two states, as a sheet close
    /// over the ground; materials find how full that is where others have their
    /// pattern.
    pub fn stain(&self, a: &[f32], b: &[f32], f: f32) -> Mesh {
        let g = &*self.ground;
        let full = |i: u32| match self.rank[i as usize] as usize {
            k if k < b.len() => a.get(k).map_or(0.0, |a| a * (1.0 - f)) + b[k] * f,
            _ => 0.0,
        };
        let mut m = Mesh::default();
        let mut to = vec![u32::MAX; if b.is_empty() { 0 } else { g.len() }];
        for q in g.quad.iter().filter(|_| !b.is_empty()) {
            if q.iter().all(|&i| full(i) < FAINT) {
                continue;
            }
            let c = q.map(|i| {
                let at = &mut to[i as usize];
                if *at == u32::MAX {
                    let (p, n) = (g.p[i as usize], g.n[i as usize]);
                    *at = m.push(p + n * OVER, n, [full(i), 0.0]);
                }
                *at
            });
            m.quad(c[0], c[1], c[2], c[3]);
        }
        m.motion = vec![V3::ZERO; m.p.len()];
        m
    }
}

/// So little does not show.
const FAINT: f32 = 0.004;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::liquid::Liquid;
    use em_base::{v3, Aabb, Xf};
    use em_geo::shapes;

    #[test]
    fn a_cake_drinks_and_a_plate_does_not() {
        // Side by side, with as much liquid on each.
        let slab = shapes::rounded_box(v3(4.0, 1.0, 4.0), 0.1, 3);
        let at = |x: f32| Xf::translate(v3(x, 0.0, 0.0));
        let room = Aabb::new(v3(-5.0, -0.5, -3.0), v3(5.0, 2.0, 3.0));
        let parts = [(&slab, at(-2.2)), (&slab, at(2.2))];
        let ground = Ground::new(&parts, room, 0.1, 0.1, 0.5, |_| 0.5).soaking(&[(&slab, at(-2.2), 0.1), (&slab, at(2.2), 0.0)]);
        let ground = Arc::new(ground);
        let mut film = Film::new(ground.clone(), Liquid::kitchen(0.3));
        let mut soak = Soak::new(ground.clone(), 3.0);
        for x in [-2.2, 2.2] {
            film.land(v3(x, 3.0, 0.0), 0.6, 0.12);
        }
        let there = |film: &Film, x: f32| {
            let near = |i: &&u32| (ground.p[**i as usize].x - x).abs() < 1.9;
            film.reached.iter().filter(near).map(|&i| film.depth(i) * ground.area[i as usize]).sum::<f32>()
        };
        for _ in 0..180 {
            film.flow(1.0 / 60.0);
            soak.drink(1.0 / 60.0, &mut film);
        }
        let (cake, plate) = (there(&film, -2.2), there(&film, 2.2));
        assert!(cake < 0.75 * plate && plate > 0.1, "{cake} left on the cake, {plate} on the plate");
        // Nothing is lost, and it goes farther than the film.
        let s = soak.state();
        let held: f32 = soak.wet.iter().zip(&s).map(|(&i, f)| f * ground.soaks[i as usize] * ground.area[i as usize]).sum();
        assert!((held + film.total() - 0.24).abs() < 0.01, "{held} and {}", film.total());
        let far = |all: &mut dyn Iterator<Item = u32>| all.map(|i| (ground.p[i as usize].x + 2.2).hypot(ground.p[i as usize].z)).filter(|d| *d < 1.9).fold(0.0, f32::max);
        let wet = far(&mut soak.wet.iter().zip(&s).filter(|w| *w.1 > 0.02).map(|w| *w.0));
        let under = far(&mut film.reached.iter().copied());
        assert!(wet > under + 0.05 && wet < under + 0.6, "wet out to {wet}, film to {under}");
        assert!(!soak.stain(&s, &s, 0.5).tri.is_empty());
    }
}
