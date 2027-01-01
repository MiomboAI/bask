//! The inside of something that can hold a liquid, and the body of liquid
//! that stands in it.

use em_base::{v3, Xf, V3};
use em_geo::Mesh;
use std::f32::consts::TAU;

/// An inner wall by its distance from an upright axis, for levels that crowd
/// towards the floor, where it curves most.
#[derive(Clone, Debug)]
pub struct Vessel {
    /// Where the axis meets the floor.
    pub foot: V3,
    /// Highest level that is walled in all around, over the floor.
    pub deep: f32,
    /// Greatest distance from the axis to the wall.
    pub reach: f32,
    wall: Vec<[f32; SIDES]>,
    /// Liquid that fits under each level.
    holds: Vec<f32>,
}

const SIDES: usize = 128;
const ROWS: usize = 40;
/// Surfaces looked at from the top down, and how far below one to look on.
const SURFACES: usize = 8;
const SKIN: f32 = 1e-3;

/// A drawn body reaches this far into the wall: overlapping bodies are told
/// apart by rank, a gap would show as a silvery film.
const BITE: f32 = 0.03;
/// Height and width of the edge that climbs the wall.
const CLIMB: (f32, f32) = (0.11, 0.16);
/// Share of a wave that this edge goes along with.
const GIVES: f32 = 0.15;

fn level(k: usize) -> f32 {
    (k as f32 / ROWS as f32).powi(2).max(2e-4)
}

/// The surface climbs the wall within so many cm of it.
const RIM: f32 = 0.25;

fn narrowest(edge: &[f32]) -> f32 {
    edge.iter().copied().fold(f32::INFINITY, f32::min).max(0.1)
}

impl Vessel {
    /// The vessel around the upright line through `axis`, if there is one: its
    /// floor is what a drop falls on. `cast` gives the distance from a point
    /// along a direction to a surface; `axis` lies above everything.
    pub fn find(axis: V3, cast: impl Fn(V3, V3) -> Option<f32>) -> Option<Vessel> {
        let room = cast(axis, -V3::Y)?;
        Self::over(axis - V3::Y * room, room, &cast)
    }

    /// The same for one that is filled already: also looks under lids, whose
    /// rims make shallow vessels too, and takes what holds most. `touch` gives
    /// the surface point along a direction and the normal there.
    pub fn filled(axis: V3, touch: impl Fn(V3, V3) -> Option<(V3, V3)>) -> Option<Vessel> {
        let cast = |o: V3, d: V3| touch(o, d).map(|(p, _)| (p - o).len());
        let mut best: Option<Vessel> = None;
        let mut from = axis;
        for _ in 0..SURFACES {
            let Some((foot, n)) = touch(from, -V3::Y) else { break };
            let floor = if n.y > 0.0 { Self::over(foot, from.y - foot.y, &cast) } else { None };
            if floor.as_ref().map(Vessel::whole) > best.as_ref().map(Vessel::whole) {
                best = floor;
            }
            from = foot - V3::Y * SKIN;
        }
        best
    }

