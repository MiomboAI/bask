//! Rain on an upright pane: drops that cling to it, and now and then one that
//! has grown heavy, runs down, takes along what is in its way and leaves a
//! row of small ones behind. Everything is a function of time, and the mesh
//! has the same corners at all times, close to where they were, so it blurs
//! like anything that moves and is quick to trace again.

use crate::drops::{self, drop, Drop, Foot};
use crate::Mesh;
use em_base::hash::{combine, mix32, unit, Rng};
use em_base::{v3, V3};
use std::collections::HashMap;
use std::f32::consts::PI;

/// Drops that settle per cm² for `thick` 1, as far as there is room.
const DROPS: f32 = 8.0;
/// Radius of the largest drop that clings to glass in an ordinary rain, cm, and
/// of the smallest: a drizzle leaves finer ones, down to a share of its largest.
pub const BIG: f32 = 0.26;
const SMALL: f32 = 0.02;
const FINEST: f32 = 0.2;
/// Size of the patches, in cm, on which gusts have left more or less rain, and
/// how much of it the poorest has. The finer the rain, the more evenly it falls:
/// so much for the finest, and so much less per cm of its largest drop.
const PATCH: f32 = 6.0;
const POOR: f32 = 0.15;
const EVEN: (f32, f32) = (0.75, 3.0);
/// How far one reaches from its middle at most, in radii.
const FAR: f32 = 2.5;
/// Small drops outnumber large ones by this power of the radius.
const POWER: f32 = 2.3;
/// Height of one that runs over its radius.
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
/// Seconds that a drop which clings takes to gather again, for every cm of its
/// radius over a millimetre.
const GATHER: f32 = 12.0;
/// Share of them that is left by any one.
const STAY: f32 = 0.4;
/// Most drops that are made; the smallest on a large pane, which is seen from
/// further away, are left out.
const MOST: f32 = 15_000.0;
/// Up to which radius, relative to the side of a square as large as the pane,
/// a drop is made from which net, and every how many-th of its corners and
/// rings: as fine as can be seen where the pane fills the picture. The smallest
/// are not as wide as a pixel there.
const DETAIL: [(f32, Fine); 6] = [
    (0.0008, Fine { net: 0, corners: 2, rings: 6 }),
    (0.0022, Fine { net: 0, corners: 1, rings: 6 }),
    (0.0045, Fine { net: 0, corners: 1, rings: 3 }),
    (0.0065, Fine { net: 1, corners: 1, rings: 3 }),
    (0.022, Fine { net: 2, corners: 1, rings: 2 }),
    (f32::INFINITY, Fine { net: 2, corners: 1, rings: 1 }),
];

#[derive(Copy, Clone)]
struct Fine {
    net: usize,
    corners: usize,
    rings: usize,
}

/// The drops on a pane, seen from the front, its foot in the origin.
pub struct Runnels {
    pub wide: f32,
    pub high: f32,
    pub thick: f32,
    /// Radius of the largest that clings to it.
    pub big: f32,
    /// How often drops run down it, relative to an ordinary rain.
    pub runs: f32,
    /// By how much wind makes them lean, in degrees: to the right above.
    pub wind: f32,
    /// Glass that has not been cleaned for long, or is waxed: from 0 to 1. Water
    /// stands on it in steep drops.
    pub greasy: f32,
    /// How far the wind has drawn them out, from 0 to 1: some of them to more
    /// than twice their width, blunt at one end and narrow at the other.
    pub drawn: f32,
    /// How much finer they are made than for a picture that shows all of it: 2
    /// for one that shows half its width.
    pub detail: f32,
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

/// Share of the rain that has met the pane at `p`, from `poor` to 1.
fn wetted(key: u32, p: V3, poor: f32) -> f32 {
    let cloud = |key: u32, x: f32, y: f32| {
        let (row, j) = (y.floor(), y - y.floor());
        let at = |k: f32| wander(combine(key, (row + k) as i32 as u32), x);
        at(0.0) + (at(1.0) - at(0.0)) * smooth(0.0, 1.0, j)
    };
    let [x, y] = [p.x, p.y].map(|v| v / PATCH);
    let much = cloud(key, x, y) + 0.6 * cloud(key ^ 1, x * 2.7, y * 2.7);
    poor + (1.0 - poor) * smooth(-0.7, 0.7, much)
}

impl Track {
    /// Where it crosses height `y`.
    fn x(&self, y: f32) -> f32 {
        self.x + 1.1 * wander(self.key, y / 7.0) + 0.35 * wander(self.key ^ 1, y / 1.9) + 0.05 * wander(self.key ^ 2, y / 0.4)
    }

