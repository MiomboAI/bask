//! Cloth: a sheet of points whose threads do not stretch, which gives way to
//! shear and resists bending only a little.
//!
//! Every tick is cut into many small steps, each of which goes over all
//! constraints once; that converges better than many rounds in a large step
//! (Macklin et al., "Small steps in physics simulation", 2019).

use crate::bake::{Process, RATE};
use crate::breeze::{grip, Breeze};
use crate::layers::Layers;
use crate::points::{turn, Points};
use crate::sheet::Sheet;
use crate::{Grid, GRAVITY};
use em_base::simd::Mx8;
use em_base::{Fx8, V3x8, V3};
use std::sync::Arc;

/// Least and most steps per tick. The stretch that remains goes with their
/// inverse square.
const STEPS: [f32; 2] = [20.0, 50.0];
/// For a cloth of which nobody sees how it comes down: the share of its speed
/// that it loses in every tick, and how often its layers are kept apart. In a
/// heap that is pushed at every other step they boil, and get through each
/// other.
const HASTE: (f32, usize) = (0.08, 1);
/// Ticks over which layers that press on each other tremble.
const TREMBLE: usize = 8;
/// Resistance to shear in g/s^2; threads turn against each other easily.
const SHEAR: f32 = 3e4;
/// Share of the speed that threads rubbing on threads take per second.
const LOSS: f32 = 1.0;
/// Friction on things.
const RUB: f32 = 0.45;
/// How far points stay off things, in steps of the net.
pub const OFF: f32 = 0.3;
/// Layers of the cloth are kept apart every so many steps.
const PARTED: usize = 2;
/// How far, in steps of the net, a ripple may run in a step of time, and how
/// far before the air takes notice.
const RUNS: f32 = 0.6;
const HOLDS: f32 = 1.5;
/// How far the cloth itself goes before it is somewhere else than expected.
const TURNS: f32 = 2.0;
/// Slower than this, in cm/s, a cloth has come to rest.
const CALM: f32 = 0.05;

#[derive(Clone)]
pub struct Cloth {
    pub sheet: Sheet,
    ground: Option<Arc<Grid>>,
    air: Breeze,
    p: Points,
    was: Points,
    v: Points,
    /// The sheet turned over, for what goes on between columns.
    over: Points,
    /// Inverse masses, 0 for points that are held; the same turned over.
    w: [Vec<f32>; 2],
    /// Which way the cloth faces, how fast the air comes at it from there
    /// and how soon it goes along with it, in cm/s and 1/s, for a tick.
    face: Points,
    blown: Vec<f32>,
    grip: Vec<f32>,
    /// How far each point lies off the middle between its neighbours above
    /// and below, and between those on both sides, where the creases have it
    /// their way: in cm, and as vectors for the pose it is in. The vectors
    /// for the columns are turned over.
    crease: [Vec<f32>; 2],
    bent: [Points; 2],
    /// Points close to something: the way out, and how far along it to be.
    near: Vec<(u32, V3, f32)>,
    links: Vec<Link>,
    layers: Layers,
    /// Steps a tick that its stiffness asks for.
    steps: f32,
    /// Share of the speed that it loses in every tick while it settles, and
    /// steps from one parting of its layers to the next.
    drag: f32,
    parted: usize,
    time: f32,
}

impl Cloth {
    pub fn new(sheet: Sheet, ground: Option<Arc<Grid>>, air: Breeze) -> Cloth {
        let count = sheet.n[0] * sheet.n[1];
        let [across, down] = sheet.n;
        assert!(across % 8 == 0 && down % 8 == 0 && count > 0);
        assert!(sheet.start.len() == count && sheet.heavy.len() == count && sheet.relief.len() == count);
        let mass = (sheet.fabric.weight + air.load) * sheet.h * sheet.h;
        // So many that a single pass can hold up its stiffness.
        let most = 6.0 * sheet.fabric.stiff / (sheet.h * sheet.h * mass);
        let crease = |step: usize, inner: &dyn Fn(usize) -> bool| -> Vec<f32> {
            let r = &sheet.relief;
            (0..count).map(|k| if inner(k) { r[k - step] + r[k + step] - 2.0 * r[k] } else { 0.0 }).collect()
        };
        let (still, p) = (Points::new(&vec![V3::ZERO; count]), Points::new(&sheet.start));
        let mut w: Vec<f32> = sheet.heavy.iter().map(|heavy| 1.0 / (heavy * mass)).collect();
        w.extend([0.0; 8]);
        let mut turned = vec![0.0; w.len()];
        turn(&w, sheet.n, &mut turned);
        Cloth {
            crease: [
                crease(across, &|k| k >= across && k + across < count),
                crease(1, &|k| k % across > 0 && k % across + 1 < across),
            ],
            bent: [still.clone(), still.clone()],
            steps: most.sqrt() / RATE,
            drag: 0.0,
            parted: PARTED,
            was: p.clone(),
            p,
            v: still.clone(),
            over: still.clone(),
            face: still,
            blown: vec![0.0; count],
            grip: vec![0.0; count],
            w: [w, turned],
            near: vec![],
            links: vec![],
            layers: Layers::new(sheet.n, sheet.h),
            sheet,
            ground,
            air,
            time: 0.0,
        }
    }

