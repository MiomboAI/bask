//! Copies set into a surface on all sides: seeds in a berry, sesame on a
//! bun, drops on a cold glass, studs in leather.

use crate::group::Solid;
use em_base::{hash, par, v3, Xf, V3};
use em_geo::{Mesh, Ray, Shape};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

/// A dimple pressed into a surface by what sits there.
#[derive(Clone)]
pub struct Dent {
    pub p: V3,
    pub radius: f32,
    pub depth: f32,
}

/// Fraction of a turn between neighbours on a plant's spiral.
const GOLDEN: f32 = 0.381_966;
/// How far one may be off its place there, in distances to the next.
const LOOSE: f32 = 0.2;

/// Pose of something at `p` that stands along `n` with its front downhill.
fn stand(p: V3, n: V3) -> Xf {
    let down = -V3::Y + n * n.y;
    let z = if down.len2() > 1e-6 { down.norm() } else { n.basis().0 };
    Xf { x: n.cross(z), y: n, z, o: p }
}

/// What already sits somewhere, so that the next keeps its distance.
struct Taken {
    cell: f32,
    near: HashMap<[i32; 3], Vec<(V3, f32)>>,
}

impl Taken {
    /// For copies with these radii.
    fn new(reach: &[f32]) -> Taken {
        Taken { cell: reach.iter().fold(1e-3f32, |m, r| m.max(2.0 * r)), near: HashMap::new() }
    }

    fn key(&self, p: V3) -> [i32; 3] {
        [p.x, p.y, p.z].map(|c| (c / self.cell).floor() as i32)
    }

    fn is_free(&self, p: V3, r: f32) -> bool {
        let c = self.key(p);
        let around = (0..27).map(|i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]);
        around.filter_map(|c| self.near.get(&c)).flatten().all(|(q, s)| (*q - p).len() > (r + s) * 0.9)
    }

    fn take(&mut self, p: V3, r: f32) {
        self.near.entry(self.key(p)).or_default().push((p, r));
    }
}

/// `n` places spread evenly over `base`, no closer than the copies' radii
/// allow. `keep` is the share of places wanted at a point.
pub fn strewn(base: &Solid, reach: &[f32], keep: impl Fn(V3) -> f32, rnd: &mut impl FnMut() -> f32) -> Vec<Option<Xf>> {
    // Triangles are picked by area through a running sum.
    let mut sum = 0.0;
    let mut table: Vec<(f32, usize, usize)> = vec![];
    for (k, piece) in base.group.pieces.iter().enumerate().filter(|p| !p.1.slight) {
        for t in 0..piece.shape.mesh.tri.len() {
            sum += twice_area(&piece.shape.mesh, &piece.xf, t);
            table.push((sum, k, t));
        }
    }
    let mut taken = Taken::new(reach);
    let mut place = |r: f32| -> Option<Xf> {
        for _ in 0..60 {
            let u = rnd() * sum;
            let &(_, k, t) = table.get(table.partition_point(|e| e.0 < u))?;
            let (mut u, mut v) = (rnd(), rnd());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            let piece = &base.group.pieces[k];
            let (p, n) = surface_at(&piece.shape.mesh, &piece.xf, t, u, v);
            let free = taken.is_free(p, r);
            if rnd() < keep(p) && free {
                taken.take(p, r);
                return Some(stand(p, n));
            }
        }
        None
    };
    reach.iter().map(|&r| place(r)).collect()
}