    /// The drop that is on its way at time `t` and the one before it.
    fn runs(&self, t: f32) -> [Run<'_>; 2] {
        let turn = ((t + self.phase) / self.period).floor() as i32;
        [turn, turn - 1].map(|turn| self.run(turn))
    }

    fn run(&self, turn: i32) -> Run<'_> {
        let key = combine(self.key, turn as u32);
        let r = RUNS.0 + (RUNS.1 - RUNS.0) * unit(combine(key, 77));
        let quick = unit(combine(key, 80));
        let pace = 0.29 / r / (4.0 + 16.0 * quick * quick);
        Run { on: self, key, r, began: turn as f32 * self.period - self.phase, pace }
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
        let n = (self.wide * TRACKS * self.thick * self.runs).ceil() as usize;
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

    fn detail(&self, r: f32) -> Fine {
        let r = r * self.detail / (self.wide * self.high).sqrt();
        DETAIL.iter().find(|d| r < d.0).expect("the last holds for all").1
    }

    pub fn mesh(&self) -> Mesh {
        let mut m = Mesh::default();
        let tracks = self.tracks();
        let settled = self.settled();
        drops::prepare(std::array::from_fn(|n| settled.iter().any(|(_, r, _)| self.detail(*r).net == n)), self.greasy);
        let left: Vec<[Vec<Left>; 2]> = tracks.iter().map(|t| t.runs(self.time).map(|run| self.left(&run, &settled, &tracks))).collect();
        for &(p, r, key) in &settled {
            let near = tracks.iter().zip(&left).filter(|(t, _)| (p.x - t.x).abs() < 2.5);
            let size = near.map(|(t, left)| self.spared(t, left, p, r, key)).fold(1.0, f32::min);
            self.bead(&mut m, Place { at: p, lean: self.lean(r, key) }, r, size, key);
        }
        for (t, left) in tracks.iter().zip(&left) {
            self.trail(&mut m, t, left);
            self.body(&mut m, &t.runs(self.time)[0]);
        }
        m
    }

    /// When `run` takes along a drop of radius `r` at `p`, if that is in its way.
    fn taken(&self, run: &Run, p: V3, r: f32) -> Option<f32> {
        let t = run.on;
        let start = v3(t.x(t.top), t.top + RUNS.1, 0.0);
        // It gathers until the two touch.
        let apart = (((start - p).len() - r) / (2.0 * RUNS.1)).max(0.0);
        let there = (apart < 1.0).then(|| run.began + t.period * GATHERS * apart.powf(2.5));
        let near = p.y < t.top && (t.x(p.y) - p.x).abs() < RUNS.1 * 1.1 + r * 0.8;
        let passed = near.then(|| run.passes(p.y));
        there.into_iter().chain(passed).reduce(f32::min)
    }

    /// When there is a drop again at `p` that `run` has taken along: some time
    /// after that has gone by with all its length.
    fn back(&self, run: &Run, p: V3, key: u32) -> f32 {
        run.passes(p.y.min(run.on.top) - 3.0 * run.r) + run.on.period * (0.5 + unit(combine(key, run.key)))
    }

    /// How much there is of a drop at `p` that whatever comes down a track
    /// takes along and rain replaces, unless what was `left` there is larger.
    fn spared(&self, t: &Track, left: &[Vec<Left>; 2], p: V3, r: f32, key: u32) -> f32 {
        let runs = t.runs(self.time);
        for (run, left) in runs.iter().zip(left) {
            let Some(gone) = self.taken(run, p, r) else { return 1.0 };
            if self.time >= gone {
                let back = self.back(run, p, key);
                let free = !left.iter().any(|l| l.r >= r && l.touches(p, r));
                return if free { smooth(back, back + grows(r), self.time) } else { 0.0 };
            }
            if self.time > gone - 0.03 {
                return smooth(gone, gone - 0.03, self.time);
            }
        }
        1.0
    }