    /// Everything that sets it apart from others.
    pub fn numbers(&self) -> impl Iterator<Item = f32> + '_ {
        [self.foot.x, self.foot.y, self.foot.z, self.deep].into_iter().chain(self.wall.iter().flatten().copied())
    }

    /// The vessel over a floor with so much room above it.
    fn over(foot: V3, room: f32, cast: &impl Fn(V3, V3) -> Option<f32>) -> Option<Vessel> {
        let wall = |y: f32, a: f32| cast(v3(foot.x, foot.y + y, foot.z), v3(a.cos(), 0.0, a.sin()));
        let closed = |y: f32| (0..24).all(|i| wall(y, TAU * i as f32 / 24.0).is_some());
        let (mut lo, mut hi) = (1e-3 * room, room);
        if !closed(lo) {
            return None;
        }
        for _ in 0..24 {
            let mid = (lo + hi) * 0.5;
            if closed(mid) { lo = mid } else { hi = mid }
        }
        let row = |k: usize| std::array::from_fn(|i| {
            let y = lo * level(k).min(0.999);
            wall(y, TAU * i as f32 / SIDES as f32).unwrap_or(0.0)
        });
        Some(Vessel::new(foot, lo, (0..=ROWS).map(row).collect()))
    }

    fn new(foot: V3, deep: f32, wall: Vec<[f32; SIDES]>) -> Vessel {
        let area = |k: usize| 0.5 * TAU / SIDES as f32 * wall[k].iter().map(|r| r * r).sum::<f32>();
        let mut holds = vec![0.0; ROWS + 1];
        for k in 1..=ROWS {
            holds[k] = holds[k - 1] + 0.5 * (area(k) + area(k - 1)) * deep * (level(k) - level(k - 1));
        }
        let reach = wall.iter().flatten().copied().fold(0.0, f32::max);
        Vessel { foot, deep, reach, wall, holds }
    }

    /// The same vessel standing elsewhere, turned or of another size.
    pub fn placed(&self, xf: &Xf) -> Vessel {
        let k = xf.mean_scale();
        let turn = xf.x.z.atan2(xf.x.x) / TAU * SIDES as f32;
        let from = |i: usize| (i as f32 - turn).rem_euclid(SIDES as f32);
        let row = |r: &[f32; SIDES]| std::array::from_fn(|i| k * around(r, from(i)));
        Vessel::new(xf.point(self.foot), k * self.deep, self.wall.iter().map(row).collect())
    }

    /// Distance from the axis to the wall at a height over the floor, in the
    /// direction of angle `a`.
    pub fn wall(&self, y: f32, a: f32) -> f32 {
        let (k, f) = self.row(y);
        let i = (a / TAU).rem_euclid(1.0) * SIDES as f32;
        let (p, q) = (around(&self.wall[k], i), around(&self.wall[k + 1], i));
        p + (q - p) * f
    }

    /// How far it is from a place inside to the wall at height `y` over the
    /// floor, in the level direction `way`.
    pub fn room(&self, y: f32, from: (f32, f32), way: (f32, f32)) -> f32 {
        let mut far = 0.0;
        for _ in 0..24 {
            let d = self.shore(y, from.0 + way.0 * far, from.1 + way.1 * far).0;
            if d < 0.01 {
                break;
            }
            far += d;
        }
        far
    }

    /// Distance of a place to the wall at a height over the floor, negative
    /// beyond it, and the way from there to the inside.
    pub fn shore(&self, y: f32, x: f32, z: f32) -> (f32, (f32, f32)) {
        let (x, z) = (x - self.foot.x, z - self.foot.z);
        let (d, a) = (x.hypot(z).max(1e-6), z.atan2(x));
        let step = TAU / SIDES as f32;
        let r = self.wall(y, a);
        // The wall need not be square to the way from the axis.
        let lean = (self.wall(y, a + step) - self.wall(y, a - step)) / (2.0 * step * r.max(1e-3));
        let k = 1.0 / (1.0 + lean * lean).sqrt();
        let (c, s) = (x / d, z / d);
        ((r - d) * k, ((-c - s * lean) * k, (-s + c * lean) * k))
    }

    /// Row below a height, and the way to the next.
    fn row(&self, y: f32) -> (usize, f32) {
        let x = (y / self.deep).clamp(0.0, 1.0).sqrt() * ROWS as f32;
        let k = (x as usize).min(ROWS - 1);
        let (lo, hi) = (level(k), level(k + 1));
        (k, (((y / self.deep).clamp(0.0, 1.0) - lo) / (hi - lo)).clamp(0.0, 1.0))
    }

    /// Liquid it holds when full.
    pub fn whole(&self) -> f32 {
        self.holds[ROWS]
    }

    /// Liquid that stands at height `y` over the floor.
    pub fn volume(&self, y: f32) -> f32 {
        let (k, f) = self.row(y);
        self.holds[k] + (self.holds[k + 1] - self.holds[k]) * f
    }

    /// Height over the floor at which `volume` stands.
    pub fn level(&self, volume: f32) -> f32 {
        let k = self.holds.partition_point(|&h| h <= volume).clamp(1, ROWS);
        let (a, b) = (self.holds[k - 1], self.holds[k]);
        let f = ((volume - a) / (b - a).max(1e-9)).clamp(0.0, 1.0);
        self.deep * (level(k - 1) + (level(k) - level(k - 1)) * f)
    }

    /// Distance from the axis to the wall all around, at height `y`.
    fn edge(&self, y: f32) -> Vec<f32> {
        (0..2 * SIDES).map(|i| self.wall(y, TAU * i as f32 / (2 * SIDES) as f32)).collect()
    }

    /// Rings no more than `fine` apart that cover a surface at height `y`.
    pub fn rings(&self, y: f32, fine: f32) -> usize {
        ((narrowest(&self.edge(y)) - RIM) / fine).ceil().max(4.0) as usize
    }

    /// Body of liquid at height `y` over the floor. `swell` gives for a place
    /// how far the surface is above that, and its slopes; so many `rings`
    /// follow it. The same number of them makes the same faces.
    pub fn body(&self, y: f32, rings: usize, swell: impl Fn(f32, f32) -> (f32, f32, f32)) -> Mesh {
        let edge = self.edge(y);
        let sides = edge.len();
        let way = |i: usize| {
            let a = TAU * i as f32 / sides as f32;
            (a.cos(), a.sin())
        };
        let at = |r: f32, i: usize, up: f32| self.foot + v3(r * way(i).0, up, r * way(i).1);
        // The edge clings to the wall. Waves lift it by little, and no more than
        // to the brim, and the surface bends over a short way to meet it.
        let brim = (0.98 * self.deep - y).max(0.0);
        let shore: Vec<(f32, f32)> = (0..sides).map(|i| {
            let p = at(edge[i], i, y);
            let high = y + (GIVES * swell(p.x, p.z).0).clamp(-0.9 * y, brim);
            (high, self.wall(high, TAU * i as f32 / sides as f32))
        }).collect();
        let mut rows: Vec<Vec<(V3, V3)>> = vec![];
        for k in 0..=ROWS {
            let row = (0..sides).map(|i| {
                let up = shore[i].0 * level(k);
                let r = self.wall(up, TAU * i as f32 / sides as f32) + BITE;
                (at(r, i, if k == 0 { -0.5 * BITE } else { up }), V3::ZERO)
            });
            rows.push(row.collect());
        }
        let below = rows.len();
        // From the wall inwards: rings follow it first, then close in evenly.
        let narrow = narrowest(&edge);
        let mut inset = vec![0.0, 0.03, 0.07, 0.12, 0.18, RIM];
        inset.extend((1..rings).map(|k| RIM + (narrow - RIM) * k as f32 / rings as f32));
        for d in inset {
            let ring = (0..sides).map(|i| {
                let r = shore[i].1 * (1.0 - (d / narrow).min(0.998));
                let far = shore[i].1 - r;
                let p = at(r, i, y);
                let (h, dx, dz) = swell(p.x, p.z);
                let h = h.min(brim + 2.0 * far);
                let near = (-far / CLIMB.1).exp();
                let free = 1.0 - (1.0 - GIVES) * near;
                let out = (CLIMB.0 - h * (1.0 - GIVES)) * near / CLIMB.1;
                let n = v3(-dx * free - out * way(i).0, 1.0, -dz * free - out * way(i).1);
                (p + V3::Y * (h * free + CLIMB.0 * near), n.norm())
            });
            rows.push(ring.collect());
        }
        let mut m = Mesh::default();
        let (h, dx, dz) = swell(self.foot.x, self.foot.z);
        let floor = m.push(self.foot - V3::Y * (0.5 * BITE), -V3::Y, [self.foot.x, self.foot.z]);
        let top = m.push(self.foot + V3::Y * (y + h), v3(-dx, 1.0, -dz).norm(), [self.foot.x, self.foot.z]);
        for (p, n) in rows.iter().flatten() {
            m.push(*p, *n, [p.x, p.z]);
        }
        let id = |k: usize, i: usize| 2 + (k * sides + i % sides) as u32;
        for i in 0..sides {
            m.tri.push([floor, id(0, i), id(0, i + 1)]);
            for k in 0..rows.len() - 1 {
                m.quad(id(k, i), id(k + 1, i), id(k + 1, i + 1), id(k, i + 1));
            }
            m.tri.push([top, id(rows.len() - 1, i + 1), id(rows.len() - 1, i)]);
        }
        // Below the surface the wall gives the normals.
        for i in 0..sides {
            for k in 0..below {
                let p = |k: usize, i: usize| rows[k][i % sides].0;
                let up = p((k + 1).min(below - 1), i) - p(k.saturating_sub(1), i);
                let round = p(k, i + 1) - p(k, i + sides - 1);
                let n = up.cross(round);
                m.n[id(k, i) as usize] = if k == 0 { -V3::Y } else { n.norm() };
            }
        }
        m
    }
}