/// The same over something that changes its shape. Its triangles are others in every frame, so
/// each copy has straight lines of its own instead, always the same ones, and sits where the
/// first of them goes through the surface in a place that is wanted. Lines that come from all
/// sides alike meet every part of a surface as often as it is large. `keep` answers for many
/// points at once.
pub fn rooted(base: &Solid, reach: &[f32], keep: impl Fn(&[V3]) -> Vec<f32> + Sync, seed: u64) -> Vec<Option<Xf>> {
    // As many lines for each copy at a time, so often, and as many copies for one processor.
    const LINES: u32 = 8;
    const ROUNDS: u32 = 50;
    const SHARE: usize = 256;
    let solids: Vec<(Arc<Shape>, Xf)> = base.group.solids().map(|(p, xf)| (p.shape.clone(), xf)).collect();
    let area = |(s, xf): &(Arc<Shape>, Xf)| (0..s.mesh.tri.len()).map(|t| twice_area(&s.mesh, xf, t)).sum::<f32>();
    let areas: Vec<f32> = solids.iter().map(area).collect();
    let all: f32 = areas.iter().sum();
    let own = |i: usize, line: u32, n: u32| {
        let copy = hash::combine(hash::combine(seed as u32, (seed >> 32) as u32), i as u32);
        hash::unit(hash::combine(hash::combine(copy, line), n))
    };
    // Where a line of copy `i` goes through the solid that it is for.
    let through = |i: usize, line: u32, out: &mut Vec<(V3, V3)>| {
        let u = |n| own(i, line, n);
        let mut left = u(0) * all;
        let which = areas.iter().position(|a| {
            left -= a;
            left < 0.0
        });
        let Some((shape, xf)) = which.map(|k| &solids[k]) else { return };
        let (middle, far) = (shape.bounds().center(), 0.5 * shape.bounds().size().len());
        let (y, a, b) = (2.0 * u(1) - 1.0, TAU * u(2), TAU * u(3));
        let flat = (1.0 - y * y).max(0.0).sqrt();
        let d = v3(flat * a.cos(), y, flat * a.sin());
        let (side, up) = d.basis();
        let o = middle + (side * b.cos() + up * b.sin()) * (far * u(4).sqrt()) - d * (1.01 * far);
        let mut ray = Ray { o, d, tmin: 0.0, tmax: 2.02 * far };
        while let (Some((u, v, t)), _) = shape.hit(&mut ray, 0.0) {
            out.push(surface_at(&shape.mesh, xf, t as usize, u, v));
            (ray.tmin, ray.tmax) = (ray.tmax + 1e-4 * far, 2.02 * far);
        }
    };
    let mut spots = vec![None; reach.len()];
    let mut taken = Taken::new(reach);
    let mut open: Vec<usize> = (0..reach.len()).collect();
    for round in 0..ROUNDS {
        // The places that are wanted for each copy, in the order of its lines.
        let found = par::map(open.len().div_ceil(SHARE), |k| {
            let (mut met, mut whose) = (vec![], vec![]);
            for &i in open.iter().skip(k * SHARE).take(SHARE) {
                for line in round * LINES..(round + 1) * LINES {
                    through(i, line, &mut met);
                    whose.resize(met.len(), (i, line));
                }
            }
            let share = keep(&met.iter().map(|m| m.0).collect::<Vec<_>>());
            let wanted = |(_, ((i, line), share)): &(_, ((usize, u32), f32))| own(*i, *line, 5) < *share;
            met.into_iter().zip(whose.into_iter().zip(share)).filter(wanted).map(|(m, ((i, _), _))| (i, m)).collect::<Vec<_>>()
        });
        for (i, (p, n)) in found.into_iter().flatten() {
            if spots[i].is_none() && taken.is_free(p, reach[i]) {
                taken.take(p, reach[i]);
                spots[i] = Some(stand(p, n));
            }
        }
        open.retain(|&i| spots[i].is_none());
        if open.is_empty() {
            break;
        }
    }
    spots
}

/// Twice the area of triangle `t`.
fn twice_area(m: &Mesh, xf: &Xf, t: usize) -> f32 {
    let [a, b, c] = m.tri[t].map(|i| xf.point(m.p[i as usize]));
    (b - a).cross(c - a).len()
}