    /// The small drops that `run` leaves behind, those that stay for themselves:
    /// what touches flows together, and so do they with what falls on them later.
    fn left(&self, run: &Run, settled: &[(V3, f32, u32)], tracks: &[Track]) -> Vec<Left> {
        let t = run.on;
        let all = (0..LEFT).filter_map(|k| {
            let key = combine(t.key ^ 0x7a11, k);
            let u = |i: u32| unit(combine(key, i));
            let y = t.top * (1.0 - (k as f32 + u(0)) / LEFT as f32);
            let at = v3(t.x(y) + RUNS.0 * (u(2) - 0.5), y, 0.0);
            let r = run.r * (0.08 + 0.42 * u(1).powi(3));
            (unit(combine(key, run.key)) < STAY).then_some(Left { k, at, r, until: f32::INFINITY })
        });
        let all: Vec<Left> = all.collect();
        let alone = |l: &&Left| !all.iter().any(|o| (o.r, o.k) > (l.r, l.k) && o.touches(l.at, l.r));
        let mut left: Vec<Left> = all.iter().filter(alone).copied().collect();
        for &(p, r, key) in settled.iter().filter(|(p, ..)| (p.x - t.x).abs() < 2.5) {
            let close = |l: &&mut Left| r > l.r && (p - l.at).len() < FAR * Pull::longest(self.drawn) * r + 1.1 * l.r;
            let mut foot = None;
            for l in left.iter_mut().filter(close) {
                if !foot.get_or_insert_with(|| self.foot(p, r, key)).touches(l.at, l.r) {
                    continue;
                }
                // It grows until the two touch.
                let apart = (((p - l.at).len() - l.r) / r).clamp(0.0, 1.0);
                let falls = self.taken(run, p, r).map_or(f32::NEG_INFINITY, |_| self.back(run, p, key) + grows(r) * apart);
                l.until = l.until.min(falls);
            }
        }
        // Nor do they outlive what runs down beside this track.
        for l in &mut left {
            let born = run.passes(l.at.y - run.r * 4.0);
            for o in tracks.iter().filter(|o| o.key != t.key && (o.x - t.x).abs() < 4.0) {
                let turn = |time: f32| ((time + o.phase) / o.period).floor() as i32;
                for other in (turn(born) - 1..=turn(self.time)).map(|turn| o.run(turn)) {
                    let Some(gone) = self.taken(&other, l.at, l.r) else { break };
                    let by = other.passes(l.at.y.min(o.top) - 3.0 * other.r);
                    if by > born {
                        l.until = l.until.min(if gone > born { gone } else { f32::NEG_INFINITY });
                    }
                }
            }
        }
        left
    }

    /// Places and radii of the drops that cling to the pane, large ones first:
    /// each keeps some room to itself, from which it has drawn the water.
    fn settled(&self) -> Vec<(V3, f32, u32)> {
        let n = self.wide * self.high * DROPS * self.thick;
        let small = SMALL.min(self.big * FINEST);
        let (lo, hi) = (small.powf(1.0 - POWER), self.big.powf(1.0 - POWER));
        let radius = |i: usize| (hi + (lo - hi) * (i as f32 + 0.5) / n).powf(1.0 / (1.0 - POWER));
        let cell = self.big * 2.5 * Pull::longest(self.drawn);
        let poor = (EVEN.0 - EVEN.1 * self.big).max(POOR);
        let mut near: HashMap<(i32, i32), Vec<Ground>> = HashMap::new();
        let mut rng = Rng::new(self.seed ^ 0xd209);
        let mut out = vec![];
        for i in 0..n.min(MOST) as usize {
            let (r, key) = (radius(i), combine(self.seed, i as u32));
            let mut own = self.ground(r, key);
            for _ in 0..8 {
                let p = v3((rng.f() - 0.5) * self.wide, rng.f() * self.high, 0.0);
                if rng.f() > wetted(self.seed ^ 0x9a7c, p, poor) {
                    continue;
                }
                let c = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
                let around = (0..9).filter_map(|k| near.get(&(c.0 + k % 3 - 1, c.1 + k / 3 - 1))).flatten();
                own.at = p;
                // What touches flows together.
                if around.clone().all(|other| own.gap(other) > (own.r + other.r) * 1.22) {
                    near.entry(c).or_default().push(own);
                    out.push((p, r, key));
                    break;
                }
            }
        }
        self.parted(out)
    }

