//! Beads of water, as they lie on things, cling to them and hang from them.
//!
//! A bead is held at its foot, a closed line on what it sits on. Otherwise it
//! takes the shape that costs least: a surface as small as its water allows,
//! and its weight as low as it can get. Small ones are all but round. Those of
//! some millimetres sag, and on a slope they lean downhill and trail a thin end
//! behind them.
//!
//! Its surface is a net from the top down to the foot. It begins as a rounded
//! hump over the foot, and every place on that may go in or out, straight across
//! the hump: how far is all that has to be found. A coarse net soon has the
//! shape as a whole, finer ones add what is small.

use crate::Mesh;
use em_base::hash::Rng;
use em_base::{v3, V3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Weight of water against the pull of its surface, 1/cm^2.
const WEIGHT: f32 = 13.5;
/// Rounds on every net, at most.
const ROUNDS: usize = 600;
/// How much further each step goes than would do if all others stayed.
const BOLD: f32 = 1.5;
/// How much the pressure in one that is too large gives way, relative to what
/// would just keep a ball from growing on.
const FIRM: f32 = 6.0;
/// Places around and rings of the first net.
const COARSE: [usize; 2] = [12, 6];
/// How the width of a foot goes with its length towards the end of a tail: at
/// 0.5 it would be a wedge.
const WEDGE: f32 = 0.33;
/// A place goes no further in one round than this share of the way to the next.
const FAR: f32 = 0.5;
/// Step in a round, relative to the size of the bead, after which it is at
/// rest, and one that tells after all rounds that it will never be.
const REST: f32 = 1e-4;
const RUNS: f32 = 2e-3;

/// Places at which the line of a foot is known.
const TURNS: usize = 192;

/// What a bead is like.
#[derive(Clone, Debug, Default)]
pub struct Bead {
    /// Length of its foot along x, and its width along z.
    pub foot: [f32; 2],
    /// How high it would be if it weighed nothing: so much water it has.
    pub high: f32,
    /// How much what it sits on leans, in degrees: it goes down along x. From
    /// what leans by 180 degrees it hangs.
    pub slope: f32,
    /// How far it goes into what it wets.
    pub deep: f32,
    /// How much its foot narrows uphill, where it has drawn back and left a
    /// tail: from an ellipse at 0 to all but a wedge at 1.
    pub tail: f32,
    /// How far the line of its foot is from the middle in all directions around
    /// it, from downhill on, relative to that ellipse. As far, if it is empty.
    pub line: Vec<f32>,
}

/// The line of a foot that strays from an ellipse by about a share `uneven`,
/// each `seed` in its own way: water stops at every hair and every speck.
pub fn ragged(uneven: f32, seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    // Long bays, and on them shorter ones that are less deep.
    let bays: [(f32, f32); 7] = std::array::from_fn(|k| ((rng.f() - 0.5) * 2.0 / (1.0 + 0.5 * k as f32), TAU * rng.f()));
    around(|a| 1.0 + uneven * bays.iter().enumerate().map(|(k, (deep, at))| deep * ((k + 1) as f32 * a + at).cos()).sum::<f32>())
}

/// A line of a foot, from how far out it is at every angle.
pub fn around(far: impl Fn(f32) -> f32) -> Vec<f32> {
    (0..TURNS).map(|i| far(TAU * i as f32 / TURNS as f32)).collect()
}

impl Bead {
    /// How wide the foot is at an angle around it, relative to an ellipse.
    fn narrows(&self, cos: f32) -> f32 {
        (0.5 + 0.5 * cos).max(0.0).powf(WEDGE * self.tail)
    }

    /// The line of its foot, as `seg` places around it, and how far each has
    /// strayed.
    pub fn line(&self, seg: usize) -> Vec<(V3, f32)> {
        let place = |j: usize| {
            let a = TAU * j as f32 / seg as f32;
            let at = j as f32 / seg as f32 * self.line.len() as f32;
            let known = |k: usize| self.line.get((at as usize + k) % self.line.len().max(1)).map_or(1.0, |v| v.max(0.3));
            let strays = known(0) + (known(1) - known(0)) * at.fract();
            (v3(0.5 * self.foot[0] * a.cos(), 0.0, 0.5 * self.foot[1] * self.narrows(a.cos()) * a.sin()) * strays, strays)
        };
        (0..seg).map(place).collect()
    }

    /// A hump over the foot, ring by ring from the top: across it is round
    /// everywhere, and as high as it is wide there.
    fn hump(&self, seg: usize, rings: usize) -> Vec<V3> {
        let broad = |x: f32| {
            let cos = (2.0 * x / self.foot[0]).clamp(-1.0, 1.0);
            (1.0 - cos * cos).sqrt() * self.narrows(cos)
        };
        let (at, most) = (0..=32).map(|i| self.foot[0] * i as f32 / 64.0).map(|x| (x, broad(x))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0.0, 1.0));
        let mut out = vec![v3(at, self.high, 0.0)];
        let line = self.line(seg);
        for i in 1..=rings {
            let share = (FRAC_PI_2 * i as f32 / rings as f32).sin();
            for (foot, strays) in &line {
                let p = v3(at, 0.0, 0.0) * (1.0 - share) + *foot * share;
                let even = p * (1.0 + (strays - 1.0) * share).recip();
                let round = (broad(even.x) / most).powi(2) - (2.0 * even.z / (self.foot[1] * most)).powi(2);
                let y = if i == rings { 0.0 } else { self.high * round.max(1e-4).sqrt() };
                out.push(v3(p.x, y, p.z));
            }
        }
        out
    }
}