/// Value of a closed row of numbers at a place between two of them.
fn around(r: &[f32; SIDES], x: f32) -> f32 {
    let i = x as usize;
    let (a, b) = (r[i % SIDES], r[(i + 1) % SIDES]);
    a + (b - a) * (x - i as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bowl: half a sphere of radius 5 with its lowest point at (1, 2, 3).
    fn bowl() -> Vessel {
        let c = v3(1.0, 7.0, 3.0);
        let cast = |o: V3, d: V3| {
            let q = o - c;
            let (b, k) = (q.dot(d), q.len2() - 25.0);
            let t = -b + (b * b - k).max(0.0).sqrt();
            (o + d * t).y.le(&(7.0 + 1e-3)).then_some(t)
        };
        Vessel::find(v3(1.0, 9.0, 3.0), cast).unwrap()
    }

    #[test]
    fn a_bowl_holds_what_a_bowl_holds() {
        let v = bowl();
        assert!((v.foot - v3(1.0, 2.0, 3.0)).len() < 1e-3 && (v.deep - 5.0).abs() < 0.01, "{:?} {}", v.foot, v.deep);
        for y in [0.5, 2.0, 4.5] {
            let cap = std::f32::consts::PI * y * y * (5.0 - y / 3.0);
            assert!((v.volume(y) / cap - 1.0).abs() < 0.02, "{} for {cap}", v.volume(y));
            assert!((v.level(v.volume(y)) - y).abs() < 1e-3);
        }
        let (d, way) = v.shore(3.0, 1.0 + 2.0, 3.0);
        assert!((d - (21.0f32.sqrt() - 2.0)).abs() < 0.01 && way.0 < -0.99);
        assert!(v.shore(3.0, 1.0, 3.0 + 6.0).0 < -1.0);
    }

    /// A jar 10 deep and 4 wide under a lid that is a mere sheet, with a rim
    /// of 1 mm.
    #[test]
    fn what_fills_a_jar_is_under_its_lid_and_what_falls_lands_on_it() {
        let flat = [(-0.3, -1.0), (0.0, 1.0), (10.2, 1.0)];
        let touch = |o: V3, d: V3| {
            if d.y < 0.0 {
                let (y, up) = flat.into_iter().rev().find(|f| f.0 < o.y)?;
                return Some((v3(o.x, y, o.z), V3::Y * up));
            }
            (o.y < 10.3).then_some((o + d * 4.0, -d))
        };
        let axis = v3(0.0, 12.0, 0.0);
        let lid = Vessel::find(axis, |o, d| touch(o, d).map(|(p, _)| (p - o).len())).unwrap();
        let jar = Vessel::filled(axis, touch).unwrap();
        assert!((lid.foot.y - 10.2).abs() < 1e-3 && (lid.deep - 0.1).abs() < 0.01, "{:?} {}", lid.foot, lid.deep);
        assert!(jar.foot.y.abs() < 1e-3 && (jar.deep - 10.2).abs() < 0.01, "{:?} {}", jar.foot, jar.deep);
    }

    #[test]
    fn the_body_is_closed_and_faces_out() {
        let v = bowl().placed(&Xf { x: V3::Z * 2.0, y: V3::Y * 2.0, z: -V3::X * 2.0, o: V3::ZERO });
        let m = v.body(4.0, v.rings(4.0, 0.1), |x, _| (0.05 * x.sin(), 0.05 * x.cos(), 0.0));
        let mut edges = std::collections::HashMap::new();
        for t in &m.tri {
            (0..3).for_each(|k| *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1);
        }
        assert!(edges.iter().all(|(e, n)| *n == 1 && edges.contains_key(&(e.1, e.0))));
        let mut volume = 0.0;
        for t in 0..m.tri.len() {
            let c = m.corners(t, 0.0).map(|p| p - v.foot);
            volume += c[0].dot(c[1].cross(c[2])) / 6.0;
            let n = m.tri[t].map(|i| m.n[i as usize]);
            // The rim of the surface hides in the wall.
            let hidden = c.iter().all(|p| p.x.hypot(p.z) > v.wall(p.y - CLIMB.0, p.z.atan2(p.x)) - 1e-3);
            assert!(hidden || (n[0] + n[1] + n[2]).dot(m.face_normal(t, 0.0)) > -1e-6);
        }
        // Meniscus and bite add a little.
        assert!(volume / v.volume(4.0) > 1.0 && volume / v.volume(4.0) < 1.05, "{volume} for {}", v.volume(4.0));
    }
}