    /// Those of the drops `all`, large ones first, that do not lie over a larger
    /// one: where two have met, they reach far beyond their radius.
    fn parted(&self, all: Vec<(V3, f32, u32)>) -> Vec<(V3, f32, u32)> {
        let cell = 2.0 * FAR * self.big * Pull::longest(self.drawn);
        let mut near: HashMap<(i32, i32), Vec<(V3, f32, Foot)>> = HashMap::new();
        let free = |&(p, r, key): &(V3, f32, u32)| {
            let foot = self.foot(p, r, key);
            let c = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
            let mut around = (0..9).filter_map(|k| near.get(&(c.0 + k % 3 - 1, c.1 + k / 3 - 1))).flatten();
            let reach = |r: f32| r * FAR * Pull::longest(self.drawn);
            if around.any(|(q, s, other)| (*q - p).len() < reach(r) + reach(*s) && other.meets(&foot)) {
                return false;
            }
            near.entry(c).or_default().push((p, r, foot));
            true
        };
        all.into_iter().filter(free).collect()
    }

    /// The line around a drop, a little outside of it.
    fn foot(&self, at: V3, r: f32, key: u32) -> Foot {
        let (shape, _) = drop(r, key, self.greasy);
        let pull = Pull::new(self.drawn, r, key);
        let (sin, cos) = self.lean(r, key).to_radians().sin_cos();
        let place = |p: V3| {
            let (p, _) = pull.on(p / shape.r, V3::Z);
            at + v3(p.x * cos + p.y * sin, p.y * cos - p.x * sin, 0.0) * (1.06 * r)
        };
        Foot(shape.foot().map(place).collect())
    }

    /// No two give way to the wind alike, large ones more than others.
    fn lean(&self, r: f32, key: u32) -> f32 {
        self.wind * (0.4 + unit(combine(key, 5)) + 2.0 * r)
    }

    /// What a drop covers, wherever it is.
    fn ground(&self, r: f32, key: u32) -> Ground {
        let (half, wide) = Pull::new(self.drawn, r, key).reach();
        let (sin, cos) = self.lean(r, key).to_radians().sin_cos();
        Ground { at: V3::ZERO, along: v3(sin, cos, 0.0) * (half * r), r: wide * r }
    }

    /// Where drop `k` left on a track is now, and its radius.
    fn remains(&self, t: &Track, left: &[Vec<Left>; 2], k: u32) -> Option<(V3, f32)> {
        let runs = t.runs(self.time);
        let there = |i: usize| {
            let l = left[i].iter().find(|l| l.k == k)?;
            // The next one takes along what the one before has left.
            let taken = if i == 0 { f32::INFINITY } else { self.taken(&runs[0], l.at, l.r).unwrap_or(f32::INFINITY) };
            let age = self.time - runs[i].passes(l.at.y - runs[i].r * 4.0);
            let r = l.r * smooth(0.0, 0.05, age) * smooth(0.0, 0.03, taken.min(l.until) - self.time);
            (r > 0.0).then_some((l.at, r))
        };
        there(0).or_else(|| there(1))
    }

    /// The small drops left on a track by the last that ran down and the one before.
    fn trail(&self, m: &mut Mesh, t: &Track, left: &[Vec<Left>; 2]) {
        for k in 0..LEFT {
            let key = combine(t.key ^ 0x7a11, k);
            let share = 0.08 + 0.42 * unit(combine(key, 1)).powi(3);
            let y = t.top * (1.0 - (k as f32 + unit(combine(key, 0))) / LEFT as f32);
            let (at, r) = self.remains(t, left, k).unwrap_or((v3(t.x(y), y, 0.0), 0.0));
            self.bead(m, Place { at, lean: 0.0 }, RUNS.1 * share, r / (RUNS.1 * share), key);
        }
    }