/// The places of a bead, ring by ring from the top.
struct Net {
    seg: usize,
    rings: usize,
    /// Where each begins, on the hump, the way it may go, and how far it is.
    from: Vec<V3>,
    way: Vec<V3>,
    far: Vec<f32>,
}

impl Net {
    fn new(b: &Bead, [seg, rings]: [usize; 2]) -> Net {
        let from = b.hump(seg, rings);
        let mut net = Net { seg, rings, way: vec![V3::ZERO; from.len()], far: vec![0.0; from.len()], from };
        net.way = net.normals();
        net
    }

    /// Straight up from the surface, at every place.
    fn normals(&self) -> Vec<V3> {
        let mut out = vec![V3::ZERO; self.from.len()];
        for t in self.triangles() {
            let [a, b, c] = t.map(|i| self.point(i as usize));
            t.iter().for_each(|i| out[*i as usize] += (b - a).cross(c - a));
        }
        out.iter().map(|n| n.norm()).collect()
    }

    /// The number of a place on a ring; the first is the top alone.
    #[inline(always)]
    fn at(&self, ring: usize, j: usize) -> usize {
        if ring == 0 { 0 } else { 1 + (ring - 1) * self.seg + j % self.seg }
    }

    #[inline(always)]
    fn point(&self, i: usize) -> V3 {
        self.from[i] + self.way[i] * self.far[i]
    }

    /// Those around a place that is not on the foot, against the clock as seen
    /// from outside.
    fn around(&self, ring: usize, j: usize, out: &mut Vec<V3>) {
        out.clear();
        if ring == 0 {
            out.extend((0..self.seg).rev().map(|j| self.point(self.at(1, j))));
            return;
        }
        let (left, right) = (j + self.seg - 1, j + 1);
        // Every square is cut from its upper left to its lower right corner.
        let near = [(ring - 1, left), (ring, left), (ring + 1, j), (ring + 1, right), (ring, right), (ring - 1, j)];
        out.extend(near.iter().map(|(r, j)| self.point(self.at(*r, *j))));
        out.reverse();
        out.dedup();
    }

    fn triangles(&self) -> Vec<[u32; 3]> {
        let mut out = vec![];
        for i in 0..self.rings {
            for j in 0..self.seg {
                let [a, b, c, d] = [(i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j)].map(|(i, j)| self.at(i, j) as u32);
                if i > 0 {
                    out.push([a, b, c]);
                }
                out.push([a, c, d]);
            }
        }
        out
    }

    /// How much water is in it.
    fn water(&self) -> f32 {
        self.triangles().iter().map(|t| t.map(|i| self.point(i as usize))).map(|[a, b, c]| a.dot(b.cross(c))).sum::<f32>() / 6.0
    }

