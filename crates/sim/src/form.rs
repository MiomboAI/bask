//! What a rigid body needs to know about its shape: how mass is spread, the
//! points it can touch things with, and the distance to its surface.

use crate::grid::Grid;
use crate::sdf::distance;
use em_base::{Aabb, Xf, V3};
use em_geo::Mesh;
use std::collections::HashMap;

pub struct Form {
    /// Centre of mass in the mesh's own coordinates. Everything below is
    /// relative to it.
    pub center: V3,
    pub volume: f32,
    /// Inertia and its inverse for a body of unit mass.
    pub inertia: Xf,
    pub inverse: Xf,
    /// Distance from the centre to the farthest point, and its smallest side.
    pub radius: f32,
    pub thin: f32,
    /// Typical distance between neighbouring `points`.
    pub spacing: f32,
    pub points: Vec<V3>,
    pub skin: Grid,
    /// Points inside, each in the middle of a cube of side `grain`.
    pub grains: Vec<V3>,
    pub grain: f32,
}

/// Touching points along the longest side of a body, and grains inside it.
const FINENESS: f32 = 7.0;
const GRAINS: f32 = 200.0;

impl Form {
    pub fn new(mesh: &Mesh) -> Form {
        let b = mesh.bounds();
        let (volume, center, inertia) = mass(mesh);
        let to = Xf::translate(-center);
        let radius = mesh.p.iter().map(|&p| (p - center).len()).fold(0.0, f32::max);
        let spacing = b.size().max_comp() / FINENESS;
        let points = touching(mesh, spacing).into_iter().map(|p| to.point(p)).collect();
        // Flat things need a lattice that resolves their thickness.
        let s = b.size();
        let h = (s.max_comp() / 30.0).min(s.x.min(s.y).min(s.z) / 4.0).max(s.max_comp() / 90.0);
        let room = V3::splat(3.0 * h);
        let region = Aabb::new(b.lo - center - room, b.hi - center + room);
        let skin = distance(&[(mesh, to)], region, h, radius * 0.5);
        let grain = (volume / GRAINS).cbrt();
        let grains = within(&skin, Aabb::new(b.lo - center, b.hi - center), grain);
        // What is thinner than its grains is known by its surface alone.
        let grains = if grains.len() as f32 > 0.5 * GRAINS { grains } else { Vec::clone(&points) };
        let thin = s.x.min(s.y).min(s.z);
        Form { center, volume, inertia, inverse: inertia.inverse(), radius, thin, spacing, points, skin, grains, grain }
    }

    /// Radius of the circle it rolls on where it touches something with the
    /// point `p` of its surface: about nothing on an edge, over which it can
    /// only tip, and nothing on a flat side, on which it can only slide.
    pub fn rolls(&self, p: V3) -> f32 {
        let facing = |p: V3| self.skin.smooth(p).1.norm();
        let (n, step) = (facing(p), 0.5 * self.spacing);
        let (u, v) = n.basis();
        let turns = [u, v, -u, -v].map(|d| (facing(p + d * step) - n).len()).into_iter().fold(1e-6, f32::max);
        let round = step / turns;
        round / (1.0 + (round / (2.0 * self.radius)).powi(4))
    }

    /// How well it rolls all in all: 1 for a ball, next to nothing for a brick.
    pub fn roundness(&self) -> f32 {
        let all: f32 = self.points.iter().map(|&p| self.rolls(p)).sum();
        (all / (self.points.len() as f32 * self.radius)).min(1.0)
    }
}

/// Middles of the cubes of side `cell` that make up the inside of a body
/// that fills the box `b`.
fn within(skin: &Grid, b: Aabb, cell: f32) -> Vec<V3> {
    let n = b.size().map(|s| (s / cell).ceil());
    let corner = b.center() - (n - V3::splat(1.0)) * (0.5 * cell);
    let (nx, ny, nz) = (n.x as usize, n.y as usize, n.z as usize);
    let all = (0..nx * ny * nz).map(|i| corner + V3::new((i % nx) as f32, (i / nx % ny) as f32, (i / nx / ny) as f32) * cell);
    all.filter(|&p| skin.sample(p).0 < 0.0).collect()
}

/// Volume, centre of mass and inertia per unit mass of a closed mesh, summed
/// over the tetrahedra between its triangles and the origin.
fn mass(m: &Mesh) -> (f32, V3, Xf) {
    let b = m.bounds();
    let o = b.center();
    let outer = |a: V3, b: V3| [a.x * b.x, a.y * b.y, a.z * b.z, a.x * b.y, a.y * b.z, a.z * b.x];
    let (mut vol, mut com, mut cov) = (0.0f64, [0.0f64; 3], [0.0f64; 6]);
    for t in 0..m.tri.len() {
        let [a, b, c] = m.corners(t, 0.0).map(|p| p - o);
        let det = a.dot(b.cross(c)) as f64;
        let sum = a + b + c;
        vol += det / 6.0;
        (0..3).for_each(|k| com[k] += det / 24.0 * sum[k] as f64);
        for v in [sum, a, b, c] {
            outer(v, v).iter().zip(&mut cov).for_each(|(x, s)| *s += det / 120.0 * *x as f64);
        }
    }
    let s = b.size();
    if vol < 1e-3 * (s.x * s.y * s.z) as f64 {
        // Not a closed body: as good as its bounding box.
        let d = |a: f32, b: f32| ((a * a + b * b) / 12.0).max(1e-9);
        let i = Xf::scale(V3::new(d(s.y, s.z), d(s.x, s.z), d(s.x, s.y)));
        return ((s.x * s.y * s.z).max(1e-6), o, i);
    }
    let com = com.map(|c| c / vol);
    let c: Vec<f64> = cov.iter().map(|c| c / vol).collect();
    let (xx, yy, zz) = (c[0] - com[0] * com[0], c[1] - com[1] * com[1], c[2] - com[2] * com[2]);
    let (xy, yz, zx) = (c[3] - com[0] * com[1], c[4] - com[1] * com[2], c[5] - com[2] * com[0]);
    let v = |a: f64, b: f64, c: f64| V3::new(a as f32, b as f32, c as f32);
    let inertia = Xf { x: v(yy + zz, -xy, -zx), y: v(-xy, xx + zz, -yz), z: v(-zx, -yz, xx + yy), o: V3::ZERO };
    (vol as f32, o + v(com[0], com[1], com[2]), inertia)
}