    /// What it lies on or hangs against.
    pub fn ground(&self) -> Option<&Grid> {
        self.ground.as_deref()
    }

    /// Spend less on it: only how it lies in the end is seen.
    pub fn hasten(&mut self) {
        (self.drag, self.parted) = HASTE;
    }

    /// Nothing holds any of it from here on.
    pub fn let_go(&mut self) {
        let mass = (self.sheet.fabric.weight + self.air.load) * self.sheet.h * self.sheet.h;
        let count = self.sheet.heavy.len();
        self.w.iter_mut().flat_map(|w| &mut w[..count]).filter(|w| **w == 0.0).for_each(|w| *w = 1.0 / mass);
    }

    /// Where its points are on average while its layers tremble, and off the
    /// ground if they were pressed into it.
    pub fn stilled(&mut self) -> Vec<V3> {
        let mut sum = self.state();
        for _ in 1..TREMBLE {
            self.tick();
            sum.iter_mut().zip(self.p.iter()).for_each(|(s, p)| *s += p);
        }
        let off = OFF * self.sheet.h;
        let out = |p: V3| match self.ground.as_ref().map(|g| g.sample(p)) {
            Some((d, n)) if d < off => p + n.norm() * (off - d),
            _ => p,
        };
        sum.into_iter().map(|s| out(s / TREMBLE as f32)).collect()
    }

    /// Let it come to rest: for `seconds` at most, the last third of them ever
    /// slower.
    pub fn settle(&mut self, seconds: f32) {
        let ticks = (seconds * RATE) as usize;
        for k in 0..ticks {
            self.tick();
            if self.fastest() < CALM {
                break;
            }
            let late = (3.0 * k as f32 / ticks as f32 - 2.0).max(0.0);
            let keeps = 1.0 - self.drag.max(0.25 * late);
            (0..self.v.len()).step_by(8).for_each(|i| self.v.store(i, self.v.load(i) * keeps));
        }
    }

    /// The greatest speed of any point.
    fn fastest(&self) -> f32 {
        self.v.iter().map(|v| v.len2()).fold(0.0, f32::max).sqrt()
    }

    /// Creases and the push of the air on every point as they are now.
    fn blow(&mut self) {
        let [across, down] = self.sheet.n;
        let mass = self.sheet.fabric.weight + self.air.load;
        let p = &self.p;
        for k in (0..p.len()).step_by(8) {
            let (i, j) = (k % across, k / across);
            // Those on both sides; on the edge a point is its own neighbour.
            let left = if i > 0 { p.load(k - 1) } else { V3x8::from_lanes(|l| p.get(k + l.max(1) - 1)) };
            let right = if i + 8 < across { p.load(k + 1) } else { V3x8::from_lanes(|l| p.get(k + (l + 1).min(7))) };
            let above = p.load(if j > 0 { k - across } else { k });
            let below = p.load(if j + 1 < down { k + across } else { k });
            let n = (below - above).cross(right - left).norm();
            self.face.store(k, n);
            self.bent[0].store(k, n * Fx8::load(&self.crease[0][k..k + 8]));
            self.over.store(k, n * Fx8::load(&self.crease[1][k..k + 8]));
            let air = self.air.at(p.load(k));
            let flow = air - self.v.load(k);
            air.dot(n).store(&mut self.blown[k..k + 8]);
            (grip(flow, n) / mass).store(&mut self.grip[k..k + 8]);
        }
        self.over.turn([across, down], &mut self.bent[1]);
    }

