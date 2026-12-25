//! A thin layer of viscous liquid creeping over the ground.
//!
//! Lubrication theory: the flux along the surface is h^3 / 3 mu times the
//! drop in pressure, and the pressure is that of the liquid's weight and of
//! its curved free surface. Both are taken from where the free surface really
//! is, so the liquid levels over relief, thins on ridges, gathers in creases
//! and, on a steep side, breaks into drips by itself.
//!
//! The formula lets short bumps on a thick layer flatten far too fast. There
//! a layer resists being sheared sideways as well, which spreads pressure
//! over about its own depth: (1 - div 4/3 h^2 grad) P' = P.

use crate::ground::{Ground, Link};
use crate::GRAVITY;
use em_base::{V3, V3x8};
use em_field::noise;
use std::sync::Arc;

/// What flows. g, cm and s: 1 Pa s is 10 g/(cm s), 1 mN/m is 1 g/s^2.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Liquid {
    pub density: f32,
    pub viscosity: f32,
    pub tension: f32,
    /// Slope at which its edge starts to creep over dry ground.
    pub grip: f32,
}

pub struct Film {
    pub ground: Arc<Ground>,
    pub liquid: Liquid,
    /// Every vertex the liquid has reached, in that order. It never gives
    /// ground up again: some always stays behind.
    pub reached: Vec<u32>,
    /// Position in `reached`, or `DRY`.
    rank: Vec<u32>,
    /// Slope needed to creep onto each vertex.
    grip: Vec<f32>,
    /// Per reached vertex: volume, pressure as felt by the flow, surface.
    volume: Vec<f32>,
    push: Vec<f32>,
    top: Vec<V3>,
}

const DRY: u32 = u32::MAX;

impl Film {
    pub fn new(ground: Arc<Ground>, liquid: Liquid) -> Film {
        let grip = ground.p.iter().map(|&p| liquid.grip * unevenness(p)).collect();
        let rank = vec![DRY; ground.len()];
        Film { ground, liquid, reached: vec![], rank, grip, volume: vec![], push: vec![], top: vec![] }
    }

    /// Depth of liquid on a vertex, 0 where it is dry.
    pub fn depth(&self, vertex: u32) -> f32 {
        match self.rank[vertex as usize] {
            DRY => 0.0,
            r => self.volume[r as usize] / self.ground.area[vertex as usize],
        }
    }

    pub fn total(&self) -> f32 {
        self.volume.iter().sum()
    }

    /// Put `volume` on a vertex.
    pub fn add(&mut self, vertex: u32, volume: f32) {
        let r = self.wet(vertex);
        self.volume[r] += volume;
    }

    /// Slope the liquid needs to creep onto a vertex.
    pub fn grip(&self, vertex: u32) -> f32 {
        self.grip[vertex as usize]
    }

    /// Height at which something falling along the vertical through `(x, z)`
    /// meets liquid or ground.
    pub fn level(&self, x: f32, z: f32) -> f32 {
        let (g, r) = (&*self.ground, 1.7 * self.ground.dx);
        let near = g.around(x, z, r);
        let top = |i: u32| g.p[i as usize].y + g.n[i as usize].y * self.depth(i);
        let faces_up = |i: &u32| g.n[*i as usize].y > 0.1;
        let highest = near.iter().filter(|i| faces_up(i)).map(|&i| top(i)).fold(g.room.lo.y, f32::max);
        let (mut sum, mut all) = (highest * 1e-6, 1e-6);
        for &i in near.iter().filter(|i| faces_up(i) && top(**i) > highest - 2.0 * g.dx) {
            let p = g.p[i as usize];
            let w = (1.0 - ((p.x - x).powi(2) + (p.z - z).powi(2)) / (r * r)).max(0.0).powi(2);
            sum += w * top(i);
            all += w;
        }
        sum / all
    }

    /// Take in `volume` arriving from above at `at`, in a spot of radius `r`.
    pub fn land(&mut self, at: V3, r: f32, volume: f32) {
        let g = self.ground.clone();
        let r = r.max(1.2 * g.dx);
        let weight = |&i: &u32| {
            let (p, n) = (g.p[i as usize], g.n[i as usize]);
            let far = ((p.x - at.x).powi(2) + (p.z - at.z).powi(2)) / (r * r);
            let level = p.y + n.y * self.depth(i);
            if n.y > 0.1 && level > at.y - 3.0 * r { (-far).exp() * g.area[i as usize] * n.y } else { 0.0 }
        };
        let spot: Vec<(u32, f32)> = g.around(at.x, at.z, 2.2 * r).into_iter().map(|i| (i, weight(&i))).collect();
        let all: f32 = spot.iter().map(|s| s.1).sum();
        for (i, w) in spot {
            if w > 0.0 {
                self.add(i, volume * w / all);
            }
        }
    }

