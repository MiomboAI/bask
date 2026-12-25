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

use crate::ground::Ground;
use crate::liquid::Liquid;
use crate::GRAVITY;
use em_base::{V3, V3x8};
use em_field::noise;
use std::sync::Arc;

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
    /// Per reached vertex: volume, and pressure as felt by the flow.
    volume: Vec<f32>,
    push: Vec<f32>,
    /// Pressure from whatever lands, on reached vertices.
    load: Vec<(u32, f32)>,
    net: Net,
}

/// The ground's links among reached vertices, by their ranks.
#[derive(Default)]
struct Net {
    first: Vec<u32>,
    /// Neighbour's rank and width over distance.
    link: Vec<(u32, f32)>,
    area: Vec<f32>,
    /// Links that lead onto dry ground.
    shore: Vec<Shore>,
}

#[derive(Copy, Clone)]
struct Shore {
    from: u32,
    to: u32,
    w: f32,
    /// Depth at `from` from which on it spreads there.
    holds: f32,
}

impl Net {
    fn new(g: &Ground, reached: &[u32], rank: &[u32], grip: &[f32]) -> Net {
        let mut net = Net { first: vec![0], ..Net::default() };
        for (r, &i) in reached.iter().enumerate() {
            net.area.push(g.area[i as usize]);
            for l in g.links(i as usize) {
                match rank[l.to as usize] {
                    DRY => net.shore.push(Shore { from: r as u32, to: l.to, w: l.w, holds: l.len * grip[l.to as usize] }),
                    s => net.link.push((s, l.w)),
                }
            }
            net.first.push(net.link.len() as u32);
        }
        net
    }

    fn len(&self) -> usize {
        self.area.len()
    }

    /// Which of `link` belong to vertex `r`.
    #[inline(always)]
    fn of(&self, r: usize) -> std::ops::Range<usize> {
        self.first[r] as usize..self.first[r + 1] as usize
    }
}

const DRY: u32 = u32::MAX;