    /// Bring it to rest with as much water as it has to have, under a
    /// `pressure` at the height of the foot that is put right on the way.
    /// Returns how far the last round went.
    fn settle(&mut self, water: f32, up: V3, pressure: &mut f32, rest: f32) -> f32 {
        // At the same pressure a bead that is too large would go on growing.
        // This much more of it for every bit of water that is missing holds it.
        let firm = FIRM / (PI.sqrt() * water).powf(4.0 / 3.0);
        let places: Vec<(usize, usize)> = std::iter::once((0, 0)).chain((1..self.rings).flat_map(|r| (0..self.seg).map(move |j| (r, j)))).collect();
        let low = 1e-3 * self.from[0].y;
        let (mut near, mut moved) = (vec![], 0.0);
        for _ in 0..ROUNDS {
            let mut more = self.water() - water;
            if moved > 0.0 && moved < rest && more.abs() < 1e-3 * water {
                break;
            }
            *pressure -= firm * more;
            moved = 0.0f32;
            for &(r, j) in &places {
                let i = self.at(r, j);
                let (skin, out, stiff) = self.forces(r, j, &mut near);
                let weight = WEIGHT * self.point(i).dot(up);
                let step = -BOLD * (skin + (weight - *pressure + firm * more) * out) / (stiff + firm * out * out).max(1e-6);
                let next = near.iter().map(|p| (*p - self.point(i)).len()).fold(f32::MAX, f32::min);
                // Nor through what it sits on.
                let low = if self.way[i].y > 1e-3 { (low - self.from[i].y) / self.way[i].y } else { f32::MIN };
                let to = (self.far[i] + step.max(-FAR * next).min(FAR * next)).max(low);
                moved = moved.max((to - self.far[i]).abs());
                more += out * (to - self.far[i]);
                self.far[i] = to;
            }
        }
        moved
    }

    /// What a step of a place along its way costs in surface and brings in
    /// volume, and how much the former can change on the way at most: no step
    /// that reckons with it makes the surface larger.
    fn forces(&self, ring: usize, j: usize, near: &mut Vec<V3>) -> (f32, f32, f32) {
        let i = self.at(ring, j);
        let (p, way) = (self.point(i), self.way[i]);
        self.around(ring, j, near);
        let (mut skin, mut out, mut stiff) = (0.0, 0.0, 0.0);
        for k in 0..near.len() {
            let (b, c) = (near[k], near[(k + 1) % near.len()]);
            let n = (b - p).cross(c - p);
            let twice = n.len().max(1e-20);
            let n = n * (1.0 / twice);
            skin += 0.5 * way.dot(n.cross(c - b));
            out += way.dot(b.cross(c)) / 6.0;
            stiff += (c - b).cross(way).len2() / (2.0 * twice);
        }
        (skin, out, stiff)
    }

    /// The same shape on a net twice as fine.
    fn finer(&self, b: &Bead) -> Net {
        let mut net = Net::new(b, [2 * self.seg, 2 * self.rings]);
        net.far[0] = self.far[0];
        for r in 1..net.rings {
            for j in 0..net.seg {
                let near = [r / 2, r.div_ceil(2)].map(|r| [j / 2, j.div_ceil(2)].map(|j| self.far[self.at(r, j)]));
                let i = net.at(r, j);
                net.far[i] = 0.25 * near.iter().flatten().sum::<f32>();
            }
        }
        net
    }
}

/// The free surface of a bead: places and what is straight up from them, the
/// top first and then ring by ring down to the foot.
pub struct Cap {
    pub seg: usize,
    pub rings: usize,
    pub p: Vec<V3>,
    pub n: Vec<V3>,
}

/// A bead whose foot lies on y = 0, with `seg` places around it, or none if so
/// much water does not hold there.
pub fn bead(b: &Bead, seg: usize) -> Option<Mesh> {
    settled(b, seg).map(|net| closed(&net, b.deep))
}

/// Its free surface alone.
pub fn cap(b: &Bead, seg: usize) -> Option<Cap> {
    settled(b, seg).map(|net| Cap { seg: net.seg, rings: net.rings, p: (0..net.way.len()).map(|i| net.point(i)).collect(), n: net.normals() })
}

fn settled(b: &Bead, seg: usize) -> Option<Net> {
    let (sin, cos) = b.slope.to_radians().sin_cos();
    let up = v3(-sin, cos, 0.0);
    let mut net = Net::new(b, COARSE);
    // As much as is in the cap of a ball of that height on a foot as large, and
    // the pressure in there.
    let line = b.line(96);
    let square = (0..line.len()).map(|i| line[i].0.cross(line[(i + 1) % line.len()].0).y.abs()).sum::<f32>() / TAU;
    let water = PI / 6.0 * b.high * (3.0 * square + b.high * b.high);
    let mut pressure = 4.0 * b.high / (square + b.high * b.high);
    let size = b.foot[0].max(b.foot[1]).max(b.high);
    let mut moved = net.settle(water, up, &mut pressure, REST * size);
    while net.seg < seg {
        net = net.finer(b);
        moved = net.settle(water, up, &mut pressure, REST * size);
    }
    let rests = moved < RUNS * size && (net.water() / water - 1.0).abs() < 0.01;
    rests.then_some(net)
}

