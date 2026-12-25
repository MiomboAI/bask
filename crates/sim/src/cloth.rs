//! Cloth: a sheet of points whose threads do not stretch, which gives way to
//! shear and resists bending only a little.
//!
//! Every tick is cut into many small steps, each of which goes over all
//! constraints once; that converges better than many rounds in a large step
//! (Macklin et al., "Small steps in physics simulation", 2019).

use crate::bake::{Process, RATE};
use crate::layers::{Layers, MARGIN};
use crate::points::{turn, Points};
use crate::sheet::Sheet;
use crate::{Grid, GRAVITY};
use em_base::simd::Mx8;
use em_base::{Fx8, V3};
use std::sync::Arc;

/// Least and most steps per tick. The stretch that remains goes with their
/// inverse square.
const STEPS: [f32; 2] = [20.0, 50.0];
/// Resistance to shear in g/s^2; threads turn against each other easily.
const SHEAR: f32 = 3e4;
/// Air that has to move along with a cloth, g/cm^2.
const AIR: f32 = 0.003;
/// Half the density of air times the drag of a plate, g/cm^3.
const DRAG: f32 = 0.5 * 0.0012 * 1.2;
/// Share of the speed that threads rubbing on threads take per second.
const LOSS: f32 = 1.0;
/// Friction on things.
const RUB: f32 = 0.45;
/// How far points stay off things, in steps of the net.
pub const OFF: f32 = 0.3;
/// Layers of the cloth are kept apart every so many steps.
const PARTED: usize = 2;
/// Slower than this, in cm/s, a cloth has come to rest.
const CALM: f32 = 0.05;

/// Moves the air: cm/s at a place and time.
pub type Wind = Box<dyn Fn(V3, f32) -> V3 + Send>;

pub struct Cloth {
    pub sheet: Sheet,
    ground: Option<Arc<Grid>>,
    wind: Option<Wind>,
    p: Points,
    was: Points,
    v: Points,
    /// The sheet turned over, for what goes on between columns.
    over: Points,
    /// Inverse masses, 0 for points that are held; the same turned over.
    w: [Vec<f32>; 2],
    /// What pulls and pushes from outside during a tick, cm/s^2.
    pull: Points,
    /// How far each point lies off the middle between its neighbours above
    /// and below, and between those on both sides, where the creases have it
    /// their way: in cm, and as vectors for the pose it is in. The vectors
    /// for the columns are turned over.
    crease: [Vec<f32>; 2],
    bent: [Points; 2],
    /// Points close to something: the way out, and how far along it to be.
    near: Vec<(u32, V3, f32)>,
    layers: Layers,
    steps: usize,
    time: f32,
}

impl Cloth {
    pub fn new(sheet: Sheet, ground: Option<Arc<Grid>>, wind: Option<Wind>) -> Cloth {
        let count = sheet.n[0] * sheet.n[1];
        let [across, down] = sheet.n;
        assert!(across % 8 == 0 && down % 8 == 0 && count > 0);
        assert!(sheet.start.len() == count && sheet.held.len() == count && sheet.relief.len() == count);
        let mass = (sheet.fabric.weight + AIR) * sheet.h * sheet.h;
        // So many that a single pass can hold up its stiffness.
        let most = 6.0 * sheet.fabric.stiff / (sheet.h * sheet.h * mass);
        let crease = |step: usize, inner: &dyn Fn(usize) -> bool| -> Vec<f32> {
            let r = &sheet.relief;
            (0..count).map(|k| if inner(k) { r[k - step] + r[k + step] - 2.0 * r[k] } else { 0.0 }).collect()
        };
        let (still, p) = (Points::new(&vec![V3::ZERO; count]), Points::new(&sheet.start));
        let mut w: Vec<f32> = sheet.held.iter().map(|&h| if h { 0.0 } else { 1.0 / mass }).collect();
        w.extend([0.0; 8]);
        let mut turned = vec![0.0; w.len()];
        turn(&w, sheet.n, &mut turned);
        Cloth {
            crease: [
                crease(across, &|k| k >= across && k + across < count),
                crease(1, &|k| k % across > 0 && k % across + 1 < across),
            ],
            bent: [still.clone(), still.clone()],
            steps: (most.sqrt() / RATE).clamp(STEPS[0], STEPS[1]).ceil() as usize,
            was: p.clone(),
            p,
            v: still.clone(),
            over: still.clone(),
            pull: still,
            w: [w, turned],
            near: vec![],
            layers: Layers::new(sheet.n, sheet.h),
            sheet,
            ground,
            wind,
            time: 0.0,
        }
    }

    /// Let it come to rest: for `seconds` at most, the last third of them ever
    /// slower.
    pub fn settle(&mut self, seconds: f32) {
        let ticks = (seconds * RATE) as usize;
        for k in 0..ticks {
            self.tick();
            if self.fastest(V3::ZERO) < CALM {
                break;
            }
            let late = (3.0 * k as f32 / ticks as f32 - 2.0).max(0.0);
            (0..self.v.len()).step_by(8).for_each(|i| self.v.store(i, self.v.load(i) * (1.0 - 0.25 * late)));
        }
    }

    /// The greatest speed of any point against something that moves at `v`.
    fn fastest(&self, v: V3) -> f32 {
        self.v.iter().map(|own| (own - v).len2()).fold(0.0, f32::max).sqrt()
    }