impl Film {
    pub fn new(ground: Arc<Ground>, liquid: Liquid) -> Film {
        let grip = ground.p.iter().map(|&p| liquid.grip * unevenness(p)).collect();
        let rank = vec![DRY; ground.len()];
        Film { ground, liquid, reached: vec![], rank, grip, volume: vec![], push: vec![], load: vec![], net: Net::default() }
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

    /// Depth of the liquid around a point of the ground, and its velocity
    /// there, averaged from bottom to top.
    pub fn drift(&self, at: V3) -> (f32, V3) {
        let r2 = (1.7 * self.ground.dx).powi(2);
        let (mut all, mut deep, mut flux) = (1e-6, 0.0, V3::ZERO);
        for i in self.ground.near(at, r2.sqrt()) {
            let w = (1.0 - (self.ground.p[i as usize] - at).len2() / r2).max(0.0).powi(2);
            let h = self.depth(i);
            all += w;
            deep += w * h;
            flux += self.pull(i) * (w * h.powi(3) / (3.0 * self.liquid.viscosity));
        }
        (deep / all, flux / deep.max(1e-6))
    }

    /// Steepest way down for the pressure on a vertex, along the ground.
    fn pull(&self, vertex: u32) -> V3 {
        let r = self.rank[vertex as usize];
        if r as usize >= self.net.len() {
            return V3::ZERO;
        }
        let p = |r: u32| self.ground.p[self.reached[r as usize] as usize];
        let links = &self.net.link[self.net.of(r as usize)];
        let sum = links.iter().fold(V3::ZERO, |s, &(to, w)| s + (p(to) - p(r)) * (w * (self.push[r as usize] - self.push[to as usize])));
        sum / (2.0 * self.net.area[r as usize])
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

    /// Take in `volume` arriving from above at `at` in a spot of radius `r`.
    pub fn land(&mut self, at: V3, r: f32, volume: f32) {
        for (i, share) in self.spot(at, r) {
            self.add(i, volume * share);
        }
    }

    /// Press down on the liquid around `at` with `force`, for as long as the
    /// next flow lasts.
    pub fn press(&mut self, at: V3, r: f32, force: f32) {
        for (i, share) in self.spot(at, r) {
            if self.rank[i as usize] != DRY {
                self.load.push((self.rank[i as usize], force * share / self.ground.area[i as usize]));
            }
        }
    }

    /// Vertices under a round spot, with shares that add up to 1.
    fn spot(&self, at: V3, r: f32) -> Vec<(u32, f32)> {
        let g = &*self.ground;
        let r = r.max(1.2 * g.dx);
        let weight = |i: u32| {
            let (p, n) = (g.p[i as usize], g.n[i as usize]);
            let far = ((p.x - at.x).powi(2) + (p.z - at.z).powi(2)) / (r * r);
            let level = p.y + n.y * self.depth(i);
            if n.y > 0.1 && level > at.y - 3.0 * r { (-far).exp() * g.area[i as usize] * n.y } else { 0.0 }
        };
        let mut spot: Vec<(u32, f32)> = g.around(at.x, at.z, 2.2 * r).into_iter().map(|i| (i, weight(i))).collect();
        spot.retain(|s| s.1 > 0.0);
        let all: f32 = spot.iter().map(|s| s.1).sum();
        spot.iter_mut().for_each(|s| s.1 /= all);
        spot
    }

    fn wet(&mut self, vertex: u32) -> usize {
        let i = vertex as usize;
        if self.rank[i] == DRY {
            self.rank[i] = self.reached.len() as u32;
            self.reached.push(vertex);
            self.volume.push(0.0);
            self.push.push(self.weight(self.ground.p[i].y));
        }
        self.rank[i] as usize
    }

    /// Pressure that goes with a height. It counts from the floor of the room
    /// so that small differences are not lost in a large number.
    fn weight(&self, y: f32) -> f32 {
        self.liquid.density * GRAVITY * (y - self.ground.room.lo.y)
    }

    /// Longest step that keeps the shortest ripples from growing.
    fn step(&self) -> f32 {
        let deep = self.reached.iter().zip(&self.volume).map(|(&i, v)| v / self.ground.area[i as usize]).fold(0.0, f32::max);
        let k2 = 7.0 / (self.ground.dx * self.ground.dx);
        let Liquid { density, viscosity, tension, .. } = self.liquid;
        let rate = |h: f32| {
            h.powi(3) / (3.0 * viscosity) * k2 * (density * GRAVITY + tension * k2) / (1.0 + 4.0 / 3.0 * h * h * k2)
        };
        1.0 / rate(deep.max(0.02))
    }

    /// Let it flow for `time` seconds.
    pub fn flow(&mut self, time: f32) {
        if self.reached.is_empty() {
            return;
        }
        let steps = (time / self.step()).ceil().clamp(1.0, 400.0);
        (0..steps as usize).for_each(|_| self.advance(time / steps));
        self.load.clear();
    }

    fn advance(&mut self, dt: f32) {
        let g = self.ground.clone();
        if self.net.len() != self.reached.len() {
            self.net = Net::new(&g, &self.reached, &self.rank, &self.grip);
        }
        let net = std::mem::take(&mut self.net);
        let n = net.len();
        let depth: Vec<f32> = (0..n).map(|r| self.volume[r] / net.area[r]).collect();
        let ground = |r: usize| self.reached[r] as usize;
        let top: Vec<V3> = (0..n).map(|r| g.p[ground(r)] + g.n[ground(r)] * depth[r]).collect();
        // How the free surface bends, from the way it leans to each side.
        let mut bend: Vec<V3> = (0..n)
            .map(|r| net.link[net.of(r)].iter().fold(V3::ZERO, |s, l| s + (top[l.0 as usize] - top[r]) * l.1))
            .collect();
        for s in &net.shore {
            bend[s.from as usize] += (g.p[s.to as usize] - top[s.from as usize]) * s.w;
        }
        let tension = self.liquid.tension;
        let mut pressure: Vec<f32> =
            (0..n).map(|r| self.weight(top[r].y) - tension * bend[r].dot(g.n[ground(r)]) / net.area[r]).collect();
        self.load.iter().for_each(|&(r, p)| pressure[r as usize] += p);
        spread(&net, &depth, &pressure, &mut self.push);

        // What leaves each vertex, held back where it would run empty.
        let ease = dt / (3.0 * self.liquid.viscosity);
        let run: Vec<f32> = depth.iter().map(|h| h.powi(3) * ease).collect();
        let push = &self.push;
        let mut out: Vec<f32> = (0..n)
            .map(|r| run[r] * net.link[net.of(r)].iter().map(|l| l.1 * (push[r] - push[l.0 as usize]).max(0.0)).sum::<f32>())
            .collect();
        let mut wetted: Vec<(u32, u32, f32)> = vec![];
        for s in net.shore.iter().filter(|s| depth[s.from as usize] >= s.holds) {
            let v = run[s.from as usize] * s.w * (push[s.from as usize] - self.weight(g.p[s.to as usize].y)).max(0.0);
            out[s.from as usize] += v;
            wetted.push((s.from, s.to, v));
        }
        let keep: Vec<f32> = (0..n).map(|r| (0.4 * self.volume[r] / out[r].max(1e-20)).min(1.0)).collect();
        for r in 0..n {
            let mut v = self.volume[r] - out[r] * keep[r];
            for l in &net.link[net.of(r)] {
                let s = l.0 as usize;
                v += run[s] * keep[s] * l.1 * (push[s] - push[r]).max(0.0);
            }
            self.volume[r] = v;
        }
        self.net = net;
        for (from, to, v) in wetted.into_iter().filter(|w| w.2 > 0.0) {
            let s = self.wet(to);
            self.volume[s] += v * keep[from as usize];
        }
    }
}

/// Solve (1 - div 4/3 h^2 grad) push = pressure by conjugate gradients, from
/// the last solution on. A layer many cells deep ties far more vertices
/// together than a few sweeps of relaxation would reach.
fn spread(net: &Net, depth: &[f32], pressure: &[f32], push: &mut [f32]) {
    let n = net.len();
    let mut tie = vec![0.0f32; net.link.len()];
    let mut diag = net.area.clone();
    for r in 0..n {
        for k in net.of(r) {
            let (s, w) = net.link[k];
            let h = 0.5 * (depth[r] + depth[s as usize]);
            tie[k] = w * (4.0 / 3.0) * h * h;
            diag[r] += tie[k];
        }
    }
    let times = |x: &[f32], y: &mut [f32]| {
        for r in 0..n {
            let mut sum = diag[r] * x[r];
            for k in net.of(r) {
                sum -= tie[k] * x[net.link[k].0 as usize];
            }
            y[r] = sum;
        }
    };
    let dot = |a: &[f32], b: &[f32]| -> f32 { a.iter().zip(b).map(|(a, b)| a * b).sum() };
    let mut along = vec![0.0; n];
    times(push, &mut along);
    let mut left: Vec<f32> = (0..n).map(|r| net.area[r] * pressure[r] - along[r]).collect();
    let mut dir: Vec<f32> = (0..n).map(|r| left[r] / diag[r]).collect();
    let mut rho = dot(&left, &dir);
    // Good to a few thousandths of how much the pressure varies.
    let all: f32 = net.area.iter().sum();
    let mean = dot(&net.area, pressure) / all;
    let goal: f32 = 1e-5 * (0..n).map(|r| net.area[r].powi(2) * (pressure[r] - mean).powi(2) / diag[r]).sum::<f32>();
    for _ in 0..60 {
        if rho <= goal {
            break;
        }
        times(&dir, &mut along);
        let a = rho / dot(&dir, &along);
        for r in 0..n {
            push[r] += a * dir[r];
            left[r] -= a * along[r];
        }
        let next: f32 = (0..n).map(|r| left[r] * left[r] / diag[r]).sum();
        (0..n).for_each(|r| dir[r] = left[r] / diag[r] + next / rho * dir[r]);
        rho = next;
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
        Arc::new(Ground::new(&[(&m, Xf::ID)], room, 0.12, 0.25, 0.3, |_| 0.3))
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
        let liquid = Liquid { density: 1.3, tension: 5.0, grip: 0.02, ..Liquid::kitchen(3.0) };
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
        let liquid = Liquid { density: 1.3, grip: 0.7, ..Liquid::kitchen(0.3) };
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
