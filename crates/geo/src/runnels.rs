//! Rain on an upright pane: drops that cling to it, and now and then one that
//! has grown heavy, runs down, takes along what is in its way and leaves a
//! row of small ones behind. Everything is a function of time, and the mesh
//! has the same corners at all times, close to where they were, so it blurs
//! like anything that moves and is quick to trace again.

use crate::Mesh;
use em_base::hash::{combine, mix32, unit, Rng};
use em_base::{v3, V3};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// Drops that settle per cm² for `thick` 1, as far as there is room.
const DROPS: f32 = 8.0;
/// Radius of the smallest and the largest drop that clings to glass, cm.
const SIZES: (f32, f32) = (0.02, 0.26);
/// Small drops outnumber large ones by this power of the radius.
const POWER: f32 = 2.3;
/// Height of a drop over its radius: water meets glass that is not quite
/// clean at about fifty degrees.
const STEEP: f32 = 0.47;
/// Tracks per cm of width on which now and then a drop runs down, and seconds
/// between two of them there, more or less.
const TRACKS: f32 = 0.3;
const PERIOD: f32 = 13.0;
/// Share of that time in which it gathers.
const GATHERS: f32 = 0.25;
/// Half the width of the smallest and the largest that runs, cm.
const RUNS: (f32, f32) = (0.17, 0.29);
/// Times that it gets stuck on its way, and small ones it leaves behind.
const STOPS: u32 = 7;
const LEFT: u32 = 70;
/// Most drops that are made; the smallest on a large pane, which is seen from
/// further away, are left out.
const MOST: f32 = 10_000.0;
/// Rings and corners of a drop up to this radius, relative to the side of a
/// square as large as the pane.
const DETAIL: [(f32, (usize, usize)); 3] = [(0.0013, (1, 8)), (0.0026, (2, 10)), (f32::INFINITY, (3, 16))];

/// The drops on a pane, seen from the front, its foot in the origin.
pub struct Runnels {
    pub wide: f32,
    pub high: f32,
    pub thick: f32,
    pub time: f32,
    pub seed: u32,
}

/// Where drops run down, one after the other: glass that is wet already leads
/// the next one the same way.
struct Track {
    key: u32,
    x: f32,
    /// Height at which they gather.
    top: f32,
    period: f32,
    phase: f32,
}

/// One of them.
struct Run<'a> {
    on: &'a Track,
    key: u32,
    /// Half its width.
    r: f32,
    /// When it began to gather.
    began: f32,
    /// Seconds per cm while nothing holds it up.
    pace: f32,
}

/// From 0 to 1 between `a` and `b`, without corners.
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A line that wanders about zero, by about one.
fn wander(key: u32, x: f32) -> f32 {
    let i = x.floor();
    let at = |k: f32| unit(combine(key, (i + k) as i32 as u32)) * 2.0 - 1.0;
    at(0.0) + (at(1.0) - at(0.0)) * smooth(0.0, 1.0, x - i)
}

impl Track {
    /// Where it crosses height `y`.
    fn x(&self, y: f32) -> f32 {
        self.x + 1.1 * wander(self.key, y / 7.0) + 0.35 * wander(self.key ^ 1, y / 1.9) + 0.05 * wander(self.key ^ 2, y / 0.4)
    }

    /// The drop that is on its way at time `t` and the one before it.
    fn runs(&self, t: f32) -> [Run<'_>; 2] {
        let turn = ((t + self.phase) / self.period).floor() as i32;
        [turn, turn - 1].map(|turn| {
            let key = combine(self.key, turn as u32);
            let r = RUNS.0 + (RUNS.1 - RUNS.0) * unit(combine(key, 77));
            let quick = unit(combine(key, 80));
            let pace = 0.29 / r / (4.0 + 16.0 * quick * quick);
            Run { on: self, key, r, began: turn as f32 * self.period - self.phase, pace }
        })
    }
}

impl Run<'_> {
    /// When its front comes to height `y`. It gets stuck, swells and goes on.
    fn passes(&self, y: f32) -> f32 {
        let (top, period) = (self.on.top, self.on.period);
        let way = top - y;
        let held = |k: u32| {
            let u = |i: u32| unit(combine(self.key ^ 0x57, k * 3 + i));
            let at = (k as f32 + u(0)) / STOPS as f32 * top;
            u(1) * u(1) * period * 0.11 * smooth(-0.5, 0.5, way - at)
        };
        self.began + period * GATHERS + way * self.pace + (0..STOPS).map(held).sum::<f32>()
    }

    /// Height of its front at time `t`. At the lower edge it stays.
    fn front(&self, t: f32) -> f32 {
        let (mut lo, mut hi) = (0.0, self.on.top);
        for _ in 0..22 {
            let mid = (lo + hi) * 0.5;
            if self.passes(mid) > t { lo = mid } else { hi = mid }
        }
        hi
    }
}