/// The surface, and below its foot a floor that lies `deep` in what it wets.
fn closed(net: &Net, deep: f32) -> Mesh {
    let mut m = Mesh::default();
    let points: Vec<V3> = (0..net.way.len()).map(|i| net.point(i)).collect();
    m.tri = net.triangles();
    for (p, n) in points.iter().zip(net.normals()) {
        m.push(*p, n, [p.x, p.z]);
    }
    // The wall below the foot, and the floor with its own corners.
    let rim = net.at(net.rings, 0);
    for j in 0..net.seg {
        let p = points[rim + j];
        m.push(p - V3::Y * deep, v3(p.x, 0.0, p.z).norm(), [p.x, p.z]);
    }
    let floor = m.push(-V3::Y * deep, -V3::Y, [0.0; 2]);
    for j in 0..net.seg {
        let p = points[rim + j];
        m.push(p - V3::Y * deep, -V3::Y, [p.x, p.z]);
    }
    let n = net.seg as u32;
    for j in 0..n {
        let next = (j + 1) % n;
        let (top, low) = (rim as u32, points.len() as u32);
        m.quad(top + j, top + next, low + next, low + j);
        m.tri.push([floor, floor + 1 + j, floor + 1 + next]);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUND: Bead = Bead { foot: [0.2, 0.2], high: 0.1, slope: 0.0, deep: 0.01, tail: 0.0, line: vec![] };

    /// The free surface of a bead, without what lies below its foot.
    fn free(m: &Mesh) -> Vec<V3> {
        m.p.iter().copied().filter(|p| p.y > 1e-4).collect()
    }

    /// Angle between the surface and what it sits on, in degrees, where it goes
    /// furthest along `x`.
    fn angle(m: &Mesh, x: f32) -> f32 {
        let foot = m.p.iter().filter(|p| p.y.abs() < 1e-5).map(|p| p.x * x).fold(f32::MIN, f32::max);
        let low = free(m).into_iter().filter(|p| p.z.abs() < 1e-3 && p.x * x > 0.0).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        (low.y).atan2(foot - low.x * x).to_degrees()
    }

    /// Nothing but its skin gives a tiny one its shape: that is a part of a
    /// ball, whether it is flat or almost whole.
    #[test]
    fn a_tiny_bead_is_a_part_of_a_ball() {
        for high in [0.005, 0.01, 0.018] {
            let b = Bead { foot: [0.02, 0.02], high, ..ROUND };
            let m = bead(&b, 48).expect("it holds");
            let r = (0.01f32.powi(2) + high * high) / (2.0 * high);
            let middle = v3(0.0, high - r, 0.0);
            let off = free(&m).iter().map(|p| ((*p - middle).len() / r - 1.0).abs()).fold(0.0, f32::max);
            assert!(off < 0.02, "{high} high: off by {off}");
        }
    }

    /// A bigger one sags, however its water is the same.
    #[test]
    fn weight_flattens_and_takes_no_water() {
        let volume = |m: &Mesh| m.measure(&em_base::Xf::ID).0;
        let top = |m: &Mesh| m.p.iter().map(|p| p.y).fold(0.0, f32::max);
        for size in [1.0, 4.0] {
            let b = Bead { foot: [0.2 * size, 0.2 * size], high: 0.1 * size, deep: 1e-4, ..ROUND };
            let m = bead(&b, 48).expect("it holds");
            let cap = PI * b.high / 6.0 * (3.0 * (0.1 * size).powi(2) + b.high * b.high);
            assert!((volume(&m) / cap - 1.0).abs() < 0.02, "{} of {cap}", volume(&m));
            let sunk = top(&m) / b.high;
            assert!(if size > 1.0 { sunk < 0.91 } else { sunk > 0.98 }, "size {size}: {sunk} of its height");
        }
    }

    /// On a slope it leans downhill: steep in front, a thin end behind.
    #[test]
    fn on_a_slope_it_leans_downhill() {
        let on = |slope: f32| bead(&Bead { foot: [0.42, 0.3], high: 0.24, slope, ..ROUND }, 48).expect("it holds");
        let (m, flat) = (on(28.0), on(0.0));
        let (front, back) = (angle(&m, 1.0), angle(&m, -1.0));
        assert!(front > back + 25.0, "{front} in front, {back} behind");
        assert!((angle(&flat, 1.0) - angle(&flat, -1.0)).abs() < 1.0);
    }

    /// Too much of it runs off a wall, or falls from the ceiling.
    #[test]
    fn too_much_water_does_not_hold() {
        assert!(bead(&Bead { foot: [0.3, 0.3], high: 0.2, slope: 180.0, ..ROUND }, 48).is_some());
        assert!(bead(&Bead { foot: [0.8, 0.8], high: 1.4, slope: 180.0, ..ROUND }, 48).is_none());
    }

    /// Where its foot is narrow behind, it draws out into a tail: lower there
    /// than one that stands on an ellipse, and as much water as its foot takes.
    #[test]
    fn a_narrow_end_makes_a_tail() {
        let make = |tail: f32| bead(&Bead { foot: [0.5, 0.3], high: 0.24, slope: 25.0, tail, deep: 1e-4, ..ROUND }, 48).expect("it holds");
        let (plain, tailed) = (make(0.0), make(1.0));
        let height = |m: &Mesh, x: f32| free(m).into_iter().filter(|p| p.x < x).map(|p| p.y).fold(0.0, f32::max);
        let (a, b) = (height(&plain, -0.17), height(&tailed, -0.17));
        assert!(b < 0.75 * a, "{b} high at the end of the tail, {a} without one");
        let [a, b] = [&plain, &tailed].map(|m| angle(m, -1.0));
        assert!(b < a - 25.0, "{b} degrees behind with a tail, {a} without one");
    }

    /// The water follows any line that it stands on, and is all there.
    #[test]
    fn an_uneven_foot_makes_an_uneven_bead() {
        let make = |seed: u32| bead(&Bead { foot: [0.4, 0.3], high: 0.2, slope: 25.0, line: ragged(0.2, seed), deep: 1e-4, ..ROUND }, 48).expect("it holds");
        let foot = |m: &Mesh| -> Vec<f32> { m.p.iter().filter(|p| p.y.abs() < 1e-5).map(|p| (p.x / 0.2).hypot(p.z / 0.15)).collect() };
        let (a, b) = (foot(&make(1)), foot(&make(2)));
        let spread = |f: &[f32]| f.iter().fold(0.0f32, |m, r| m.max((r - 1.0).abs()));
        assert!((0.08..0.6).contains(&spread(&a)) && (0.08..0.6).contains(&spread(&b)), "{} {}", spread(&a), spread(&b));
        assert!(a.iter().zip(&b).any(|(a, b)| (a - b).abs() > 0.05), "both stand on the same line");
    }

    /// Whatever its shape, it comes to rest: narrow or broad, flat or almost a
    /// ball, with a tail or a ragged foot, on the level or on a wall.
    #[test]
    fn every_bead_comes_to_rest() {
        let mut rng = Rng::new(7);
        for seed in 0..80 {
            let long = 0.02 * 20f32.powf(rng.f());
            let b = Bead {
                foot: [long, long * rng.range(0.35, 1.0)],
                high: long * rng.range(0.25, 0.9),
                slope: rng.range(0.0, 60.0),
                deep: 1e-3,
                tail: rng.f(),
                line: ragged(rng.range(0.0, 0.3), seed),
            };
            assert!(bead(&b, 24).is_some(), "seed {seed}: {:?} {} on {}, tail {}", b.foot, b.high, b.slope, b.tail);
        }
    }

    /// It is closed, and its normals look out.
    #[test]
    fn it_is_closed() {
        let m = bead(&Bead { line: ragged(0.2, 5), ..ROUND }, 24).expect("it holds");
        let mut edges = std::collections::HashMap::new();
        let key = |i: u32| {
            let p = m.p[i as usize] * 1e5;
            [p.x, p.y, p.z].map(|v| v.round() as i32)
        };
        for t in &m.tri {
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
            }
            let n = (m.p[t[1] as usize] - m.p[t[0] as usize]).cross(m.p[t[2] as usize] - m.p[t[0] as usize]);
            assert!(t.iter().all(|i| m.n[*i as usize].dot(n) > 0.0), "a normal looks in");
        }
        assert!(edges.values().all(|n| *n == 0), "it has a hole");
    }
}
