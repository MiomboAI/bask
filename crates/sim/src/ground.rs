//! The surface a thin layer of liquid lies on.
//!
//! Real relief has pores and gaps finer than the liquid can follow: surface
//! tension bridges them. The ground is therefore the solids' surface closed
//! by a ball of about the capillary length, as an even mesh with the weights
//! needed to take differences along it.

use crate::grid::Grid;
use crate::nets::{self, Net};
use crate::sdf::{distance, distance_by};
use em_base::{Aabb, Xf, V3};
use em_geo::Mesh;
use std::collections::HashMap;

pub struct Ground {
    pub p: Vec<V3>,
    pub n: Vec<V3>,
    pub area: Vec<f32>,
    /// Its faces, by their corners.
    pub quad: Vec<[u32; 4]>,
    /// Depth of liquid that goes into it at each vertex, cm; empty if all of it
    /// is tight.
    pub soaks: Vec<f32>,
    /// Distance between neighbours, about.
    pub dx: f32,
    pub room: Aabb,
    /// Height above the ground is the value here plus `ball`.
    pub field: Grid,
    pub ball: f32,
    /// Neighbours of vertex `i`: `next[first[i]..first[i + 1]]`.
    first: Vec<u32>,
    next: Vec<Link>,
    /// Normals and curvatures as a layer some millimetres deep feels them.
    broad: Vec<(V3, f32)>,
    /// Vertices by their place seen from above.
    columns: HashMap<(i32, i32), Vec<u32>>,
}

/// A way from one vertex to a neighbour.
#[derive(Copy, Clone, Debug)]
pub struct Link {
    pub to: u32,
    /// Width of the border between the two over their distance.
    pub w: f32,
    pub len: f32,
    /// Curvature of the ground along it, as it is and as a layer some
    /// millimetres deep feels it. Positive over a ridge.
    pub bend: (f32, f32),
}

/// Relief narrower than about this is not felt by a deep layer: root mean
/// square distance, in cm, over which the ground is averaged for it.
const BROAD: f32 = 0.35;
/// How steep liquid stands on something porous, relative to other ground.
const WETS: f32 = 0.35;