impl Runnels {
    fn tracks(&self) -> Vec<Track> {
        let n = ((self.wide * TRACKS * self.thick).ceil() as usize).max(1);
        let track = |k: usize| {
            let key = combine(self.seed ^ 0x2a11, k as u32);
            let u = |i: u32| unit(combine(key, i));
            let period = PERIOD * (0.7 + 0.7 * unit(key));
            Track {
                key,
                x: ((k as f32 + u(78)) / n as f32 - 0.5) * self.wide,
                // Some come from the upper edge.
                top: self.high * (0.35 + 0.75 * u(79)).min(0.97),
                period,
                phase: unit(mix32(key)) * period + 100.0,
            }
        };
        (0..n).map(track).collect()
    }

    fn detail(&self, r: f32) -> (usize, usize) {
        let r = r / (self.wide * self.high).sqrt();
        DETAIL.iter().find(|d| r < d.0).expect("the last holds for all").1
    }

    pub fn mesh(&self) -> Mesh {
        let mut m = Mesh::default();
        let tracks = self.tracks();
        for (p, r, key) in self.settled() {
            let near = tracks.iter().filter(|t| (p.x - t.x).abs() < 2.5);
            let size = near.map(|t| self.spared(t, p, r, key)).fold(1.0, f32::min);
            bead(&mut m, p, r, size, key, self.detail(r));
        }
        for t in &tracks {
            self.trail(&mut m, t);
            self.body(&mut m, &t.runs(self.time)[0]);
        }
        m
    }

    /// How much there is of a drop at `p` that whatever comes down a track
    /// takes along and rain replaces.
    fn spared(&self, t: &Track, p: V3, r: f32, key: u32) -> f32 {
        let start = v3(t.x(t.top), t.top + RUNS.1, 0.0);
        let there = (start - p).len() < 2.0 * RUNS.1 + r;
        let near = p.y < t.top && (t.x(p.y) - p.x).abs() < RUNS.1 * 1.1 + r * 0.8;
        if !(there || near) {
            return 1.0;
        }
        let after = |run: Run| {
            let gone = if there { run.began } else { run.passes(p.y) };
            if self.time < gone {
                return smooth(gone, gone - 0.03, self.time);
            }
            let back = t.period * (0.5 + unit(combine(key, run.key)));
            smooth(back, back + 0.04, self.time - gone)
        };
        t.runs(self.time).map(after).into_iter().fold(1.0, f32::min)
    }

    /// Places and radii of the drops that cling to the pane, large ones first:
    /// each keeps some room to itself, from which it has drawn the water.
    fn settled(&self) -> Vec<(V3, f32, u32)> {
        let n = self.wide * self.high * DROPS * self.thick;
        let (lo, hi) = (SIZES.0.powf(1.0 - POWER), SIZES.1.powf(1.0 - POWER));
        let radius = |i: usize| (hi + (lo - hi) * (i as f32 + 0.5) / n).powf(1.0 / (1.0 - POWER));
        let cell = SIZES.1 * 2.4;
        let mut near: HashMap<(i32, i32), Vec<(V3, f32)>> = HashMap::new();
        let mut rng = Rng::new(self.seed ^ 0xd209);
        let mut out = vec![];
        for i in 0..n.min(MOST) as usize {
            let r = radius(i);
            for _ in 0..8 {
                let p = v3((rng.f() - 0.5) * self.wide, rng.f() * self.high, 0.0);
                let c = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
                let around = (0..9).filter_map(|k| near.get(&(c.0 + k % 3 - 1, c.1 + k / 3 - 1))).flatten();
                if around.clone().all(|(q, s)| (*q - p).len() > (r + s) * 1.22) {
                    near.entry(c).or_default().push((p, r));
                    out.push((p, r, combine(self.seed, i as u32)));
                    break;
                }
            }
        }
        out
    }