    /// One drop of radius `r`, grown to a share `size` of it.
    fn bead(&self, m: &mut Mesh, Place { at, lean }: Place, r: f32, size: f32, key: u32) {
        let fine = self.detail(r);
        let (shape, tall) = drop(r, key, self.greasy);
        let net = shape.net(fine.net);
        let scale = r / shape.r * size.max(1e-3);
        let (seg, rings) = ((net.seg / fine.corners) as u32, (net.rings / fine.rings) as u32);
        let (sin, cos) = lean.to_radians().sin_cos();
        let turn = |p: V3| v3(p.x * cos + p.y * sin, p.y * cos - p.x * sin, p.z);
        let pull = Pull::new(self.drawn, r, key);
        let mut put = |i: usize| {
            let (p, n) = pull.on(Drop::upright(net.p[i]) / shape.r, Drop::upright(net.n[i]));
            let (p, n) = (turn(p) * shape.r, turn(n));
            m.push(at + v3(p.x, p.y, p.z * tall) * scale, v3(n.x, n.y, n.z / tall).norm(), [0.0; 2])
        };
        let base = put(0);
        for i in 1..=rings as usize {
            for j in 0..seg as usize {
                put(1 + (i * fine.rings - 1) * net.seg + j * fine.corners);
            }
        }
        let ring = |i: u32, j: u32| base + 1 + (i - 1) * seg + j % seg;
        for j in 0..seg {
            m.tri.push([base, ring(1, j + 1), ring(1, j)]);
            (1..rings).for_each(|i| m.quad(ring(i, j), ring(i, j + 1), ring(i + 1, j + 1), ring(i + 1, j)));
        }
        let back = m.push(v3(at.x, at.y, 0.0), -V3::Z, [0.0; 2]);
        for j in 0..seg {
            let p = m.p[ring(rings, j) as usize];
            m.push(v3(p.x, p.y, 0.0), -V3::Z, [0.0; 2]);
        }
        (0..seg).for_each(|j| m.tri.push([back, back + 1 + j, back + 1 + (j + 1) % seg]));
    }