/// `n` places along the spiral plants grow by, around the vertical axis: twice
/// as many on the same surface where `keep` is twice as much, and none where it
/// is 0. No plant grows by the ruler, so each is a little off.
pub fn spiral(base: &Solid, n: usize, keep: impl Fn(V3) -> f32, rnd: &mut impl FnMut() -> f32) -> Vec<Option<Xf>> {
    const RINGS: usize = 200;
    const AROUND: usize = 6;
    let (c, size) = (base.bounds.center(), base.bounds.size());
    let far = size.len();
    let from = |y: f32, a: f32| {
        let d = v3(a.cos(), 0.0, a.sin());
        base.touch(v3(c.x, y, c.z) + d * far, -d)
    };
    let height = |k: f32| base.bounds.lo.y + size.y * k / RINGS as f32;
    // Radius of the outline at each height, and how many are wanted there.
    let ring = |k: usize| {
        let there = (0..AROUND).filter_map(|a| from(height(k as f32 + 0.5), TAU * a as f32 / AROUND as f32));
        let sum = there.fold((0.0, 0.0), |s, (p, _)| (s.0 + (p.x - c.x).hypot(p.z - c.z), s.1 + keep(p).max(0.0)));
        (sum.0 / AROUND as f32, sum.1 / AROUND as f32)
    };
    let outline: Vec<(f32, f32)> = (0..RINGS).map(ring).collect();
    let radius = |k: isize| usize::try_from(k).ok().and_then(|k| outline.get(k)).map_or(0.0, |r| r.0);
    // As much surface, weighed so, lies between any two.
    let mut sum = vec![0.0];
    for (k, (r, wanted)) in outline.iter().enumerate() {
        let k = k as isize;
        let slant = (size.y / RINGS as f32).hypot((radius(k + 1) - radius(k - 1)) * 0.5);
        sum.push(sum[k as usize] + r * slant * wanted);
    }
    let each = sum[RINGS] / n as f32;
    (0..n)
        .map(|i| {
            let want = (i as f32 + 0.5) * each;
            let k = sum.partition_point(|&a| a < want).clamp(1, RINGS) - 1;
            let part = (want - sum[k]) / (sum[k + 1] - sum[k]).max(1e-9);
            // The distance to the next on all sides, if they were evenly spread.
            let (r, wanted) = outline[k];
            let apart = (TAU * each / wanted.max(1e-6)).sqrt();
            let mut off = |most: f32| LOOSE * apart * (2.0 * rnd() - 1.0) / most.max(apart);
            let (up, side) = (off(size.y), off(r));
            let (p, n) = from(height(k as f32 + part) + up * size.y, TAU * (i as f32 * GOLDEN).fract() + side)?;
            (keep(p) > 0.0).then(|| stand(p, n))
        })
        .collect()
}

/// Point and normal inside triangle `t`.
pub fn surface_at(m: &Mesh, xf: &Xf, t: usize, u: f32, v: f32) -> (V3, V3) {
    let [a, b, c] = m.tri[t].map(|i| i as usize);
    let mix = |q: &[V3]| q[a] * (1.0 - u - v) + q[b] * u + q[c] * v;
    (xf.point(mix(&m.p)), xf.inverse().normal_by_inverse(mix(&m.n)).norm())
}

/// The shape with all dents pressed in to within `leeway`, seen in the space
/// `xf` leads to.
pub fn dented(shape: &Shape, xf: &Xf, dents: &[Dent], leeway: f32) -> Arc<Shape> {
    let cell = dents.iter().fold(1e-3f32, |m, d| m.max(d.radius));
    let key = |p: V3| [p.x, p.y, p.z].map(|c| (c / cell).floor() as i32);
    let mut near: HashMap<[i32; 3], Vec<&Dent>> = HashMap::new();
    for d in dents {
        near.entry(key(d.p)).or_default().push(d);
    }
    let depth = |p: V3| -> f32 {
        let c = key(p);
        let around = (0..27).map(|i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]);
        let one = |d: &&Dent| {
            let k = (1.0 - (d.p - p).len2() / (d.radius * d.radius)).max(0.0);
            d.depth * k * k
        };
        around.filter_map(|c| near.get(&c)).flatten().map(one).fold(0.0, f32::max)
    };
    let mut m = shape.mesh.clone();
    let scale = xf.mean_scale().max(1e-6);
    m.displace(leeway / scale, |s| s.p.iter().map(|&p| -depth(xf.point(p)) / scale).collect());
    Arc::new(Shape::new(m).roughly(shape.is_rough()))
}