    /// Find the points that something solid is in reach of.
    fn feel(&mut self) {
        self.near.clear();
        let Some(ground) = &self.ground else { return };
        let off = OFF * self.sheet.h;
        for (k, (p, v)) in self.p.iter().zip(self.v.iter()).enumerate() {
            let (d, n) = ground.sample(p);
            if d < off + self.sheet.h + v.len() / RATE && self.w[0][k] > 0.0 {
                let n = n.norm();
                self.near.push((k as u32, n, p.dot(n) - d + off));
            }
        }
    }

    fn step(&mut self, dt: f32, k: usize) {
        let fabric = self.sheet.fabric;
        let falls = V3x8::splat(V3::Y * (-GRAVITY * dt * fabric.weight / (fabric.weight + self.air.load)));
        for i in (0..self.p.len()).step_by(8) {
            let some = i..i + 8;
            let free = Fx8::zero().lt(Fx8::load(&self.w[0][some.clone()]));
            let (n, p) = (self.face.load(i), self.p.load(i));
            let v = self.v.load(i) + falls;
            // The air has its way only as far as the time allows.
            let grip = Fx8::load(&self.grip[some.clone()]) * dt;
            let v = v + n * ((Fx8::load(&self.blown[some]) - v.dot(n)) * grip / (grip + 1.0));
            self.was.store(i, p);
            self.p.store(i, p + v * free.select(Fx8::splat(dt), Fx8::zero()));
        }
        let [across, down] = self.sheet.n;
        let h = self.sheet.h;
        let soft = |stiffness: f32| 1.0 / (stiffness * dt * dt);
        // Bending of a cell: half its stiffness times curvature squared.
        let bend = soft(fabric.stiff / (h * h));
        self.p.turn([across, down], &mut self.over);
        let mut columns = Rows { p: &mut self.over, w: &self.w[1], wide: down };
        columns.straighten(&self.bent[1], bend);
        columns.tighten(h, &mut self.links);
        self.over.turn([down, across], &mut self.p);
        let mut rows = Rows { p: &mut self.p, w: &self.w[0], wide: across };
        rows.straighten(&self.bent[0], bend);
        rows.pull([0, 1], h * std::f32::consts::SQRT_2, soft(SHEAR));
        rows.pull([1, 0], h * std::f32::consts::SQRT_2, soft(SHEAR));
        rows.tighten(h, &mut self.links);
        if k % self.parted == 0 {
            self.layers.part(&mut self.p, &mut self.was, &self.w[0]);
        }
        for &(i, n, high) in &self.near {
            let i = i as usize;
            let deep = high - self.p.get(i).dot(n);
            if deep > 0.0 {
                let p = self.p.get(i) + n * deep;
                // Friction holds what the pressure lets it hold.
                let way = p - self.was.get(i);
                let slide = way - n * way.dot(n);
                self.p.set(i, p - slide * (RUB * deep / slide.len().max(1e-9)).min(1.0));
            }
        }
        let keep = (1.0 - LOSS * dt) / dt;
        for i in (0..self.p.len()).step_by(8) {
            self.v.store(i, (self.p.load(i) - self.was.load(i)) * keep);
        }
    }
}

impl Process for Cloth {
    type State = Vec<V3>;

    fn state(&self) -> Vec<V3> {
        self.p.iter().collect()
    }

    fn tick(&mut self) {
        self.air.tick(self.time);
        self.feel();
        // Ripples run along with the wind, and not too far in a step.
        let runs = self.air.speed() / (RATE * RUNS * self.sheet.h);
        let steps = self.steps.max(runs).clamp(STEPS[0], STEPS[1]).ceil();
        let dt = 1.0 / (RATE * steps);
        // Steps until something that changes at `speed` has moved by `way`.
        let every = |way: f32, speed: f32| (way * self.sheet.h / (speed * dt).max(1e-9)).max(1.0) as usize;
        let usual = (self.v.iter().map(|v| v.len2()).sum::<f32>() / self.v.len() as f32).sqrt();
        let looks = every(TURNS, usual);
        let blows = every(HOLDS, self.air.speed());
        for k in 0..steps as usize {
            if k % blows == 0 {
                self.blow();
            }
            if k % looks == 0 {
                self.layers.look(&self.p, &self.v, &self.face, looks.min(steps as usize - k) as f32 * dt);
            }
            self.step(dt, k);
        }
        self.time += 1.0 / RATE;
    }
}