/// Points spread evenly over the surface, one for every cube of side `cell`
/// and each of the six directions its surface may face. The one that sticks
/// out most that way wins, then the one farthest out: flat sides keep their
/// full width and corners are always among them.
fn touching(m: &Mesh, cell: f32) -> Vec<V3> {
    let c = m.bounds().center();
    let mut best: HashMap<[i32; 4], (f32, V3)> = HashMap::new();
    for t in 0..m.tri.len() {
        let [a, b, d] = m.corners(t, 0.0);
        let n = (b - a).cross(d - a).norm();
        let axis = (0..3).max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs())).unwrap_or(0);
        let way = if n[axis] < 0.0 { -1.0 } else { 1.0 };
        let longest = (b - a).len().max((d - b).len()).max((a - d).len());
        let k = (longest / cell).ceil().clamp(1.0, 200.0) as usize;
        for i in 0..=k {
            for j in 0..=k - i {
                let p = a + (b - a) * (i as f32 / k as f32) + (d - a) * (j as f32 / k as f32);
                let q = p - c;
                let at = [q.x, q.y, q.z].map(|v| (v / cell).round() as i32);
                let key = [at[0], at[1], at[2], axis as i32 * 2 + (way > 0.0) as i32];
                let score = 4.0 * way * q[axis] + q.len();
                let e = best.entry(key).or_insert((score, p));
                if score > e.0 {
                    *e = (score, p);
                }
            }
        }
    }
    // Hash maps have no order of their own; results must.
    let mut out: Vec<([i32; 4], V3)> = best.into_iter().map(|(k, e)| (k, e.1)).collect();
    out.sort_unstable_by_key(|e| e.0);
    out.dedup_by(|a, b| a.1 == b.1);
    out.into_iter().map(|e| e.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::shapes;

    #[test]
    fn a_ball_rolls_and_a_box_does_not() {
        let ball = Form::new(&shapes::sphere(2.0, 48));
        for way in [V3::Y, v3(0.6, -0.8, 0.0), v3(0.48, 0.6, 0.64)] {
            let r = ball.rolls(way * 2.0);
            assert!((r / 2.0 - 0.94).abs() < 0.12, "{r}");
        }
        let block = Form::new(&shapes::rounded_box(v3(0.8, 4.8, 2.4), 0.04, 2));
        for p in [v3(0.4, 0.3, 0.2), v3(0.4, -2.4, 0.0), v3(0.38, -2.39, 0.3)] {
            assert!(block.rolls(p) < 0.2 * block.radius, "{} at {p:?}", block.rolls(p));
        }
    }

    #[test]
    fn a_box_has_the_mass_of_a_box() {
        let mut m = shapes::rounded_box(v3(4.0, 2.0, 1.0), 0.0, 1);
        m.transform(&Xf::translate(v3(3.0, 0.0, -1.0)));
        let f = Form::new(&m);
        assert!((f.volume - 8.0).abs() < 1e-3);
        assert!((f.center - v3(3.0, 1.0, -1.0)).len() < 1e-4);
        assert!((f.inertia.x.x - (4.0 + 1.0) / 12.0).abs() < 1e-3);
        assert!((f.inertia.y.y - (16.0 + 1.0) / 12.0).abs() < 1e-3);
        assert!(f.inertia.x.y.abs() < 1e-4);
        // All eight corners can touch.
        let corner = |p: &&V3| (p.map(f32::abs) - v3(2.0, 1.0, 0.5)).len() < 1e-4;
        let corners: std::collections::HashSet<_> = f.points.iter().filter(corner).map(|p| p.map(|c| c.signum()).to_array().map(f32::to_bits)).collect();
        assert_eq!(corners.len(), 8);
        let (d, n) = f.skin.sample(v3(0.0, 0.0, 0.45));
        assert!((d + 0.05).abs() < 0.02 && n.z > 0.8, "{d} {n:?}");
        // The grains fill it.
        assert!((f.grains.len() as f32 * f.grain.powi(3) / 8.0 - 1.0).abs() < 0.3, "{} grains", f.grains.len());
        assert!((f.grains.iter().fold(V3::ZERO, |s, &g| s + g) / f.grains.len() as f32).len() < 0.05);
    }
}