    /// The running drop itself: a blunt head, and a thin wet tail that wavers
    /// and follows its way.
    fn body(&self, m: &mut Mesh, run: &Run) {
        const LONG: usize = 30;
        const ACROSS: usize = 11;
        const TAIL: f32 = 0.2;
        let (age, period) = (self.time - run.began, run.on.period);
        // There is nothing of it for a moment before and after another takes
        // over: the corners go from the end of one to the start of the next.
        let full = ((age - 0.1) / (period * GATHERS - 0.1)).clamp(0.0, 1.0);
        let r = run.r * full.powf(0.4) * smooth(period - 0.1, period - 0.2, age) + 1e-4;
        let front = run.front(self.time);
        // The faster, the longer.
        let speed = (front - run.front(self.time + 0.05)) / 0.05;
        let long = r * (3.0 + 8.0 * speed / (speed + 5.0));
        let base = m.p.len() as u32;
        for i in 0..=LONG {
            let u = i as f32 / LONG as f32;
            // Rings lie closer together towards the front.
            let back = long * (u * PI * 0.5).cos().max(0.0).powf(1.8);
            let y = front + back;
            let round = (1.0 - ((r - back).max(0.0) / r).powi(2)).max(0.0).sqrt();
            let behind = (back / r - 1.0).max(0.0);
            let tail = TAIL * (1.0 + 0.5 * smooth(0.0, 1.0, behind) * wander(run.key ^ 7, y / (0.7 * run.r)));
            let ends = smooth(0.0, 0.25, 1.0 - back / long).sqrt();
            let w = r * round * (tail + (1.0 - tail) * (-0.7 * behind * behind).exp()) * ends;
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

/// A small drop left on a track, number `k` of them, and until when it is there
/// unless another one runs down.
#[derive(Copy, Clone)]
struct Left {
    k: u32,
    at: V3,
    r: f32,
    until: f32,
}

impl Left {
    fn touches(&self, p: V3, r: f32) -> bool {
        (self.at - p).len() < (self.r + r) * 1.1
    }
}

/// Seconds in which a drop that clings has gathered again: a small one is there as
/// soon as it lands.
fn grows(r: f32) -> f32 {
    0.04 + GATHER * (r - 0.1).max(0.0)
}

/// Where a drop is on the pane, and by how many degrees it leans.
struct Place {
    at: V3,
    lean: f32,
}

/// The glass that a drop covers: all within `r` of the line from `at - along` to
/// `at + along`.
#[derive(Copy, Clone)]
struct Ground {
    at: V3,
    along: V3,
    r: f32,
}

impl Ground {
    /// Distance between the middle lines of two.
    fn gap(&self, other: &Ground) -> f32 {
        let d = other.at - self.at;
        let cross = |a: V3, b: V3| a.x * b.y - a.y * b.x;
        let turn = cross(self.along, other.along);
        if cross(d, other.along).abs() < turn.abs() && cross(d, self.along).abs() < turn.abs() {
            return 0.0;
        }
        // From the end `d + end` of the one to the line of the other.
        let off = |d: V3, end: V3, line: V3| {
            let p = d + end;
            let t = p.dot(line) / line.dot(line).max(1e-12);
            (p - line * t.clamp(-1.0, 1.0)).len()
        };
        let ends = [off(d, other.along, self.along), off(d, -other.along, self.along), off(-d, self.along, other.along), off(-d, -self.along, other.along)];
        ends.into_iter().fold(f32::INFINITY, f32::min)
    }
}

/// What the wind makes of a drop: `long` times as long, as much narrower and lower
/// that it holds the same water, by `narrow` narrower at its upper end than in the
/// middle, pinched there by `waist` as where two have met, and `bent` to a side;
/// all relative to its radius. Its rim holds on to the glass here and there:
/// `lobes` are the coefficients of two, three and four of them.
#[derive(Copy, Clone)]
struct Pull {
    long: f32,
    narrow: f32,
    waist: f32,
    bent: f32,
    lobes: [(f32, f32); 3],
}

/// How far the rim of the largest drops strays, relative to their radius, by the
/// number of lobes; that of the smallest is drawn round by its own tension.
const LOBES: [f32; 3] = [0.07, 0.03, 0.012];

impl Pull {
    fn new(drawn: f32, r: f32, key: u32) -> Pull {
        let u = |i: u32| unit(combine(key, 40 + i));
        let long = 1.0 + (Pull::longest(drawn) - 1.0) * u(0) * u(0);
        // A long one is held at its ends already.
        let much = (r / BIG).min(1.0).sqrt() / long;
        let lobe = |k: usize| {
            let (sin, cos) = (2.0 * PI * u(10 + k as u32)).sin_cos();
            let a = much * LOBES[k] * (0.4 + 1.2 * u(20 + k as u32));
            (a * cos, a * sin)
        };
        Pull {
            lobes: std::array::from_fn(lobe),
            long,
            narrow: drawn * (0.75 * u(1) - 0.25),
            waist: drawn * (long - 1.3).clamp(0.0, 0.4) * (1.6 * u(2) - 0.6).max(0.0),
            bent: drawn * (long - 1.0).min(1.0) * (u(3) - 0.5),
        }
    }

    fn longest(drawn: f32) -> f32 {
        1.0 + 1.7 * drawn
    }

    /// Half the length of its middle line, and how far it reaches beside that.
    fn reach(self) -> (f32, f32) {
        let wide = self.long.sqrt().recip() * (1.0 + 0.5 * self.narrow.abs()) + 0.5 * self.bent.abs();
        ((self.long - wide).max(0.0), wide)
    }

    /// Where the place `p` of a drop of radius 1 comes to, and its normal `n`.
    fn on(self, p: V3, n: V3) -> (V3, V3) {
        let (p, n) = self.pinned(p, n);
        let slim = self.long.sqrt().recip();
        let wide = slim * (1.0 - self.narrow * p.y + self.waist * (2.0 * p.y * p.y - 0.5));
        let along = p.x * slim * (4.0 * self.waist * p.y - self.narrow) + 2.0 * self.bent * p.y;
        let n = v3(n.x / wide, (n.y - along / wide * n.x) / self.long, n.z / slim);
        (v3(p.x * wide + self.bent * p.y * p.y, p.y * self.long, p.z * slim), n.norm())
    }

    /// The same with an uneven rim. The lobes are the real parts of a (x + iy)^k,
    /// even in the middle.
    fn pinned(self, p: V3, n: V3) -> (V3, V3) {
        let (mut much, mut dx, mut dy) = (1.0, 0.0, 0.0);
        let mut z = (p.x, p.y);
        for (k, (a, b)) in self.lobes.into_iter().enumerate() {
            let of = (k + 2) as f32;
            // The power before is the slope, but for the factor.
            dx += of * (a * z.0 - b * z.1);
            dy -= of * (a * z.1 + b * z.0);
            z = (z.0 * p.x - z.1 * p.y, z.0 * p.y + z.1 * p.x);
            much += a * z.0 - b * z.1;
        }
        // It moves p to p much: its slopes are much I + p (dx, dy).
        let push = (n.x * p.x + n.y * p.y) / (much + p.x * dx + p.y * dy);
        let n = v3((n.x - push * dx) / much, (n.y - push * dy) / much, n.z);
        (v3(p.x * much, p.y * much, p.z), n.norm())
    }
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
        Runnels { wide: 3.0, high: 9.0, thick: 1.0, big: BIG, runs: 1.0, wind: 0.0, greasy: 0.0, drawn: 0.0, detail: 1.0, time, seed: 3 }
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

    /// A drop that is gone from one picture to the next has been taken along: one
    /// that ran down was there.
    #[test]
    fn drops_go_only_where_one_runs() {
        let step = 1.0 / 24.0;
        let mut was = pane(0.0).mesh();
        let mut gone = 0;
        for k in 1..600 {
            let on = pane(k as f32 * step);
            let (now, tracks) = (on.mesh(), on.tracks());
            let wide = |m: &Mesh, t: [u32; 3]| {
                let q = t.map(|i| m.p[i as usize]);
                (q[1] - q[0]).cross(q[2] - q[0]).len()
            };
            for t in &now.tri {
                let (a, b) = (wide(&was, *t), wide(&now, *t));
                let p = was.p[t[0] as usize];
                // Those at the foot of the pane have run out of it.
                if a < 1e-5 || b > a * 0.3 || p.y < 0.7 {
                    continue;
                }
                gone += 1;
                let taken = tracks.iter().any(|t| {
                    let y = t.runs(on.time)[0].front(on.time);
                    (v3(t.x(y), y, 0.0) - p).len() < 1.6
                });
                assert!(taken, "at {} s one at {p:?} is gone by itself", on.time);
            }
            was = now;
        }
        assert!(gone > 100, "{gone}");
    }

    /// None of those that cling or were left lies over the one that gathers.
    #[test]
    fn what_gathers_takes_its_neighbours() {
        for k in 0..240 {
            let on = Runnels { wide: 5.0, runs: 3.0, big: 0.4, ..pane(k as f32 * 0.25) };
            let (settled, tracks) = (on.settled(), on.tracks());
            let left: Vec<_> = tracks.iter().map(|t| t.runs(on.time).map(|run| on.left(&run, &settled, &tracks))).collect();
            for (t, own) in tracks.iter().zip(&left) {
                let run = &t.runs(on.time)[0];
                // Full, and not yet on its way.
                if on.time - run.began < t.period * GATHERS || run.front(on.time) < t.top - 0.01 {
                    continue;
                }
                let middle = v3(t.x(t.top), t.top + run.r, 0.0);
                let over = |p: V3, r: f32| (p - middle).len() < run.r + 0.5 * r;
                for &(p, r, key) in settled.iter().filter(|(p, r, _)| over(*p, *r)) {
                    assert!(on.spared(t, own, p, r, key) < 0.01, "at {} s one of {r} cm at {p:?}", on.time);
                }
                for (o, left) in tracks.iter().zip(&left) {
                    for (p, r) in (0..LEFT).filter_map(|k| on.remains(o, left, k)) {
                        assert!(!over(p, r), "at {} s one left at {p:?}", on.time);
                    }
                }
            }
        }
    }

    /// A drop that wind has drawn out holds as much water, and its normals still
    /// stand on its surface.
    #[test]
    fn wind_draws_them_out() {
        let calm = Runnels { runs: 0.0, ..pane(0.0) };
        let blown = Runnels { drawn: 1.0, ..calm };
        let (a, b) = (calm.mesh(), blown.mesh());
        let water = |m: &Mesh| m.measure(&em_base::Xf::ID).0;
        assert!((water(&b) / water(&a) - 1.0).abs() < 0.06, "{} {}", water(&a), water(&b));
        let off = |m: &Mesh| {
            let some = (0..m.tri.len()).filter(|t| m.tri[*t].iter().all(|i| m.n[*i as usize].z > 0.3));
            let off: Vec<f32> = some.map(|t| {
                let n = m.tri[t].iter().map(|i| m.n[*i as usize]).fold(V3::ZERO, |a, b| a + b).norm();
                1.0 - n.dot(m.face_normal(t, 0.0).norm())
            }).collect();
            off.iter().sum::<f32>() / off.len() as f32
        };
        assert!(off(&b) < off(&a) + 0.02, "{} {}", off(&a), off(&b));
        let long = |k: u32| Pull::new(1.0, BIG, k).long;
        assert!((0..400).any(|k| long(k) > 2.4) && (0..400).filter(|k| long(*k) < 1.6).count() > 200);
    }

    /// However far they are drawn out, no two lie in each other.
    #[test]
    fn drawn_ones_keep_apart() {
        let blown = Runnels { wind: 25.0, drawn: 1.0, runs: 0.0, thick: 2.0, ..pane(0.0) };
        let on: Vec<Ground> = blown.settled().into_iter().map(|(p, r, key)| Ground { at: p, ..blown.ground(r, key) }).collect();
        // Looked at in many places along both lines.
        let along = |g: &Ground, k: i32| g.at + g.along * (k as f32 / 6.0);
        let far = |a: &Ground, b: &Ground| (0..169).map(|k| (along(a, k % 13 - 6) - along(b, k / 13 - 6)).len()).fold(f32::INFINITY, f32::min);
        let large: Vec<&Ground> = on.iter().filter(|g| g.r > 0.06).collect();
        assert!(large.len() > 60, "{}", large.len());
        for (i, a) in large.iter().enumerate() {
            for b in &large[..i] {
                assert!(far(a, b) > 1.1 * (a.r + b.r), "{:?} {:?}", a.at, b.at);
                assert!((far(a, b) - a.gap(b)).abs() < 0.12 * (a.along.len() + b.along.len()) + 1e-4);
            }
        }
    }

    /// The rim of a large one strays, that of a small one hardly; normals turn
    /// with the surface.
    #[test]
    fn rims_hold_on_to_the_glass() {
        let rim = |r: f32, k: u32| {
            let pull = Pull::new(0.0, r, k);
            let far = |i: u32| {
                let (sin, cos) = (i as f32 * PI / 12.0).sin_cos();
                pull.on(v3(cos, sin, 0.0), v3(cos, sin, 1.0).norm()).0.len()
            };
            (0..24).map(|i| (far(i) - 1.0).abs()).sum::<f32>() / 24.0
        };
        let mean = |r: f32| (0..200).map(|k| rim(r, k)).sum::<f32>() / 200.0;
        assert!((0.03..0.09).contains(&mean(BIG)) && mean(0.02) < 0.4 * mean(BIG), "{} {}", mean(BIG), mean(0.02));
        for k in 0..50 {
            let pull = Pull::new(1.0, BIG, k);
            // On a dome z = 1 - x² - y², whose normal is known.
            let on = |x: f32, y: f32| pull.on(v3(x, y, 1.0 - x * x - y * y), v3(2.0 * x, 2.0 * y, 1.0).norm());
            let e = 1e-2;
            let (_, n) = on(0.5, 0.3);
            for d in [on(0.5 + e, 0.3).0 - on(0.5 - e, 0.3).0, on(0.5, 0.3 + e).0 - on(0.5, 0.3 - e).0] {
                assert!(d.norm().dot(n).abs() < 5e-3, "{k}: {}", d.norm().dot(n));
            }
        }
    }

    /// None lies over another, however far it reaches, and each is where its foot
    /// is said to be.
    #[test]
    fn none_lies_over_another() {
        for (big, drawn) in [(BIG, 0.0), (0.44, 0.0), (0.44, 1.0)] {
            let on = Runnels { wide: 6.0, thick: 1.5, runs: 0.0, wind: -6.0, greasy: 0.86, big, drawn, ..pane(0.0) };
            let all = on.settled();
            let feet: Vec<Foot> = all.iter().map(|(p, r, key)| on.foot(*p, *r, *key)).collect();
            for (i, a) in feet.iter().enumerate() {
                let over = feet[..i].iter().position(|b| a.meets(b));
                assert!(over.is_none(), "{:?} {:?}", all[i], all[over.unwrap_or(0)]);
            }
            for (&(p, r, key), foot) in all.iter().zip(&feet).take(60) {
                let mut m = Mesh::default();
                on.bead(&mut m, Place { at: p, lean: on.lean(r, key) }, r, 1.0, key);
                let rim = m.p.iter().filter(|q| q.z < 1e-6).map(|q| (*q - p).len()).fold(0.0, f32::max);
                let far = foot.0.iter().map(|q| (*q - p).len()).fold(0.0, f32::max);
                assert!((rim * 1.06 / far - 1.0).abs() < 0.06 && far < FAR * Pull::longest(drawn) * r, "{rim} {far} {r}");
            }
        }
    }

    /// Where none run, all that have settled stay.
    #[test]
    fn a_calm_pane_is_still_and_full() {
        let calm = |time| Runnels { runs: 0.0, ..pane(time) };
        let (a, b) = (calm(1.0).mesh(), calm(9.0).mesh());
        assert!(a.p.iter().zip(&b.p).all(|(p, q)| (*p - *q).len() < 1e-6));
        let water = |m: &Mesh| m.measure(&em_base::Xf::ID).0;
        let settled = calm(1.0).settled().len();
        assert!(settled > 150, "{settled} drops");
        assert!(water(&a) > water(&pane(1.0).mesh()) * 0.8);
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