    fn wet(&mut self, vertex: u32) -> usize {
        let i = vertex as usize;
        if self.rank[i] == DRY {
            self.rank[i] = self.reached.len() as u32;
            self.reached.push(vertex);
            self.volume.push(0.0);
            self.push.push(self.liquid.density * GRAVITY * self.ground.p[i].y);
            self.top.push(self.ground.p[i]);
        }
        self.rank[i] as usize
    }

    /// Longest step that keeps the shortest ripples from growing.
    fn step(&self) -> f32 {
        let deep = self.reached.iter().zip(&self.volume).map(|(&i, v)| v / self.ground.area[i as usize]).fold(0.0, f32::max);
        let k2 = 7.0 / (self.ground.dx * self.ground.dx);
        let Liquid { density, viscosity, tension, .. } = self.liquid;
        let rate = |h: f32| {
            h.powi(3) / (3.0 * viscosity) * k2 * (density * GRAVITY + tension * k2) / (1.0 + 4.0 / 3.0 * h * h * k2)
        };
        0.6 / rate(deep.max(0.02))
    }

    /// Let it flow for `time` seconds.
    pub fn flow(&mut self, time: f32) {
        if self.reached.is_empty() {
            return;
        }
        let steps = (time / self.step()).ceil().clamp(1.0, 400.0);
        (0..steps as usize).for_each(|_| self.advance(time / steps));
    }

    fn advance(&mut self, dt: f32) {
        let g = self.ground.clone();
        let Liquid { density, viscosity, tension, .. } = self.liquid;
        let n = self.reached.len();
        let depth: Vec<f32> = (0..n).map(|r| self.volume[r] / g.area[self.reached[r] as usize]).collect();
        for r in 0..n {
            let i = self.reached[r] as usize;
            self.top[r] = g.p[i] + g.n[i] * depth[r];
        }
        let top = |j: u32| match self.rank[j as usize] {
            DRY => g.p[j as usize],
            r => self.top[r as usize],
        };
        let weight = density * GRAVITY;
        let pressure: Vec<f32> = (0..n)
            .map(|r| {
                let i = self.reached[r] as usize;
                let bend = g.links(i).iter().fold(V3::ZERO, |s, l| s + (top(l.to) - self.top[r]) * l.w);
                weight * self.top[r].y - tension * bend.dot(g.n[i]) / g.area[i]
            })
            .collect();
        self.spread(&pressure, &depth);
        // What leaves each vertex, held back where it would run empty.
        let flux = |r: usize, l: &Link| -> f32 {
            let s = self.rank[l.to as usize];
            let below = if s == DRY {
                if depth[r] < l.len * self.grip[l.to as usize] {
                    return 0.0;
                }
                weight * g.p[l.to as usize].y
            } else {
                self.push[s as usize]
            };
            l.w * depth[r].powi(3) / (3.0 * viscosity) * (self.push[r] - below).max(0.0) * dt
        };
        let mut moves: Vec<(u32, u32, f32)> = vec![];
        for r in 0..n {
            let links = g.links(self.reached[r] as usize);
            let out: f32 = links.iter().map(|l| flux(r, l)).sum();
            if out > 0.0 {
                let keep = (0.4 * self.volume[r] / out).min(1.0);
                moves.extend(links.iter().map(|l| (r as u32, l.to, flux(r, l) * keep)).filter(|m| m.2 > 0.0));
            }
        }
        for (r, to, v) in moves {
            let s = self.wet(to);
            self.volume[r as usize] -= v;
            self.volume[s] += v;
        }
    }

