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
//!
//! A layer on a ridge fans out upwards: the same volume lies less deep there
//! and flows more easily. In a hollow it is the other way round (Steiner). For
//! how it flows, it matters whether that is along the ridge or across it. A
//! deep layer does not feel relief finer than it is deep: it levels over that.
//!
//! Thin liquids are held back by their inertia and not by their viscosity: on a
//! way of a few centimetres they cannot get faster than what falls as far.
//!
//! In a crease or a gap each side has the space up to the middle. Once that is
//! full, more liquid only raises the pressure, as in a pipe that runs full
//! (Preissmann's slot), until the open surface nearby stands as high.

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
    /// Per reached vertex: volume, how the ground bends, how deep liquid can
    /// get there, and pressure as felt by the flow.
    volume: Vec<f32>,
    bend: Vec<Bend>,
    space: Vec<f32>,
    push: Vec<f32>,
    /// Pressure from whatever lands, on reached vertices.
    load: Vec<(u32, f32)>,
    net: Net,
}

/// Sum of the ground's curvatures under a thin layer, and under a deep one,
/// which does not feel any relief that is finer than it is deep.
#[derive(Copy, Clone)]
struct Bend {
    thin: f32,
    deep: f32,
}

impl Bend {
    /// 0 for a thin layer, 1 for a deep one, from its volume per area.
    fn share(volume: f32) -> f32 {
        (volume / DEEP).min(1.0)
    }

    fn at(&self, volume: f32) -> f32 {
        self.thin + (self.deep - self.thin) * Self::share(volume)
    }

    /// Depth of so much liquid per area.
    fn depth(&self, volume: f32) -> f32 {
        let (thin, deep) = (rises(volume, self.thin), rises(volume, self.deep));
        thin + (deep - thin) * Self::share(volume)
    }
}

/// The ground's links among reached vertices, by their ranks.
#[derive(Default)]
struct Net {
    first: Vec<u32>,
    link: Vec<Way>,
    area: Vec<f32>,
    /// Links that lead onto dry ground.
    shore: Vec<Shore>,
    /// For vertices at the edge, how deep liquid must come in to do so freely;
    /// 0 for the others.
    rolls: Vec<f32>,
}

/// From one reached vertex to another.
#[derive(Copy, Clone)]
struct Way {
    to: u32,
    /// Width over length.
    w: f32,
    /// How the ground bends along it.
    along: Bend,
}

#[derive(Copy, Clone)]
struct Shore {
    from: u32,
    to: u32,
    w: f32,
    along: Bend,
    /// Depth at `from` from which on it spreads there.
    holds: f32,
}