    /// Weight, creases and the push of the air on every point, for a tick.
    fn blow(&mut self) {
        let [across, down] = self.sheet.n;
        let mass = self.sheet.fabric.weight + AIR;
        let weight = V3::Y * (-GRAVITY * self.sheet.fabric.weight / mass);
        let p = &self.p;
        for k in 0..p.len() {
            let (i, j) = (k % across, k / across);
            let u = p.get(if i + 1 < across { k + 1 } else { k }) - p.get(if i > 0 { k - 1 } else { k });
            let w = p.get(if j + 1 < down { k + across } else { k }) - p.get(if j > 0 { k - across } else { k });
            let n = w.cross(u).norm();
            self.bent[0].set(k, n * self.crease[0][k]);
            self.bent[1].set(i * down + j, n * self.crease[1][k]);
            if self.sheet.held[k] {
                continue;
            }
            let air = self.wind.as_ref().map_or(V3::ZERO, |f| f(p.get(k), self.time));
            let flow = (air - self.v.get(k)).dot(n);
            // No more than it takes to go along with the air.
            self.pull.set(k, weight + n * ((DRAG * flow.abs() / mass).min(0.5 * RATE) * flow));
        }
    }

    /// Find the points that something solid is in reach of.
    fn feel(&mut self) {
        self.near.clear();
        let Some(ground) = &self.ground else { return };
        let off = OFF * self.sheet.h;
        for (k, (p, v)) in self.p.iter().zip(self.v.iter()).enumerate() {
            let (d, n) = ground.sample(p);
            if d < off + self.sheet.h + v.len() / RATE && !self.sheet.held[k] {
                let n = n.norm();
                self.near.push((k as u32, n, p.dot(n) - d + off));
            }
        }
    }

    fn step(&mut self, dt: f32, k: usize) {
        for i in (0..self.p.len()).step_by(8) {
            let p = self.p.load(i);
            let v = self.v.load(i) + self.pull.load(i) * dt;
            self.was.store(i, p);
            self.p.store(i, p + v * dt);
        }
        let [across, down] = self.sheet.n;
        let h = self.sheet.h;
        let soft = |stiffness: f32| 1.0 / (stiffness * dt * dt);
        // Bending of a cell: half its stiffness times curvature squared.
        let bend = soft(self.sheet.fabric.stiff / (h * h));
        self.p.turn([across, down], &mut self.over);
        let mut columns = Rows { p: &mut self.over, w: &self.w[1], wide: down };
        columns.straighten(&self.bent[1], bend);
        columns.pull([0, 0], h, 0.0);
        self.over.turn([down, across], &mut self.p);
        let mut rows = Rows { p: &mut self.p, w: &self.w[0], wide: across };
        rows.straighten(&self.bent[0], bend);
        rows.pull([0, 1], h * std::f32::consts::SQRT_2, soft(SHEAR));
        rows.pull([1, 0], h * std::f32::consts::SQRT_2, soft(SHEAR));
        rows.pull([0, 0], h, 0.0);
        if k % PARTED == 0 {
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
        self.blow();
        self.feel();
        // Two layers can come at each other from both sides.
        let mean = self.v.iter().fold(V3::ZERO, |a, v| a + v) / self.v.len() as f32;
        let closer = 2.0 * self.fastest(mean) / (RATE * self.steps as f32);
        let every = ((MARGIN * self.sheet.h / closer.max(1e-9)) as usize).max(PARTED);
        for k in 0..self.steps {
            if k % every == 0 {
                self.layers.look(&self.p);
            }
            self.step(1.0 / (RATE * self.steps as f32), k);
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

impl Rows<'_> {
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
        (0..s.held.len()).for_each(|k| s.held[k] = k / n[0] < n[1] - out);
        let mut c = Cloth::new(s, None, None);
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
        let mut c = Cloth::new(flat(COTTON, [48, 48], 0.8, 11.0), Some(ground.clone()), None);
        c.settle(3.0);
        let least = c.p.iter().map(|p| ground.sample(p).0).fold(f32::INFINITY, f32::min);
        assert!(least > 0.1, "{least} cm off");
        let (low, high) = c.p.iter().fold((99f32, 0f32), |(a, b), p| (a.min(p.y), b.max(p.y)));
        assert!(low < 3.0 && high < 11.5, "{low} to {high}");
        let (mean, most) = stretch(&c);
        assert!(mean < 0.01 && most < 0.1, "{mean} {most}");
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
        let mut c = Cloth::new(s, Some(ground), None);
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
        assert!(least > 0.35 && tangles(&c) == 0, "{least} cm between layers");
    }

    /// Numbers from 0 to 1 that look like chance.
    fn draws(mut seed: f32) -> impl FnMut() -> f32 {
        move || {
            seed += 1.0;
            (seed * 0.618).fract()
        }
    }

    #[test]
    fn a_wavy_sheet_calms_down_while_it_falls() {
        // Threads that are pulled straight row after row pump up waves.
        let mut s = Sheet::flat(COTTON, [48, 48], 0.3);
        s.wave(1.0, draws(3.0));
        let mut c = Cloth::new(s, None, None);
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
        let mut c = Cloth::new(s, Some(ground), None);
        c.settle(1.5);
        let high = c.p.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!(c.fastest(V3::ZERO) < 0.5 && tangles(&c) == 0, "{} cm/s", c.fastest(V3::ZERO));
        assert!((0.5..4.0).contains(&high), "{high} cm high");
    }
}
