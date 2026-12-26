//! Copies set into a surface on all sides: seeds in a berry, sesame on a
//! bun, drops on a cold glass, studs in leather.

use crate::group::Solid;
use em_base::{v3, Xf, V3};
use em_geo::{Mesh, Shape};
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

/// Pose of something at `p` that stands along `n` with its front downhill.
fn stand(p: V3, n: V3) -> Xf {
    let down = -V3::Y + n * n.y;
    let z = if down.len2() > 1e-6 { down.norm() } else { n.basis().0 };
    Xf { x: n.cross(z), y: n, z, o: p }
}

/// `n` places spread evenly over `base`, no closer than the copies' radii
/// allow. `keep` is the share of places wanted at a point.
pub fn strewn(base: &Solid, reach: &[f32], keep: impl Fn(V3) -> f32, rnd: &mut impl FnMut() -> f32) -> Vec<Option<Xf>> {
    // Triangles are picked by area through a running sum.
    let mut sum = 0.0;
    let mut table: Vec<(f32, usize, usize)> = vec![];
    for (k, piece) in base.group.pieces.iter().enumerate().filter(|p| !p.1.slight) {
        let m = &piece.shape.mesh;
        for t in 0..m.tri.len() {
            let [a, b, c] = m.tri[t].map(|i| piece.xf.point(m.p[i as usize]));
            sum += (b - a).cross(c - a).len();
            table.push((sum, k, t));
        }
    }
    let cell = reach.iter().fold(1e-3f32, |m, r| m.max(2.0 * r));
    let key = |p: V3| [p.x, p.y, p.z].map(|c| (c / cell).floor() as i32);
    let mut near: HashMap<[i32; 3], Vec<(V3, f32)>> = HashMap::new();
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
            let c = key(p);
            let around = (0..27).map(|i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]);
            let free = around.filter_map(|c| near.get(&c)).flatten().all(|(q, s)| (*q - p).len() > (r + s) * 0.9);
            if rnd() < keep(p) && free {
                near.entry(c).or_default().push((p, r));
                return Some(stand(p, n));
            }
        }
        None
    };
    reach.iter().map(|&r| place(r)).collect()
}

/// `n` places along the spiral plants grow by, around the vertical axis.
pub fn spiral(base: &Solid, n: usize, keep: impl Fn(V3) -> f32) -> Vec<Option<Xf>> {
    const RINGS: usize = 200;
    let (c, size) = (base.bounds.center(), base.bounds.size());
    let far = size.len();
    let from = |y: f32, a: f32| {
        let d = v3(a.cos(), 0.0, a.sin());
        base.touch(v3(c.x, y, c.z) + d * far, -d)
    };
    // Equal areas lie between places: sum the outline's surface bottom up.
    let height = |k: usize| base.bounds.lo.y + size.y * (k as f32 + 0.5) / RINGS as f32;
    let radius: Vec<f32> = (0..RINGS)
        .map(|k| {
            let r = |a: usize| from(height(k), TAU * a as f32 / 6.0).map_or(0.0, |(p, _)| (p.x - c.x).hypot(p.z - c.z));
            (0..6).map(r).sum::<f32>() / 6.0
        })
        .collect();
    let mut area = vec![0.0];
    for k in 0..RINGS {
        let r = |k: isize| if (0..RINGS as isize).contains(&k) { radius[k as usize] } else { 0.0 };
        let k = k as isize;
        let slant = (size.y / RINGS as f32).hypot((r(k + 1) - r(k - 1)) * 0.5);
        area.push(area[k as usize] + radius[k as usize] * slant);
    }
    (0..n)
        .map(|i| {
            let want = area[RINGS] * (i as f32 + 0.5) / n as f32;
            let k = area.partition_point(|&a| a < want).clamp(1, RINGS) - 1;
            let part = (want - area[k]) / (area[k + 1] - area[k]).max(1e-9);
            let y = base.bounds.lo.y + size.y * (k as f32 + part) / RINGS as f32;
            let (p, n) = from(y, TAU * (i as f32 * GOLDEN).fract())?;
            (keep(p) > 0.5).then(|| stand(p, n))
        })
        .collect()
}

/// Point and normal inside triangle `t`.
pub fn surface_at(m: &Mesh, xf: &Xf, t: usize, u: f32, v: f32) -> (V3, V3) {
    let [a, b, c] = m.tri[t].map(|i| i as usize);
    let mix = |q: &[V3]| q[a] * (1.0 - u - v) + q[b] * u + q[c] * v;
    (xf.point(mix(&m.p)), xf.inverse().normal_by_inverse(mix(&m.n)).norm())
}

/// The shape with all dents pressed in, seen in the space `xf` leads to.
pub fn dented(shape: &Shape, xf: &Xf, dents: &[Dent]) -> Arc<Shape> {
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
    m.displace(|s| s.p.iter().map(|&p| -depth(xf.point(p)) / scale).collect());
    Arc::new(Shape::new(m))
}