    /// The small drops left on a track by the last that ran down.
    fn trail(&self, m: &mut Mesh, t: &Track) {
        let [now, before] = t.runs(self.time);
        for k in 0..LEFT {
            let key = combine(t.key ^ 0x7a11, k);
            let u = |i: u32| unit(combine(key, i));
            let y = t.top * (1.0 - (k as f32 + u(0)) / LEFT as f32);
            let share = 0.14 + 0.3 * u(1) * u(1);
            let life = t.period * 0.45 * u(3);
            let left_by = |run: &Run| {
                let age = self.time - run.passes(y - run.r * 4.0);
                run.r * smooth(0.0, 0.05, age) * smooth(life, life - 0.05, age)
            };
            // The next one takes along what the one before has left.
            let r = left_by(&now).max(left_by(&before) * smooth(0.0, 0.03, now.passes(y) - self.time));
            let p = v3(t.x(y) + RUNS.0 * 0.35 * (u(2) - 0.5), y, 0.0);
            bead(m, p, RUNS.1 * share, r / RUNS.1, key, self.detail(RUNS.1 * share));
        }
    }

    /// The running drop itself: a round front and a tail that follows its way.
    fn body(&self, m: &mut Mesh, run: &Run) {
        const LONG: usize = 18;
        const ACROSS: usize = 9;
        let (age, period) = (self.time - run.began, run.on.period);
        // There is nothing of it for a moment before and after another takes
        // over: the corners go from the end of one to the start of the next.
        let full = ((age - 0.1) / (period * GATHERS - 0.1)).clamp(0.0, 1.0);
        let r = run.r * full.powf(0.4) * smooth(period - 0.1, period - 0.2, age) + 1e-4;
        let front = run.front(self.time);
        // The faster, the longer.
        let speed = (front - run.front(self.time + 0.05)) / 0.05;
        let long = r * (2.3 + 5.0 * speed / (speed + 6.0));
        let base = m.p.len() as u32;
        for i in 0..=LONG {
            let u = i as f32 / LONG as f32;
            // Rings lie closer together towards the front.
            let back = long * (u * PI * 0.5).cos().max(0.0).powf(1.2);
            let y = front + back;
            let round = (1.0 - ((r - back).max(0.0) / r).powi(2)).max(0.0).sqrt();
            let taper = smooth(0.0, 1.0, (long - back) / (long - r)).powf(0.7);
            let w = r * round * taper;
            for j in 0..ACROSS {
                let a = PI * j as f32 / (ACROSS - 1) as f32;
                m.push(v3(run.on.x(y) - w * a.cos(), y, 1.15 * STEEP * w * a.sin().max(0.0)), V3::ZERO, [0.0; 2]);
            }
        }
        let first = m.tri.len();
        for i in 0..LONG as u32 {
            for j in 0..ACROSS as u32 - 1 {
                let a = base + i * ACROSS as u32 + j;
                m.quad(a, a + ACROSS as u32, a + ACROSS as u32 + 1, a + 1);
            }
        }
        shade(m, base, first);
        // Its flat back.
        let back = m.p.len() as u32;
        for i in 0..=LONG as u32 {
            for j in [0, ACROSS as u32 - 1] {
                let p = m.p[(base + i * ACROSS as u32 + j) as usize];
                m.push(v3(p.x, p.y, 0.0), -V3::Z, [0.0; 2]);
            }
        }
        (0..LONG as u32).for_each(|i| m.quad(back + i * 2, back + i * 2 + 1, back + i * 2 + 3, back + i * 2 + 2));
    }
}