impl Ground {
    /// Ground over `parts` within `room`, bridging gaps a ball of radius
    /// `ball` cannot enter. Heights above it are known up to `reach`, which
    /// may differ from place to place and is at most `deepest`.
    pub fn new(parts: &[(&Mesh, Xf)], room: Aabb, dx: f32, ball: f32, deepest: f32, reach: impl Fn(V3) -> f32 + Sync) -> Ground {
        let mesh = |n: Net| {
            let mut m = Mesh { p: n.p, ..Mesh::default() };
            n.quad.iter().for_each(|q| m.quad(q[0], q[1], q[2], q[3]));
            m
        };
        let below = ball + 4.0 * dx;
        // Grow by the ball, then shrink by it.
        let grown = mesh(nets::surface(&distance(parts, room, dx, below), ball));
        let band = |p: V3| below.max(reach(p) - ball);
        let field = distance_by(&[(&grown, Xf::ID)], room, dx, below.max(deepest - ball), band);
        let mut net = nets::surface(&field, -ball);
        relax(&mut net, |p| {
            let (v, g) = field.smooth(p);
            p - g.norm() * (v + ball)
        });
        let n = net.p.iter().map(|&p| field.smooth(p).1.norm()).collect();
        let Net { p, quad } = net;
        let mut area = vec![0.0; p.len()];
        let mut ways: Vec<(u32, u32, f32)> = vec![];
        for q in &quad {
            // Cut every quad along its shorter diagonal.
            let at = |k: usize| p[q[k] as usize];
            let short = (at(0) - at(2)).len2() <= (at(1) - at(3)).len2();
            let tris = if short { [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] } else { [[q[0], q[1], q[3]], [q[1], q[2], q[3]]] };
            for t in tris {
                let [a, b, c] = t.map(|i| p[i as usize]);
                let twice = (b - a).cross(c - a).len().max(1e-12);
                for k in 0..3 {
                    area[t[k] as usize] += twice / 6.0;
                    // Half the cotangent of the angle across the edge.
                    let (i, j, o) = (t[(k + 1) % 3], t[(k + 2) % 3], p[t[k] as usize]);
                    let w = 0.5 * (p[i as usize] - o).dot(p[j as usize] - o) / twice;
                    ways.push((i, j, w));
                    ways.push((j, i, w));
                }
            }
        }
        // Slivers in a crease would otherwise count as bottomless wells.
        area.iter_mut().for_each(|a| *a = a.max(0.3 * dx * dx));
        ways.sort_unstable_by_key(|w| (w.0, w.1));
        let mut first = vec![0u32; p.len() + 1];
        let mut next: Vec<Link> = vec![];
        for same in ways.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let (i, j) = (same[0].0, same[0].1);
            let len = (p[i as usize] - p[j as usize]).len();
            let w: f32 = same.iter().map(|w| w.2).sum();
            // The diagonal of a square carries nothing, and slivers must not
            // make liquid flow uphill.
            if w > 0.03 {
                next.push(Link { to: j, w, len, bend: (0.0, 0.0) });
                first[i as usize + 1] += 1;
            }
        }
        for i in 0..p.len() {
            first[i + 1] += first[i];
        }
        let mut columns: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, q) in p.iter().enumerate() {
            columns.entry(Self::column(q.x, q.z)).or_default().push(i as u32);
        }
        let mut g = Ground { p, n, area, quad, soaks: vec![], dx, room, field, ball, first, next, broad: vec![], columns };
        g.broad = g.averaged();
        g.bend();
        g
    }

    /// The same where each of the parts takes in liquid to such a depth, in cm.
    pub fn soaking(mut self, parts: &[(&Mesh, Xf, f32)]) -> Ground {
        let mut depths: Vec<f32> = parts.iter().map(|p| p.2).collect();
        depths.sort_by(f32::total_cmp);
        depths.dedup();
        if depths.iter().all(|&d| d == 0.0) {
            return self;
        }
        // Every vertex belongs to the part that it is nearest to.
        let far = self.ball + 4.0 * self.dx;
        let all: Vec<(f32, Grid)> = depths.into_iter().map(|d| {
            let like: Vec<(&Mesh, Xf)> = parts.iter().filter(|p| p.2 == d).map(|p| (p.0, p.1)).collect();
            (d, distance(&like, self.room, self.dx, far))
        }).collect();
        let depth = |p: &V3| all.iter().map(|(d, g)| (g.sample(*p).0, *d)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |n| n.1);
        self.soaks = self.p.iter().map(depth).collect();
        self
    }

    /// Work out how the ground bends along each link.
    fn bend(&mut self) {
        for i in 0..self.len() {
            for l in &mut self.next[self.first[i] as usize..self.first[i + 1] as usize] {
                let to = l.to as usize;
                let way = self.p[to] - self.p[i];
                let along = |turn: V3| turn.dot(way) / way.len2().max(1e-12);
                l.bend = (along(self.n[to] - self.n[i]), along(self.broad[to].0 - self.broad[i].0));
            }
        }
    }

    /// Normal and curvature of every vertex, averaged along the surface.
    fn averaged(&self) -> Vec<(V3, f32)> {
        // Going half way to the mean of the neighbours is a small blur; so
        // many of them add up to the width wanted.
        let blurs = (BROAD * BROAD / (0.5 * self.dx * self.dx)).ceil() as usize;
        let mut now: Vec<(V3, f32)> = (0..self.len()).map(|i| (self.n[i], self.curve(i as u32))).collect();
        for _ in 0..blurs {
            let one = |i: usize| {
                let (n, c) = now[i];
                let half = 0.5 / self.links(i).iter().map(|l| l.w).sum::<f32>().max(1e-6);
                self.links(i).iter().fold((n, c), |sum, l| {
                    let (near, w) = (now[l.to as usize], l.w * half);
                    (sum.0 + (near.0 - n) * w, sum.1 + (near.1 - c) * w)
                })
            };
            let part = |c: usize| (c * 4096..((c + 1) * 4096).min(now.len())).map(one).collect::<Vec<_>>();
            now = em_base::par::map(now.len().div_ceil(4096), part).concat();
        }
        now.into_iter().map(|(n, c)| (n.norm(), c)).collect()
    }

    /// How steep the edge of a liquid stands on a vertex, next to one on tight
    /// ground: what is porous draws it out thin.
    pub fn sucks(&self, vertex: usize) -> f32 {
        if self.soaks.get(vertex).is_some_and(|s| *s > 0.0) { WETS } else { 1.0 }
    }

    pub fn len(&self) -> usize {
        self.p.len()
    }
    pub fn is_empty(&self) -> bool {
        self.p.is_empty()
    }

    #[inline(always)]
    pub fn links(&self, i: usize) -> &[Link] {
        &self.next[self.first[i] as usize..self.first[i + 1] as usize]
    }

    /// Height above the ground at `p`, and the direction in which it grows.
    pub fn height(&self, p: V3) -> (f32, V3) {
        let (v, g) = self.field.smooth(p);
        (v + self.ball, g.norm())
    }

    /// Sum of the two curvatures at a vertex, per cm: positive on a ridge.
    pub fn curve(&self, vertex: u32) -> f32 {
        let i = vertex as usize;
        let lean = self.links(i).iter().fold(V3::ZERO, |s, l| s + (self.p[l.to as usize] - self.p[i]) * l.w);
        (-lean.dot(self.n[i]) / self.area[i]).clamp(-1.0 / self.dx, 1.0 / self.dx)
    }

    /// The normal and the sum of the curvatures at a vertex as a layer some
    /// millimetres deep feels them, without the finer relief.
    pub fn broad(&self, vertex: u32) -> (V3, f32) {
        self.broad[vertex as usize]
    }

    /// How far up from a vertex space is its own: as far as no other part of
    /// the ground is closer. Endless where none is within known heights.
    pub fn space(&self, vertex: u32) -> f32 {
        // In a round hollow that is up to its axis, where all is as close.
        let bends = self.links(vertex as usize).iter().map(|l| l.bend.1).fold(0.0, f32::min);
        let known = self.field.far + self.ball;
        let axis = if bends * known < -1.0 { -1.0 / bends } else { f32::INFINITY };
        let (p, n) = (self.p[vertex as usize], self.n[vertex as usize]);
        let above = |up: f32| self.field.sample(p + n * up).0;
        // The ball that closed the ground touches it here, so there is room up
        // to its middle. Height missing there is the lattice's fault, which
        // cuts sharp corners.
        let short = above(self.ball).min(0.0);
        let mut up = self.ball;
        while up < axis {
            let above = above(up);
            if above >= self.field.far {
                return axis;
            }
            if above - short + self.ball < 0.9 * up - 0.2 * self.dx {
                return up;
            }
            up += 0.5 * self.dx;
        }
        axis
    }

    fn column(x: f32, z: f32) -> (i32, i32) {
        ((x * 2.0).floor() as i32, (z * 2.0).floor() as i32)
    }

    /// Vertices no farther than `r` from `(x, z)` seen from above.
    pub fn around(&self, x: f32, z: f32, r: f32) -> Vec<u32> {
        self.pick(x, z, r, |p| (p.x - x).powi(2) + (p.z - z).powi(2) <= r * r)
    }

    /// Vertices no farther than `r` from `q`.
    pub fn near(&self, q: V3, r: f32) -> Vec<u32> {
        self.pick(q.x, q.z, r, |p| (p - q).len2() <= r * r)
    }

    fn pick(&self, x: f32, z: f32, r: f32, wanted: impl Fn(V3) -> bool) -> Vec<u32> {
        let (lo, hi) = (Self::column(x - r, z - r), Self::column(x + r, z + r));
        let mut out = vec![];
        for j in lo.1..=hi.1 {
            for i in lo.0..=hi.0 {
                if let Some(c) = self.columns.get(&(i, j)) {
                    out.extend(c.iter().copied().filter(|&v| wanted(self.p[v as usize])));
                }
            }
        }
        out.sort_unstable();
        out
    }
}