impl Net {
    fn new(g: &Ground, reached: &[u32], rank: &[u32], grip: &[f32], stout: f32) -> Net {
        let mut net = Net { first: vec![0], rolls: vec![0.0; reached.len()], ..Net::default() };
        for (r, &i) in reached.iter().enumerate() {
            net.area.push(g.area[i as usize]);
            for l in g.links(i as usize) {
                let along = Bend { thin: l.bend.0, deep: l.bend.1 };
                match rank[l.to as usize] {
                    DRY => {
                        net.shore.push(Shore { from: r as u32, to: l.to, w: l.w, along, holds: l.len * grip[l.to as usize] });
                        net.rolls[r] = stout * grip[i as usize];
                    }
                    to => net.link.push(Way { to, w: l.w, along }),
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
/// Share of its speed per second that inertia costs a layer, as if by friction:
/// down a wall this leaves it some 65 cm/s.
const LAZY: f32 = 5.0;
/// Volume per area, in cm, from which on a layer counts as deep.
const DEEP: f32 = 0.5;
/// How much steeper pressure rises with depth where there is no more space.
const SLOT: f32 = 4.0;
/// Depth in capillary lengths, per slope needed to creep, at which an edge
/// rolls on over dry ground. A thinner one is held back, so liquid gathers
/// behind it until some places run ahead: that is how drips begin.
const STOUT: f32 = 2.5;

impl Film {
    pub fn new(ground: Arc<Ground>, liquid: Liquid) -> Film {
        let grip = (0..ground.len()).map(|i| liquid.grip * unevenness(ground.p[i], ground.porous(i))).collect();
        let rank = vec![DRY; ground.len()];
        Film { ground, liquid, reached: vec![], rank, grip, volume: vec![], bend: vec![], space: vec![], push: vec![], load: vec![], net: Net::default() }
    }

    /// Depth of liquid on a vertex, 0 where it is dry. What is full is a bit
    /// deeper than it has space for, so that no gap is seen in the middle.
    pub fn depth(&self, vertex: u32) -> f32 {
        match self.rank[vertex as usize] {
            DRY => 0.0,
            r => {
                let r = r as usize;
                let depth = self.bend[r].depth(self.volume[r] / self.ground.area[vertex as usize]);
                depth.min(self.space[r] + self.ground.dx)
            }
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
            flux += self.pull(i) * (w * self.mobility(h, 0.0, 0.0));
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
        let sum = links.iter().fold(V3::ZERO, |s, l| s + (p(l.to) - p(r)) * (l.w * (self.push[r as usize] - self.push[l.to as usize])));
        sum / (2.0 * self.net.area[r as usize])
    }

    /// Put `volume` on a vertex.
    pub fn add(&mut self, vertex: u32, volume: f32) {
        let r = self.wet(vertex);
        self.volume[r] += volume;
    }

    /// The surface that something falling straight down from `from` meets first,
    /// out to `r` around: vertices that face up and hang together, unlike a cake
    /// and the plate below its rim. How deep they are covered must not count:
    /// one that stood out would catch everything from then on.
    fn under(&self, from: V3, r: f32) -> Vec<u32> {
        let g = &*self.ground;
        let mut near = g.around(from.x, from.z, r);
        near.retain(|&i| g.n[i as usize].y > 0.1);
        let far = |i: u32| (g.p[i as usize].x - from.x).hypot(g.p[i as usize].z - from.z);
        let middle = (0..near.len()).filter(|&k| far(near[k]) < 1.7 * g.dx && self.top(near[k]) < from.y);
        let Some(first) = middle.max_by(|&a, &b| self.top(near[a]).total_cmp(&self.top(near[b]))) else { return vec![] };
        let mut seen = vec![false; near.len()];
        seen[first] = true;
        let mut found = vec![near[first]];
        let mut next = 0;
        while next < found.len() {
            for l in g.links(found[next] as usize) {
                if let Ok(k) = near.binary_search(&l.to) {
                    if !std::mem::replace(&mut seen[k], true) {
                        found.push(l.to);
                    }
                }
            }
            next += 1;
        }
        found
    }

    /// Height of the liquid's surface over a vertex.
    fn top(&self, vertex: u32) -> f32 {
        let i = vertex as usize;
        self.ground.p[i].y + self.ground.n[i].y * self.depth(vertex)
    }

    /// Height at which something falling from `from` meets liquid or ground, if
    /// there is any below.
    pub fn level(&self, from: V3) -> Option<f32> {
        let r = 1.7 * self.ground.dx;
        let (mut sum, mut all) = (0.0, 0.0);
        for i in self.under(from, r) {
            let p = self.ground.p[i as usize];
            let w = (1.0 - ((p.x - from.x).powi(2) + (p.z - from.z).powi(2)) / (r * r)).max(1e-3).powi(2);
            sum += w * self.top(i);
            all += w;
        }
        (all > 0.0).then(|| sum / all)
    }

    /// Take in `volume` falling from `from` in a spot of radius `r`.
    pub fn land(&mut self, from: V3, r: f32, volume: f32) {
        for (i, share) in self.spot(from, r) {
            self.add(i, volume * share);
        }
    }

    /// Press down on the liquid under `from` with `force`, for as long as the
    /// next flow lasts.
    pub fn press(&mut self, from: V3, r: f32, force: f32) {
        for (i, share) in self.spot(from, r) {
            if self.rank[i as usize] != DRY {
                self.load.push((self.rank[i as usize], force * share / self.ground.area[i as usize]));
            }
        }
    }

    /// Vertices in a round spot under `from`, with shares that add up to 1.
    fn spot(&self, from: V3, r: f32) -> Vec<(u32, f32)> {
        let g = &*self.ground;
        let r = r.max(1.2 * g.dx);
        let weight = |i: u32| {
            let p = g.p[i as usize];
            let far = ((p.x - from.x).powi(2) + (p.z - from.z).powi(2)) / (r * r);
            (-far).exp() * g.area[i as usize] * g.n[i as usize].y
        };
        let mut spot: Vec<(u32, f32)> = self.under(from, 2.2 * r).into_iter().map(|i| (i, weight(i))).collect();
        let all: f32 = spot.iter().map(|s| s.1).sum();
        spot.iter_mut().for_each(|s| s.1 /= all);
        spot
    }

    /// Vertices under a ledge where liquid hangs at least `deep`, and lower
    /// than anywhere as close by. Where the ground is steeper than 45 degrees
    /// it runs on along that rather than let go.
    pub fn hanging(&self, deep: f32) -> Vec<u32> {
        let g = &*self.ground;
        let below = |i: u32| g.broad(i).0.y < -0.7 && self.free(i) > 0.0;
        let under = |i: u32, j: u32| !below(j) || (self.top(i), i) <= (self.top(j), j);
        let deep_there = self.reached.iter().copied().filter(|&i| below(i) && self.depth(i) >= deep);
        // Next to none is lower than its neighbours, so few need a wider look.
        let dips = deep_there.filter(|&i| g.links(i as usize).iter().all(|l| under(i, l.to)));
        dips.filter(|&i| g.near(g.p[i as usize], deep).into_iter().all(|j| under(i, j))).collect()
    }

    /// Whether the liquid on a vertex has a surface of its own: 0 where there
    /// is none, or where it fills a gap.
    fn free(&self, vertex: u32) -> f32 {
        match self.rank[vertex as usize] {
            DRY => 0.0,
            r => open(self.depth(vertex), self.space[r as usize]),
        }
    }

    /// Liquid that lies deeper than `rest` over the vertices `site` with a
    /// surface of its own, each counted for its part: rank and volume.
    fn above<'a>(&'a self, site: &'a [(u32, f32)], rest: f32) -> impl Iterator<Item = (usize, f32)> + 'a {
        let wet = site.iter().map(|&(i, part)| (i, part * self.free(i))).filter(|s| s.1 > 0.0);
        wet.map(move |(i, part)| {
            let (r, area) = (self.rank[i as usize] as usize, self.ground.area[i as usize]);
            let curve = self.bend[r].at(self.volume[r] / area);
            (r, (self.volume[r] - area * holds(rest, curve)).max(0.0) * part)
        })
    }

    /// How much that is, and where its middle is.
    pub fn excess(&self, site: &[(u32, f32)], rest: f32) -> (f32, V3) {
        let at = |r: usize| self.ground.p[self.reached[r] as usize];
        let (all, sum) = self.above(site, rest).fold((0.0, V3::ZERO), |(all, sum), (r, v)| (all + v, sum + at(r) * v));
        (all, sum / all.max(1e-12))
    }

    /// Take away the given share of it, and say how much that was.
    pub fn drain(&mut self, site: &[(u32, f32)], rest: f32, share: f32) -> f32 {
        let all: Vec<(usize, f32)> = self.above(site, rest).map(|(r, v)| (r, v * share)).collect();
        all.iter().for_each(|&(r, v)| self.volume[r] -= v);
        all.iter().map(|a| a.1).sum()
    }

    /// Take away up to `volume` over the vertex reached as number `r`, and say
    /// how much that was. A little always stays.
    pub fn drain_at(&mut self, r: usize, volume: f32) -> f32 {
        let taken = volume.min(0.5 * self.volume[r]);
        self.volume[r] -= taken;
        taken
    }

    /// Lower the pressure over `site` by up to `pressure`, for as long as the
    /// next flow lasts.
    pub fn suck(&mut self, site: &[(u32, f32)], pressure: f32) {
        let wet = site.iter().filter(|s| self.rank[s.0 as usize] != DRY);
        self.load.extend(wet.map(|&(i, part)| (self.rank[i as usize], -pressure * part)));
    }

    fn wet(&mut self, vertex: u32) -> usize {
        let i = vertex as usize;
        if self.rank[i] == DRY {
            self.rank[i] = self.reached.len() as u32;
            self.reached.push(vertex);
            self.volume.push(0.0);
            self.bend.push(Bend { thin: self.ground.curve(vertex), deep: self.ground.broad(vertex).1 });
            self.space.push(self.ground.space(vertex));
            self.push.push(self.weight(self.ground.p[i].y));
        }
        self.rank[i] as usize
    }

    /// Pressure that goes with a height. It counts from the floor of the room
    /// so that small differences are not lost in a large number.
    fn weight(&self, y: f32) -> f32 {
        self.liquid.density * GRAVITY * (y - self.ground.room.lo.y)
    }

    /// Volume that runs per time and width of a layer for a drop in pressure
    /// along the way, where the ground bends along that and across.
    fn mobility(&self, depth: f32, along: f32, across: f32) -> f32 {
        let Liquid { density, viscosity, .. } = self.liquid;
        runs(depth, along, across) / (3.0 * (viscosity + density * LAZY * depth * depth))
    }

    /// Longest step that keeps the shortest ripples from growing.
    fn step(&self) -> f32 {
        let k2 = 7.0 / (self.ground.dx * self.ground.dx);
        let Liquid { density, tension, .. } = self.liquid;
        let rate = |h: f32, curve: f32| {
            self.mobility(h, 0.0, curve.max(0.0)) * k2 * (density * GRAVITY + tension * k2) / (1.0 + 4.0 / 3.0 * h * h * k2)
        };
        let thick = |r: usize| self.volume[r] / self.ground.area[self.reached[r] as usize];
        let rates = (0..self.reached.len()).map(|r| rate(self.depth(self.reached[r]), self.bend[r].at(thick(r))));
        1.0 / rates.fold(rate(0.02, 0.0), f32::max)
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
            self.net = Net::new(&g, &self.reached, &self.rank, &self.grip, STOUT * self.liquid.capillary());
        }
        let net = std::mem::take(&mut self.net);
        let n = net.len();
        let thick: Vec<f32> = (0..n).map(|r| self.volume[r] / net.area[r]).collect();
        let whole: Vec<f32> = (0..n).map(|r| self.bend[r].depth(thick[r])).collect();
        let depth: Vec<f32> = whole.iter().zip(&self.space).map(|(h, s)| h.min(*s)).collect();
        // Where a gap is full there is no surface to bend.
        let open: Vec<f32> = whole.iter().zip(&self.space).map(|(&h, &s)| open(h, s)).collect();
        let ground = |r: usize| self.reached[r] as usize;
        let top: Vec<V3> = (0..n).map(|r| g.p[ground(r)] + g.n[ground(r)] * depth[r]).collect();
        // How the free surface bends, from the way it leans to each side.
        let mut bend: Vec<V3> = (0..n)
            .map(|r| net.link[net.of(r)].iter().fold(V3::ZERO, |s, l| s + (top[l.to as usize] - top[r]) * (l.w * open[l.to as usize])))
            .collect();
        for s in &net.shore {
            bend[s.from as usize] += (g.p[s.to as usize] - top[s.from as usize]) * s.w;
        }
        let tension = self.liquid.tension;
        let steep = SLOT * self.liquid.density * GRAVITY;
        let mut pressure: Vec<f32> = (0..n)
            .map(|r| {
                let outward = g.n[ground(r)].mix(g.broad(self.reached[r]).0, Bend::share(thick[r])).norm();
                let surface = tension * open[r] * bend[r].dot(outward) / net.area[r];
                self.weight(top[r].y) + steep * (whole[r] - depth[r]) - surface
            })
            .collect();
        self.load.iter().for_each(|&(r, p)| pressure[r as usize] += p);
        spread(&net, &depth, &pressure, &mut self.push);

        // What leaves each vertex, held back where it would run empty.
        let push = &self.push;
        let run = |r: usize, along: &Bend| {
            let (all, along) = (self.bend[r].at(thick[r]), along.at(thick[r]));
            self.mobility(depth[r], along, all - along) * dt
        };
        let mut flows: Vec<(u32, u32, f32)> = Vec::with_capacity(net.link.len() / 2);
        let mut out = vec![0.0f32; n];
        for r in 0..n {
            // Every pair of neighbours once, from the higher pressure down.
            for l in net.link[net.of(r)].iter().filter(|l| l.to as usize > r) {
                let to = l.to as usize;
                let (from, to) = if push[r] > push[to] { (r, to) } else { (to, r) };
                let free = if net.rolls[to] > 0.0 { (depth[from] / net.rolls[to]).powi(3).min(1.0) } else { 1.0 };
                let v = run(from, &l.along) * free * l.w * (push[from] - push[to]);
                out[from] += v;
                flows.push((from as u32, to as u32, v));
            }
        }
        let mut wetted: Vec<(u32, u32, f32)> = vec![];
        for s in net.shore.iter().filter(|s| depth[s.from as usize] >= s.holds) {
            let v = run(s.from as usize, &s.along) * s.w * (push[s.from as usize] - self.weight(g.p[s.to as usize].y)).max(0.0);
            out[s.from as usize] += v;
            wetted.push((s.from, s.to, v));
        }
        let keep: Vec<f32> = (0..n).map(|r| (0.4 * self.volume[r] / out[r].max(1e-20)).min(1.0)).collect();
        (0..n).for_each(|r| self.volume[r] -= out[r] * keep[r]);
        flows.iter().for_each(|&(from, to, v)| self.volume[to as usize] += v * keep[from as usize]);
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
            let l = &net.link[k];
            let h = 0.5 * (depth[r] + depth[l.to as usize]);
            tie[k] = l.w * (4.0 / 3.0) * h * h;
            diag[r] += tie[k];
        }
    }
    let times = |x: &[f32], y: &mut [f32]| {
        for r in 0..n {
            let mut sum = diag[r] * x[r];
            for k in net.of(r) {
                sum -= tie[k] * x[net.link[k].to as usize];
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

/// How far from full a gap is that has `space` up to its middle, from 0 to 1.
fn open(depth: f32, space: f32) -> f32 {
    (6.0 - 6.0 * depth / space).clamp(0.0, 1.0)
}

/// Liquid per area that lies so deep on ground that bends by `curve`.
fn holds(depth: f32, curve: f32) -> f32 {
    depth * (1.0 + 0.5 * curve * depth).max(0.5)
}

/// Depth of so much liquid per area on ground that bends by `curve`.
fn rises(volume: f32, curve: f32) -> f32 {
    2.0 * volume / (1.0 + (1.0 + 2.0 * curve * volume).max(0.0).sqrt())
}

/// What the cube of the depth stands for on level ground: how easily a layer
/// runs where the ground bends along its way and across. Along a wire this
/// meets the exact solution within a few hundredths, and so it does around one.
fn runs(depth: f32, along: f32, across: f32) -> f32 {
    let (bends, fans) = (0.5 * along * depth, across * depth);
    depth.powi(3) * (1.0 + bends).max(0.375) * (1.0 + fans + 0.12 * fans * fans).max(0.15)
}

/// How much more or less than usual a spot of ground resists being wetted:
/// it varies over the width of a drip, or a front would come down as evenly as
/// a curtain. Crumb and its pores hold a front here and let it slip through
/// there, so that it runs down in fingers.
fn unevenness(p: V3, porous: bool) -> f32 {
    let at = |scale: f32, shift: f32| noise::gradient::<false>(V3x8::splat(p * scale + V3::splat(shift))).0.lane(0);
    let more = if porous { 0.26 + at(0.42, 3.7) + 2.8 * at(0.77, 9.2) } else { 1.9 * at(0.42, 3.7) + 0.9 * at(1.3, 9.2) };
    more.exp().clamp(0.25, 5.0)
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
        // Huppert (1982): r = 0.894 (g V^3 / 3 nu)^(1/8) t^(1/8), where only
        // viscosity holds it back.
        let liquid = Liquid { density: 1.3, tension: 5.0, grip: 0.02, ..Liquid::kitchen(10.0) };
        let mut film = Film::new(slab(), liquid);
        drop_of(&mut film, 5.0);
        let theory = |t: f32| 0.894 * (GRAVITY * 125.0 / (3.0 * 100.0 / 1.3) * t).powf(0.125);
        film.flow(4.0);
        let (a, b) = (width(&film), theory(4.0));
        film.flow(8.0);
        let (c, d) = (width(&film), theory(12.0));
        assert!((a / b - 1.0).abs() < 0.08 && (c / d - 1.0).abs() < 0.08, "{a} for {b}, {c} for {d}");
        assert!((film.total() - 5.0).abs() < 1e-3, "{}", film.total());
    }

    #[test]
    fn syrup_comes_down_crumb_in_tongues() {
        // As much of it all along the upper edge of a wall of cake.
        let wall = shapes::rounded_box(v3(10.0, 7.0, 2.0), 0.3, 3);
        let room = Aabb::new(v3(-6.0, -0.5, -2.0), v3(6.0, 8.5, 2.0));
        let ground = Ground::new(&[(&wall, Xf::ID)], room, 0.12, 0.25, 0.6, |_| 0.6).soaking(&[(&wall, Xf::ID, 0.1)]);
        let g = Arc::new(ground);
        let mut film = Film::new(g.clone(), Liquid::kitchen(1.5));
        for _ in 0..100 {
            (0..20).for_each(|k| film.land(v3(0.5 * k as f32 - 4.75, 8.3, 0.7), 0.3, 8.0 / 60.0 / 20.0));
            film.flow(1.0 / 60.0);
        }
        // How far down it has come, every quarter of a centimetre.
        let wet = film.reached.iter().filter(|&&i| film.depth(i) > 0.02).map(|&i| g.p[i as usize]).filter(|p| p.z > 0.9);
        let down = |x: f32| wet.clone().filter(|p| (p.x - x).abs() < 0.15).map(|p| 7.0 - p.y).fold(0.0, f32::max);
        let all: Vec<f32> = (-18..=18).map(|k| down(0.25 * k as f32)).collect();
        let far = all.iter().copied().fold(0.0, f32::max);
        let tongues = all.windows(2).filter(|w| w[0] < 0.6 * far && w[1] >= 0.6 * far).count();
        assert!(tongues > 2, "{tongues} tongues: {all:.1?}");
    }

    #[test]
    fn a_puddle_comes_to_rest_at_the_height_its_edge_can_hold() {
        let liquid = Liquid { density: 1.3, grip: 0.7, ..Liquid::kitchen(0.3) };
        let mut film = Film::new(slab(), liquid);
        drop_of(&mut film, 4.0);
        (0..10).for_each(|_| film.flow(3.0));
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

    #[test]
    fn water_makes_a_puddle_as_deep_as_it_should_be_and_does_not_race() {
        let floor = shapes::rounded_box(v3(30.0, 1.0, 30.0), 0.2, 3);
        let room = Aabb::new(v3(-13.0, -0.5, -13.0), v3(13.0, 2.0, 13.0));
        let ground = Arc::new(Ground::new(&[(&floor, Xf::ID)], room, 0.2, 0.25, 0.9, |_| 0.9));
        let mut film = Film::new(ground, Liquid::kitchen(0.001));
        for _ in 0..90 {
            film.land(v3(0.0, 9.0, 0.0), 0.4, 20.0 / 60.0);
            film.flow(1.0 / 60.0);
        }
        // Where it is still poured it lies deeper, or it would not run.
        assert!(film.step() > 1.0 / 60.0 / 100.0, "{} s", film.step());
        (0..60).for_each(|_| film.flow(1.0 / 60.0));
        let mean = film.total() / (width(&film).powi(2) * std::f32::consts::PI);
        // Twice the capillary length times the sine of half its angle.
        assert!((mean / 0.27 - 1.0).abs() < 0.2, "{mean}");
    }

    #[test]
    fn a_rough_floor_does_not_show_through_a_deep_puddle() {
        // A dish with bumps of half a millimetre every 12 mm.
        let height = |x: f32, z: f32| {
            let wall = ((x.hypot(z) - 3.0) / 0.5).clamp(0.0, 1.0);
            1.0 + 0.05 * (5.24 * x).sin() * (5.24 * z).sin() + 1.5 * wall * wall
        };
        let at = |k: usize| k as f32 * 0.05 - 4.0;
        let rows: Vec<Vec<f32>> = (0..=160).map(|j| (0..=160).map(|i| height(at(i), at(j))).collect()).collect();
        let dish = shapes::height_grid(8.0, 8.0, 160, 160, &rows);
        let room = Aabb::new(v3(-3.8, 0.5, -3.8), v3(3.8, 3.0, 3.8));
        let g = Arc::new(Ground::new(&[(&dish, Xf::ID)], room, 0.12, 0.25, 1.2, |_| 1.2));
        let mut film = Film::new(g.clone(), Liquid { grip: 0.6, ..Liquid::kitchen(3.0) });
        for k in 0..150 {
            if k < 60 {
                film.land(v3(0.0, 9.0, 0.0), 0.4, 15.0 / 60.0);
            }
            film.flow(1.0 / 60.0);
        }
        let tops = g.around(0.0, 0.0, 2.2).into_iter().map(|i| film.top(i));
        let (low, high) = tops.fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)));
        // The middle, where it was poured, still stands a bit higher.
        assert!(high - low < 0.08, "{low} to {high}");
    }

    #[test]
    fn a_layer_fans_out_on_a_wire_as_theory_says() {
        // Volume per area around a cylinder, and the exact flow along it.
        let (a, h) = (0.15f32, 0.3f32);
        let volume = ((a + h).powi(2) - a * a) / (2.0 * a);
        assert!((rises(volume, 1.0 / a) - h).abs() < 1e-4);
        for x in [0.3f32, 1.0, 2.0] {
            let y = 1.0 + x;
            let exact = 3.0 / (16.0 * x.powi(3)) * (y.powi(4) * (4.0 * y.ln() - 3.0) + 4.0 * y * y - 1.0);
            assert!((runs(x * a, 0.0, 1.0 / a) / (x * a).powi(3) / exact - 1.0).abs() < 0.03, "{x}");
        }
    }

    #[test]
    fn a_layer_goes_round_a_bend_as_theory_says() {
        // Inside a pipe and over a rod, by depth over radius.
        for x in [-0.5f32, 0.3, 1.0] {
            let y = 1.0 + x;
            let exact = 1.5 / x.powi(3) * (0.25 * (y * y - 1.0) * (1.0 + y * y) - y * y * y.ln());
            assert!((runs(x.abs(), x.signum(), 0.0) / x.abs().powi(3) / exact - 1.0).abs() < 0.03, "{x}");
        }
    }

    #[test]
    fn a_gap_that_is_full_takes_no_more() {
        // Two walls a centimetre apart on a slab, one leaning over the gap.
        let slab = shapes::rounded_box(v3(8.0, 1.0, 8.0), 0.2, 3);
        let wall = shapes::rounded_box(v3(1.6, 1.6, 5.0), 0.2, 3);
        let lean = Xf::translate(v3(1.45, 0.9, 0.0)) * Xf::rotate(V3::Z, 0.35);
        let parts = [(&slab, Xf::ID), (&wall, Xf::translate(v3(-1.1, 1.0, 0.0))), (&wall, lean)];
        let room = Aabb::new(v3(-4.0, -0.5, -4.0), v3(4.0, 4.0, 4.0));
        let ground = Arc::new(Ground::new(&parts, room, 0.1, 0.25, 0.9, |_| 0.9));
        let level = |x: f32, z: f32| {
            let floor = |i: &&u32| ground.n[**i as usize].y > 0.8 && ground.p[**i as usize].y < 1.4;
            *ground.around(x, z, 0.15).iter().find(floor).unwrap()
        };
        let space = ground.space(level(0.2, 0.0));
        assert!(space > 0.3 && space < 1.0, "{space} in a gap of 1");
        let open = level(0.0, 3.5);
        assert!(ground.space(open).is_infinite() && ground.curve(open).abs() < 0.3, "{}", ground.curve(open));
        let mut film = Film::new(ground.clone(), Liquid::kitchen(3.0));
        for _ in 0..120 {
            film.land(v3(0.0, 9.0, 0.0), 0.2, 0.1);
            film.flow(1.0 / 60.0);
        }
        assert!((film.total() - 12.0).abs() < 1e-3);
        let within = |i: &u32| film.depth(*i) <= ground.space(*i) + 0.101;
        assert!(film.reached.iter().all(within));
        // It has filled the gap and run out at both ends.
        let far = film.reached.iter().map(|&i| ground.p[i as usize].z.abs()).fold(0.0, f32::max);
        assert!(far > 2.6 && far < 4.0, "{far}");
    }

    #[test]
    fn syrup_comes_down_a_side_in_tongues_with_thick_ends() {
        let disc = shapes::lathe(&[(0.0, 0.0), (4.1, 0.0), (4.5, 0.4), (4.5, 4.6), (4.1, 5.0), (0.0, 5.0)], 128);
        let room = Aabb::new(v3(-6.0, -0.5, -6.0), v3(6.0, 6.5, 6.0));
        let ground = Arc::new(Ground::new(&[(&disc, Xf::ID)], room, 0.1, 0.25, 0.9, |_| 0.9));
        let mut film = Film::new(ground.clone(), Liquid::kitchen(2.0));
        for _ in 0..300 {
            film.land(v3(0.3, 9.0, 0.2), 0.3, 0.15);
            film.flow(1.0 / 60.0);
        }
        // How far down it has come all around, 4 mm apart, and how thick it is.
        const AROUND: usize = 72;
        let mut down = [5.0f32; AROUND];
        let side = |i: &&u32| ground.n[**i as usize].y.abs() < 0.5;
        let place = |i: u32| {
            let p = ground.p[i as usize];
            (((p.z.atan2(p.x) / std::f32::consts::TAU).rem_euclid(1.0) * AROUND as f32) as usize % AROUND, p.y)
        };
        for (a, y) in film.reached.iter().filter(side).map(|&i| place(i)) {
            down[a] = down[a].min(y);
        }
        let behind: Vec<bool> = (0..AROUND).map(|a| down[a] > down[(a + 5) % AROUND].min(down[(a + AROUND - 5) % AROUND]) + 0.6).collect();
        let gaps = (0..AROUND).filter(|&a| behind[a] && !behind[(a + 1) % AROUND]).count();
        assert!((2..9).contains(&gaps), "{gaps} gaps in {down:.1?}");
        let mean = |lo: f32, hi: f32| {
            let within = |i: &&u32| (lo..hi).contains(&(place(**i).1 - down[place(**i).0]));
            let all: Vec<f32> = film.reached.iter().filter(side).filter(within).map(|&i| film.depth(i)).collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        let (front, film) = (mean(0.2, 0.7), mean(1.2, 9.0));
        assert!(front > 1.05 * film, "{front} in front, {film} behind");
    }
}