/// One drop of radius `r` around `at`, grown to a share `size` of it, made of
/// so many `rings` of so many corners. Large ones hang down, and many have run
/// into another.
fn bead(m: &mut Mesh, at: V3, r: f32, size: f32, key: u32, (rings, seg): (usize, usize)) {
    let mut rng = Rng::new(key);
    let odd = 0.03 + 0.3 * r;
    let waves: [(f32, f32); 2] = std::array::from_fn(|_| (odd * rng.gauss(), rng.f() * TAU));
    let sag = 1.2 * r;
    let joined = (r > 0.06 && rng.f() < 0.4).then(|| (PI * (0.5 + 0.22 * rng.gauss()), rng.range(0.5, 0.95), rng.range(0.5, 0.8)));
    let outline = |a: f32| {
        let bumps: f32 = waves.iter().enumerate().map(|(k, (w, p))| w * ((k + 2) as f32 * a + p).cos()).sum();
        let one = 1.0 + bumps + sag * a.sin().abs();
        let Some((way, far, wide)) = joined else { return one };
        // As far as the edge of the other one, in the same direction.
        let (sin, cos) = (a - way).sin_cos();
        let other = far * cos + (wide * wide - far * far * sin * sin).max(0.0).sqrt();
        (one.powi(8) + other.max(0.0).powi(8)).powf(0.125)
    };
    let size = size.max(1e-3);
    let base = m.p.len() as u32;
    // The highest point lies low, where the weight pulls it.
    let top = v3(at.x, at.y - 0.45 * sag * r * size, STEEP * r * size);
    m.push(top, V3::ZERO, [0.0; 2]);
    for i in 1..=rings {
        let u = i as f32 / rings as f32;
        let (far, high) = ((u * PI * 0.5).sin(), (u * PI * 0.5).cos().max(0.0));
        for j in 0..seg {
            let a = TAU * j as f32 / seg as f32;
            let w = r * size * outline(a) * far;
            let x = at.x + w * a.cos();
            let y = at.y + w * a.sin() - 0.45 * sag * r * size * (1.0 - far);
            m.push(v3(x, y, STEEP * r * size * high), V3::ZERO, [0.0; 2]);
        }
    }
    let first = m.tri.len();
    let ring = |i: u32, j: u32| base + 1 + (i - 1) * seg as u32 + j % seg as u32;
    for j in 0..seg as u32 {
        m.tri.push([base, ring(1, j), ring(1, j + 1)]);
        for i in 1..rings as u32 {
            m.quad(ring(i, j), ring(i + 1, j), ring(i + 1, j + 1), ring(i, j + 1));
        }
    }
    shade(m, base, first);
    let back = m.push(v3(at.x, at.y, 0.0), -V3::Z, [0.0; 2]);
    for j in 0..seg as u32 {
        let p = m.p[ring(rings as u32, j) as usize];
        m.push(v3(p.x, p.y, 0.0), -V3::Z, [0.0; 2]);
    }
    (0..seg as u32).for_each(|j| m.tri.push([back, back + 1 + (j + 1) % seg as u32, back + 1 + j]));
}

/// Normals of the vertices from `base` on, from the triangles since `first`.
fn shade(m: &mut Mesh, base: u32, first: usize) {
    for t in first..m.tri.len() {
        let n = m.face_normal(t, 0.0);
        for i in m.tri[t] {
            m.n[i as usize] += n;
        }
    }
    m.n[base as usize..].iter_mut().for_each(|n| *n = if n.len2() > 1e-24 { n.norm() } else { V3::Z });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(time: f32) -> Runnels {
        Runnels { wide: 3.0, high: 9.0, thick: 1.0, time, seed: 3 }
    }

    /// The corners stay the same, so that a difference of two instants is a
    /// movement, and nothing leaps across the pane.
    #[test]
    fn drops_move_and_never_jump() {
        let step = 1.0 / 30.0;
        let mut was = pane(0.0).mesh();
        let mut moved = 0.0f32;
        // Longer than one drop takes and the next one after it.
        for k in 1..600 {
            let now = pane(k as f32 * step).mesh();
            assert_eq!(was.tri, now.tri);
            for t in &now.tri {
                let [a, b] = [&was, &now].map(|m| t.map(|i| m.p[i as usize]));
                // Those that change over have shrunk to nothing.
                let wide = |q: [V3; 3]| (q[1] - q[0]).cross(q[2] - q[0]).len();
                if wide(a).max(wide(b)) > 1e-5 {
                    let way = (b[0] - a[0]).len();
                    assert!(way < 2.5, "{way} cm in one step");
                    moved = moved.max(way);
                }
            }
            was = now;
        }
        assert!(moved > 0.1, "{moved}");
    }

    #[test]
    fn drops_are_closed_and_stand_off_the_glass() {
        let m = pane(5.0).mesh();
        assert!(m.p.iter().all(|p| p.z >= 0.0 && p.z < 0.25 && p.y > -0.3 && p.y < 9.3));
        let faces = (0..m.tri.len()).map(|t| m.corners(t, 0.0)).map(|[a, b, c]| (b - a).cross(c - a) * 0.5);
        let open = faces.fold(V3::ZERO, |sum, f| sum + f).len();
        let (volume, area) = m.measure(&em_base::Xf::ID);
        assert!(open < 1e-4 * area, "{open} cm² are open");
        // What clings to a wet window is a few hundredths of a millimetre.
        let film = volume / (3.0 * 9.0);
        assert!((0.002..0.008).contains(&film), "{film} cm of water");
    }
}