/// Even out the spacing of vertices, keeping them on the surface.
fn relax(net: &mut Net, onto: impl Fn(V3) -> V3 + Sync) {
    let mut near: Vec<Vec<u32>> = vec![vec![]; net.p.len()];
    for q in &net.quad {
        (0..4).for_each(|k| near[q[k] as usize].push(q[(k + 1) % 4]));
    }
    for _ in 0..4 {
        let p = &net.p;
        let next = em_base::par::map(p.len().div_ceil(4096), |c| {
            let one = |i: usize| {
                let around = &near[i];
                if around.len() < 3 {
                    return p[i];
                }
                let mean = around.iter().fold(V3::ZERO, |s, &j| s + p[j as usize]) / around.len() as f32;
                onto(p[i].mix(mean, 0.7))
            };
            (c * 4096..((c + 1) * 4096).min(p.len())).map(one).collect::<Vec<_>>()
        });
        net.p = next.concat();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::shapes;

    #[test]
    fn ground_bridges_gaps_and_measures_true() {
        // Two slabs with a 2 mm gap between them.
        let slab = shapes::rounded_box(v3(4.0, 1.0, 4.0), 0.1, 3);
        let at = |x: f32| Xf::translate(v3(x, 0.0, 0.0));
        let room = Aabb::new(v3(-5.0, -0.5, -3.0), v3(5.0, 2.0, 3.0));
        let lowest = |ball: f32| {
            let g = Ground::new(&[(&slab, at(-2.1)), (&slab, at(2.1))], room, 0.1, ball, 0.3, |_| 0.3);
            let mid = g.around(0.0, 0.0, 0.12).into_iter().map(|i| g.p[i as usize]);
            (mid.map(|p| p.y).fold(f32::NEG_INFINITY, f32::max), g)
        };
        let (y, g) = lowest(0.25);
        assert!(y > 0.9 && y <= 1.0, "gap filled up to {y}");
        // Flat top: area adds up, and height differences along it are true.
        let top: Vec<usize> = (0..g.len()).filter(|&i| g.n[i].y > 0.99 && (g.p[i].x - 2.0).abs() < 1.0 && g.p[i].z.abs() < 1.0).collect();
        let area: f32 = top.iter().map(|&i| g.area[i]).sum();
        assert!((area - 4.0).abs() < 0.3, "{area}");
        // The weights' Laplacian of x^2 is 2.
        let mean: f32 = top.iter().map(|&i| {
            let f = |j: usize| g.p[j].x * g.p[j].x;
            g.links(i).iter().map(|l| l.w * (f(l.to as usize) - f(i))).sum::<f32>() / g.area[i]
        }).sum::<f32>() / top.len() as f32;
        assert!((mean - 2.0).abs() < 0.05, "{mean}");
    }

    #[test]
    fn nothing_is_in_the_way_around_a_thin_bar() {
        let bar = shapes::rounded_box(v3(3.0, 0.16, 0.8), 0.07, 3);
        let room = Aabb::new(v3(-3.0, -1.5, -2.0), v3(3.0, 1.5, 2.0));
        let g = Ground::new(&[(&bar, Xf::ID)], room, 0.1, 0.6, 1.5, |_| 1.5);
        let least = (0..g.len()).map(|i| g.space(i as u32)).fold(f32::INFINITY, f32::min);
        assert_eq!(least, f32::INFINITY);
    }
}