    /// Solve (1 - div 4/3 h^2 grad) push = pressure by conjugate gradients,
    /// from the last solution on. A layer many cells deep ties far more
    /// vertices together than a few sweeps of relaxation would reach.
    fn spread(&mut self, pressure: &[f32], depth: &[f32]) {
        let g = &*self.ground;
        let n = pressure.len();
        let tie = |r: usize, l: &Link| {
            let s = self.rank[l.to as usize];
            let h = if s == DRY { 0.0 } else { 0.5 * (depth[r] + depth[s as usize]) };
            (s, l.w * (4.0 / 3.0) * h * h)
        };
        let area = |r: usize| g.area[self.reached[r] as usize];
        // Row `r` of the matrix times `x`, and its diagonal.
        let row = |x: &[f32], r: usize| {
            let (mut sum, mut all) = (area(r) * x[r], area(r));
            for l in g.links(self.reached[r] as usize) {
                let (s, c) = tie(r, l);
                if c > 0.0 {
                    sum += c * (x[r] - x[s as usize]);
                    all += c;
                }
            }
            (sum, all)
        };
        let mut x = std::mem::take(&mut self.push);
        let (mut res, mut diag) = (vec![0.0; n], vec![0.0; n]);
        let mut goal = 0.0;
        for r in 0..n {
            let (ax, d) = row(&x, r);
            res[r] = area(r) * pressure[r] - ax;
            diag[r] = d;
            goal += (area(r) * pressure[r]).powi(2) / d;
        }
        let mut dir: Vec<f32> = (0..n).map(|r| res[r] / diag[r]).collect();
        let mut rho: f32 = (0..n).map(|r| res[r] * dir[r]).sum();
        for _ in 0..60 {
            if rho <= 1e-8 * goal {
                break;
            }
            let ad: Vec<f32> = (0..n).map(|r| row(&dir, r).0).collect();
            let a = rho / (0..n).map(|r| dir[r] * ad[r]).sum::<f32>();
            for r in 0..n {
                x[r] += a * dir[r];
                res[r] -= a * ad[r];
            }
            let next: f32 = (0..n).map(|r| res[r] * res[r] / diag[r]).sum();
            (0..n).for_each(|r| dir[r] = res[r] / diag[r] + next / rho * dir[r]);
            rho = next;
        }
        self.push = x;
    }
}

/// How much more or less than usual a spot of ground resists being wetted.
/// Without it a front would advance as evenly as in a drawing.
fn unevenness(p: V3) -> f32 {
    let at = |scale: f32, shift: f32| noise::gradient::<false>(V3x8::splat(p * scale + V3::splat(shift))).0.lane(0);
    (1.0 + 0.9 * at(1.1, 3.7) + 0.6 * at(3.1, 9.2)).clamp(0.4, 2.2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Aabb, Xf};
    use em_geo::shapes;

    fn slab() -> Arc<Ground> {
        let m = shapes::rounded_box(v3(16.0, 1.0, 16.0), 0.2, 3);
        let room = Aabb::new(v3(-7.0, -0.5, -7.0), v3(7.0, 2.0, 7.0));
        Arc::new(Ground::new(&[(&m, Xf::ID)], room, 0.12, 0.25, 0.3))
    }

    fn drop_of(film: &mut Film, volume: f32) {
        let g = film.ground.clone();
        let spot: Vec<u32> = g.around(0.0, 0.0, 0.6).into_iter().filter(|&i| g.n[i as usize].y > 0.9).collect();
        spot.iter().for_each(|&i| film.add(i, volume / spot.len() as f32));
    }

    fn width(film: &Film) -> f32 {
        let area: f32 = film.reached.iter().map(|&i| film.ground.area[i as usize]).sum();
        (area / std::f32::consts::PI).sqrt()
    }

    #[test]
    fn a_puddle_spreads_as_theory_says_and_keeps_its_volume() {
        // Huppert (1982): r = 0.894 (g V^3 / 3 nu)^(1/8) t^(1/8).
        let liquid = Liquid { density: 1.3, viscosity: 30.0, tension: 5.0, grip: 0.02 };
        let mut film = Film::new(slab(), liquid);
        drop_of(&mut film, 5.0);
        let theory = |t: f32| 0.894 * (GRAVITY * 125.0 / (3.0 * 30.0 / 1.3) * t).powf(0.125);
        film.flow(1.0);
        let (a, b) = (width(&film), theory(1.0));
        film.flow(3.0);
        let (c, d) = (width(&film), theory(4.0));
        assert!((a / b - 1.0).abs() < 0.08 && (c / d - 1.0).abs() < 0.08, "{a} for {b}, {c} for {d}");
        assert!((film.total() - 5.0).abs() < 1e-3, "{}", film.total());
    }

    #[test]
    fn a_puddle_comes_to_rest_at_the_height_its_edge_can_hold() {
        let liquid = Liquid { density: 1.3, viscosity: 3.0, tension: 50.0, grip: 0.7 };
        let mut film = Film::new(slab(), liquid);
        drop_of(&mut film, 4.0);
        film.flow(3.0);
        let before = film.reached.len();
        film.flow(1.0);
        assert!(film.reached.len() <= before + before / 100, "still creeping");
        let mean = 4.0 / (width(&film).powi(2) * std::f32::consts::PI);
        // Twice the capillary length times the sine of half the angle: 1.3 mm.
        assert!(mean > 0.08 && mean < 0.18, "{mean}");
        let depth = |i: &u32| film.depth(*i);
        let highest = film.reached.iter().map(depth).fold(0.0, f32::max);
        assert!(highest < 2.0 * mean, "{highest} is no puddle of {mean}");
    }
}