/// Rows of points and what holds each row to the next. Rows that share no
/// points are taken together, every other or every third one, and then those
/// between them. Taken one after the other they would pass every push on
/// along the sheet, faster than it can answer: like a whip, that feeds the
/// waves running the same way until the cloth boils.
struct Rows<'a> {
    p: &'a mut Points,
    w: &'a [f32],
    /// Points in a row.
    wide: usize,
}

/// One link of eight threads on the way through `Rows::tighten`.
#[derive(Copy, Clone)]
struct Link {
    /// Its direction.
    way: V3x8,
    /// How hard it has to pull if the thread ended there, and how much of
    /// what the next one pulls it has to add.
    pull: Fx8,
    adds: Fx8,
}

impl Rows<'_> {
    /// Bring every point `rest` apart from the one in the next row, along the
    /// whole length of the threads at once. Links share the points between
    /// them, so their pulls follow from a system with three diagonals; that
    /// carries the weight of a curtain to its rail in one go, where links
    /// taken one by one would let it sag.
    fn tighten(&mut self, rest: f32, links: &mut Vec<Link>) {
        let wide = self.wide;
        let none = Link { way: V3x8::splat(V3::ZERO), pull: Fx8::zero(), adds: Fx8::zero() };
        for i in (0..wide).step_by(8) {
            links.clear();
            let (mut p, mut w) = (self.p.load(i), Fx8::load(&self.w[i..i + 8]));
            // `gives`: how far the link before gives way to a pull.
            let (mut last, mut gives) = (none, Fx8::splat(1.0));
            for at in (i + wide..self.p.len()).step_by(wide) {
                let (q, u) = (self.p.load(at), Fx8::load(&self.w[at..at + 8]));
                let d = q - p;
                let len = d.len();
                let way = d / len.max(Fx8::splat(1e-9));
                let shared = w * last.way.dot(way);
                last.adds = shared / gives;
                if at > i + wide {
                    links.push(last);
                }
                gives = (w + u - shared * last.adds).max(Fx8::splat(1e-9));
                last = Link { way, pull: (len - rest + shared * last.pull) / gives, adds: Fx8::zero() };
                (p, w) = (q, u);
            }
            // Back up, now that the pull of the last one is known.
            let (mut at, mut after) = (self.p.len() - wide + i, none);
            links.push(last);
            for link in links.iter().rev() {
                let link = Link { pull: link.pull + link.adds * after.pull, ..*link };
                let w = Fx8::load(&self.w[at..at + 8]);
                self.p.store(at, self.p.load(at) + (after.way * after.pull - link.way * link.pull) * w);
                (at, after) = (at - wide, link);
            }
            self.p.store(i, self.p.load(i) + after.way * after.pull * Fx8::load(&self.w[i..i + 8]));
        }
    }

    /// Bring points `rest` apart from those in the next row that are `shift`
    /// further on than they are: one of the two numbers is 1 for a slanting
    /// thread. Threads that give way are met by `soft`, the inverse of their
    /// stiffness: what a pass changes is then just what their pull would in
    /// a step, but never more than it takes.
    fn pull(&mut self, shift: [usize; 2], rest: f32, soft: f32) {
        let wide = self.wide;
        let some = wide - shift[0].max(shift[1]);
        let rows = |first: usize| (first * wide..self.p.len() - wide).step_by(2 * wide);
        for row in rows(0).chain(rows(1)) {
            for i in (row..row + some).step_by(8) {
                let (a, b) = (i + shift[0], i + wide + shift[1]);
                let (p, q) = (self.p.load(a), self.p.load(b));
                let (wp, wq) = (Fx8::load(&self.w[a..a + 8]), Fx8::load(&self.w[b..b + 8]));
                let d = q - p;
                let len = d.len();
                let s = (len - rest) / (len * (wp + wq).max(Fx8::splat(soft)) + 1e-9);
                // A slanting thread less than there are points in the row.
                let s = Mx8::first(row + some - i).select(s, Fx8::zero());
                self.p.store(a, p + d * (s * wp));
                self.p.store(b, q - d * (s * wq));
            }
        }
    }

    /// Take the bend out of each point and those next to it in the rows
    /// before and after, down to what is `bent` for good.
    fn straighten(&mut self, bent: &Points, soft: f32) {
        let wide = self.wide;
        let rows = |first: usize| (first * wide..self.p.len() - wide).step_by(3 * wide);
        for row in rows(1).chain(rows(2)).chain(rows(3)) {
            for i in (row..row + wide).step_by(8) {
                let at = [i - wide, i, i + wide];
                let [p, q, r] = at.map(|i| self.p.load(i));
                let [wp, wq, wr] = at.map(|i| Fx8::load(&self.w[i..i + 8]));
                let s = (wp + wq * 4.0 + wr).max(Fx8::splat(soft)).recip();
                let bow = (p + r - q * 2.0 - bent.load(i)) * s;
                self.p.store(at[0], p - bow * wp);
                self.p.store(at[1], q + bow * (wq * 2.0));
                self.p.store(at[2], r - bow * wr);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdf::distance;
    use crate::sheet::Fabric;
    use crate::Bake;
    use em_base::{v3, Aabb, Xf};
    use em_geo::{shapes, Bvh8};

    const COTTON: Fabric = Fabric { weight: 0.015, stiff: 50.0 };

    /// Lying flat at a height, its middle over the origin.
    fn flat(fabric: Fabric, n: [usize; 2], h: f32, y: f32) -> Sheet {
        let mut s = Sheet::flat(fabric, n, h);
        s.start.iter_mut().for_each(|p| p.y = y);
        s
    }

    /// Mean and largest stretch of the threads.
    fn stretch(c: &Cloth) -> (f32, f32) {
        let [across, down] = c.sheet.n;
        let all = (0..across * down).flat_map(|k| {
            let right = (k % across + 1 < across).then_some(k + 1);
            let below = (k / across + 1 < down).then_some(k + across);
            [right, below].into_iter().flatten().map(move |o| (k, o))
        });
        let all: Vec<f32> = all.map(|(a, b)| (c.p.get(a) - c.p.get(b)).len() / c.sheet.h - 1.0).collect();
        (all.iter().sum::<f32>() / all.len() as f32, all.iter().copied().fold(0.0, f32::max))
    }

    /// How often a thread goes through the cloth elsewhere.
    fn tangles(c: &Cloth) -> usize {
        let [across, down] = c.sheet.n;
        let p: Vec<V3> = c.p.iter().collect();
        let cells = (0..across * (down - 1)).filter(|k| k % across + 1 < across);
        let faces: Vec<[usize; 3]> = cells.flat_map(|k| [[k, k + 1, k + across], [k + 1, k + across + 1, k + across]]).collect();
        let boxes: Vec<Aabb> = faces.iter().map(|f| f.iter().fold(Aabb::EMPTY, |mut b, &k| {
            b.grow(p[k]);
            b
        })).collect();
        let mut packs = vec![];
        let tree = Bvh8::build(&boxes, 4, |some| {
            packs.push(some.to_vec());
            packs.len() as u32 - 1
        });
        let threads = (0..p.len()).flat_map(|k| {
            let right = (k % across + 1 < across).then_some(k + 1);
            let below = (k + across < p.len()).then_some(k + across);
            [right, below].into_iter().flatten().map(move |o| (k, o))
        });
        threads.map(|(a, b)| {
            let mut hits = 0;
            tree.near((p[a] + p[b]) * 0.5, 0.6 * c.sheet.h, |pack| {
                for &f in &packs[pack as usize] {
                    let f = faces[f as usize];
                    let [x, y, z] = f.map(|k| p[k]);
                    let n = (y - x).cross(z - x);
                    let (da, db) = ((p[a] - x).dot(n), (p[b] - x).dot(n));
                    if f.contains(&a) || f.contains(&b) || (da > 0.0) == (db > 0.0) {
                        continue;
                    }
                    let q = p[a] + (p[b] - p[a]) * (da / (da - db));
                    let inside = [(x, y), (y, z), (z, x)].iter().all(|(s, t)| (*t - *s).cross(q - *s).dot(n) > 0.0);
                    hits += inside as usize;
                }
            });
            hits
        }).sum()
    }

    #[test]
    fn a_strip_bends_under_its_weight_as_textile_labs_measure_it() {
        // Peirce 1930: the tip of a strip that sticks out by twice the
        // bending length, the cube root of stiffness over weight, hangs 41.5
        // degrees below the edge.
        let fabric = Fabric { weight: 0.02, stiff: 400.0 };
        let length = 2.0 * (fabric.stiff / (fabric.weight * GRAVITY)).cbrt();
        let (n, h) = ([8, 32], 0.5);
        let mut s = flat(fabric, n, h, 0.0);
        // The rest beyond what sticks out is clamped.
        let out = (length / h).round() as usize;
        (0..n[0] * (n[1] - out)).for_each(|k| s.heavy[k] = f32::INFINITY);
        let mut c = Cloth::new(s, None, Breeze::still());
        c.settle(3.0);
        let (edge, tip) = (c.p.get((n[1] - out - 1) * n[0] + 3), c.p.get((n[1] - 1) * n[0] + 3));
        let angle = (edge.y - tip.y).atan2(tip.z - edge.z).to_degrees();
        assert!((angle - 41.5).abs() < 5.0, "{angle} degrees at {length} cm");
    }

    #[test]
    fn a_cloth_hangs_off_a_box_without_stretching_or_sinking_in() {
        let b = shapes::rounded_box(v3(20.0, 10.0, 20.0), 0.4, 3);
        let floor = shapes::plane(200.0, 200.0);
        let region = Aabb::new(v3(-30.0, -1.0, -30.0), v3(30.0, 14.0, 30.0));
        let ground = Arc::new(distance(&[(&b, Xf::ID), (&floor, Xf::ID)], region, 0.4, 2.0));
        let mut c = Cloth::new(flat(COTTON, [48, 48], 0.8, 11.0), Some(ground.clone()), Breeze::still());
        c.settle(3.0);
        let least = c.p.iter().map(|p| ground.sample(p).0).fold(f32::INFINITY, f32::min);
        assert!(least > 0.1, "{least} cm off");
        let (low, high) = c.p.iter().fold((99f32, 0f32), |(a, b), p| (a.min(p.y), b.max(p.y)));
        assert!(low < 3.0 && high < 11.5, "{low} to {high}");
        let (mean, most) = stretch(&c);
        assert!(mean < 0.01 && most < 0.1, "{mean} {most}");
    }

    #[test]
    fn in_haste_a_cloth_that_is_let_go_comes_down_in_less_time() {
        let floor = shapes::plane(200.0, 200.0);
        let region = Aabb::new(v3(-20.0, -1.0, -20.0), v3(20.0, 30.0, 20.0));
        let ground = Arc::new(distance(&[(&floor, Xf::ID)], region, 0.6, 2.5));
        let mut s = Sheet::flat(COTTON, [24, 32], 0.8);
        s.hold(v3(3.0, 16.0, -2.0));
        let mut c = Cloth::new(s, Some(ground), Breeze::still());
        c.hasten();
        c.settle(0.5);
        let high = |c: &Cloth| c.p.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!(high(&c) > 15.0, "{}", high(&c));
        c.let_go();
        c.settle(1.3);
        let p = c.stilled();
        assert!(p.iter().all(|p| p.y > 0.0 && p.y < 8.0), "{}", high(&c));
        assert!(stretch(&c).0 < 0.03, "{:?}", stretch(&c));
        // It lies in a heap, and does not boil there.
        let speed = c.v.iter().map(|v| v.len()).sum::<f32>() / c.v.len() as f32;
        assert!(speed < 2.0, "{speed} cm/s on average");
    }

    #[test]
    fn a_falling_strip_folds_and_its_layers_stay_apart() {
        let floor = shapes::plane(200.0, 200.0);
        let region = Aabb::new(v3(-20.0, -1.0, -20.0), v3(20.0, 6.0, 20.0));
        let ground = Arc::new(distance(&[(&floor, Xf::ID)], region, 0.4, 2.0));
        let mut s = flat(COTTON, [16, 48], 0.5, 0.0);
        // Upright, with a slight wave that decides where it buckles.
        for k in 0..s.start.len() {
            let (i, j) = ((k % 16) as f32, (k / 16) as f32);
            s.start[k] = v3(i * 0.5, 1.0 + j * 0.5, 0.3 * (j * 0.5).sin());
        }
        let mut c = Cloth::new(s, Some(ground), Breeze::still());
        c.settle(3.0);
        let high = c.p.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!(high < 6.0, "still {high} cm high");
        let mut least = f32::INFINITY;
        for (i, a) in c.p.iter().enumerate() {
            for (j, b) in c.p.iter().enumerate().skip(i + 1) {
                // Around a tight crease some points are close by nature.
                if (i / 16).abs_diff(j / 16) > 6 {
                    least = least.min((a - b).len());
                }
            }
        }
        assert!(least > 0.3 && tangles(&c) == 0, "{least} cm between layers");
    }

    /// Numbers from 0 to 1 that look like chance.
    fn draws(mut seed: f32) -> impl FnMut() -> f32 {
        move || {
            seed += 1.0;
            (seed * 0.618).fract()
        }
    }

    /// Cloth that goes on from a moment kept on the way hangs as after one run, bit for bit.
    #[test]
    fn moments_in_any_order_are_those_of_one_run() {
        let flag = || {
            let mut s = Sheet::flat(COTTON, [40, 24], 2.0);
            s.hoist();
            Cloth::new(s, None, Breeze::new(Arc::new(|_| V3::X * 400.0), 0.3, 50.0))
        };
        let (mut jumps, mut straight) = (Bake::brief(8, flag()), Bake::new(flag()));
        let bits = |(a, b, f): (&Vec<V3>, &Vec<V3>, f32)| {
            let of = |p: &V3| [p.x, p.y, p.z].map(f32::to_bits);
            (a.iter().map(of).collect::<Vec<_>>(), b.iter().map(of).collect::<Vec<_>>(), f)
        };
        for t in [3.5, 1.5, 4.5, 0.75] {
            assert!(bits(jumps.at(t)) == bits(straight.at(t)), "another at {t} s");
        }
    }

    #[test]
    fn a_flag_flies_in_the_wind_and_droops_without() {
        let end = |speed: f32| {
            let mut s = Sheet::flat(COTTON, [72, 48], 1.0);
            s.hoist();
            let mut c = Cloth::new(s, None, Breeze::new(Arc::new(move |_| V3::X * speed), 0.3, 50.0));
            (0..120).for_each(|_| c.tick());
            // Where the middle of the free edge is for a second, on average.
            let end = (0..60).map(|_| {
                c.tick();
                c.p.get(24 * 72 + 71) / 60.0
            });
            let end = end.fold(V3::ZERO, |a, p| a + p);
            let (mean, most) = stretch(&c);
            assert!(mean < 0.005 && most < 0.4, "stretched by {mean}, at most {most}");
            end
        };
        let (light, fresh) = (end(100.0), end(700.0));
        assert!(light.y < -10.0 && fresh.y > 5.0 && fresh.x > 50.0, "{light:?} {fresh:?}");
    }

    #[test]
    fn a_wavy_sheet_calms_down_while_it_falls() {
        // Threads that are pulled straight row after row pump up waves.
        let mut s = Sheet::flat(COTTON, [48, 48], 0.3);
        s.wave(1.0, draws(3.0));
        let mut c = Cloth::new(s, None, Breeze::still());
        (0..40).for_each(|_| c.tick());
        let mean = c.v.iter().fold(V3::ZERO, |a, v| a + v) / c.v.len() as f32;
        let own = (c.v.iter().map(|v| (v - mean).len2()).sum::<f32>() / c.v.len() as f32).sqrt();
        assert!(own < 10.0 && stretch(&c).1 < 0.05, "{own} cm/s, {:?}", stretch(&c));
    }

    #[test]
    fn a_rumpled_napkin_comes_to_rest_without_going_through_itself() {
        let floor = shapes::plane(200.0, 200.0);
        let region = Aabb::new(v3(-20.0, -1.0, -20.0), v3(20.0, 6.0, 20.0));
        let ground = Arc::new(distance(&[(&floor, Xf::ID)], region, 0.25, 0.8));
        let mut s = Sheet::flat(COTTON, [64, 64], 0.4);
        s.crease(2.0, 7.0);
        s.wave(1.0, draws(5.0));
        s.start.iter_mut().for_each(|p| p.y += 3.0);
        let mut c = Cloth::new(s, Some(ground), Breeze::still());
        c.settle(1.5);
        let high = c.p.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!(c.fastest() < 0.5 && tangles(&c) == 0, "{} cm/s", c.fastest());
        assert!((0.5..4.0).contains(&high), "{high} cm high");
    }
}
