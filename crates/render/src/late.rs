//! Pictures of light under way: a shot in which one second shows a few
//! nanoseconds.
//!
//! The paths of one picture say how old the light is that they find
//! (`path::late`). It is kept step by step, as the parts of the picture have it,
//! and any moment is a sum over steps: with the lamps going on, all light that
//! has come so far; with the lamps going out, all that has not.
//!
//! Stores that light from many paths goes into without saying how old it is are
//! out of use, as in a reference (`Settings::exact`).

use crate::frame::{Frame, Settings, Squares};
use crate::path::{late_tile, unpacked, Apart, Come, Extras, Records, Steps, KINDS};
use crate::prepare::{Prepared, ShotCache};
use crate::{tiled, TILE};
use em_base::{par, Aabb, V3};
use em_scene::{Flight, Item, Light, LightShape, Scene, Slot};
use std::array::from_fn;

/// How far light gets in a nanosecond, cm.
pub const LIGHT: f32 = 29.979_246;

/// Bounces of a path. Light that goes to and fro between things that stand close
/// together makes many in a short time, and may not be lost.
const BOUNCES: u32 = 64;

/// When pictures are taken.
#[derive(Clone, Debug)]
pub struct Gate {
    /// Nanoseconds that light has been under way at most, from picture to picture
    /// longer. Light that has just left a lamp takes a while to the lens.
    pub ends: Vec<f32>,
    /// For how many the shutter is open, half of them before that.
    pub open: f32,
    /// Whether light that comes late is to be known as well as that which comes
    /// early: after the lamps have gone out there is no other. It takes longer.
    pub to_the_last: bool,
}

impl Gate {
    /// What a `flight` shows at `times`, in seconds of the shot and one after
    /// another, with the shutter open for `open` of them; the light of the nearest
    /// lamp takes `first` nanoseconds to the lens. And for each of them the picture
    /// that shows it: before the first light all are the same.
    pub fn new(flight: &Flight, first: f32, times: &[f32], open: f32) -> (Gate, Vec<usize>) {
        let open = open * flight.pace;
        let mut ends: Vec<f32> = vec![];
        let steps = times.iter().map(|t| {
            let end = (first + (t - flight.after) * flight.pace).max(first - open);
            if ends.last().is_none_or(|last| *last < end) {
                ends.push(end);
            }
            ends.len() - 1
        });
        let steps = steps.collect();
        (Gate { ends, open, to_the_last: flight.off }, steps)
    }
}

/// Nanoseconds that light takes to the lens from the lamp nearest to it, with
/// nothing between them.
pub fn first_light(scene: &Scene) -> f32 {
    let eye = scene.camera.xf[0].o;
    let lamp = |l: &Light| match l.shape {
        LightShape::Sun { .. } => f32::INFINITY,
        LightShape::Sphere { c, r } => (c - eye).len() - r,
        LightShape::Disc { c, n, r } => {
            let (up, way) = (n.dot(eye - c), eye - c);
            up.hypot(((way - n * up).len() - r).max(0.0))
        }
        LightShape::Rect { c, u, v } => {
            let along = |a: V3| a * ((eye - c).dot(a) / a.len2()).clamp(-1.0, 1.0);
            (eye - c - along(u) - along(v)).len()
        }
    };
    let glows = |i: &Item| i.materials.iter().any(|m| [Slot::EmitR, Slot::EmitG, Slot::EmitB].iter().any(|s| m.drives(*s)));
    // Of a thing that glows it is enough to know about where it is.
    let thing = |i: &Item| {
        let b = i.shape.bounds().corners().map(|c| i.xf[0].point(c)).into_iter().fold(Aabb::EMPTY, |b, c| b.union(&Aabb::new(c, c)));
        (eye - eye.max(b.lo).min(b.hi)).len()
    };
    let all = scene.lights.iter().map(lamp).chain(scene.items.iter().filter(|i| glows(i)).map(thing));
    let nearest = all.fold(f32::INFINITY, f32::min);
    if nearest.is_finite() { nearest.max(0.0) / LIGHT } else { 0.0 }
}

/// Light of one kind each, in the order of `Kind`.
type Kinds<T> = [Vec<T>; KINDS + 1];

/// How the light of a moment is told apart.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Kind {
    /// Out of haze and smoke.
    Air,
    /// Out of the body and off the gloss of the first rough surface, by way of
    /// other things.
    Body,
    Gloss,
    /// Lamps, and their light straight on the first rough surface, or by way of
    /// glass and mirrors: it has edges, and no noise to speak of.
    Apart,
}

/// All light that a shot shows, by its age.
pub struct Late {
    /// The picture of the same paths with the lamps on since ever.
    pub standing: Frame,
    rects: Vec<[usize; 4]>,
    /// Light with an edge, by tiles.
    apart: Vec<Vec<Apart>>,
    /// All other light as `packed` numbers, tile after tile. Nothing for a kind
    /// that there is none of.
    rest: [Vec<u32>; KINDS],
    steps: usize,
    size: usize,
}

/// The light of a moment by `Kind`, radiance by pixels. A kind that there is
/// none of is empty.
pub type Moment = Kinds<V3>;

/// Sums over the light that has come. They are exact: numbers of a few bits each
/// are added in many. So it does not matter when somebody begins, and what has
/// come and what has not are together all there is.
pub struct Came {
    /// How many steps are in the sum.
    steps: usize,
    sum: Kinds<[f64; 3]>,
    /// All light but that from outside, and that.
    all: Kinds<[f64; 3]>,
    always: Kinds<[f64; 3]>,
}

/// Trace all light of `scene`, which has to stand still, once for all pictures
/// that `gate` asks for.
pub fn late(scene: &Scene, cache: &mut ShotCache, set: &Settings, gate: &Gate) -> Late {
    let set = Settings { exact: true, side: 1, bounces: set.bounces.max(BOUNCES), ..set.clone() };
    let r = Prepared::new(scene, cache, &set);
    let steps = Steps { ends: gate.ends.iter().map(|t| t * LIGHT).collect(), open: gate.open * LIGHT, to_the_last: gate.to_the_last };
    let rects = tiled(set.w, set.h);
    let mut all = Records::new([set.w, set.h], TILE, Extras::default());
    // Nobody knows yet what there will be. But memory that is asked for as zeros is
    // only there where something else is written, which is not so for what never
    // comes: steps before and after the light of a tile, and haze where there is none.
    let mut rest: [Vec<u32>; KINDS] = from_fn(|_| vec![0; steps.places() * set.w * set.h]);
    let mut left = rest.each_mut().map(|r| &mut r[..]);
    let room = |[_, _, w, h]: &[usize; 4]| left.each_mut().map(|l| l.split_off_mut(..steps.places() * w * h).expect("there is room for all tiles"));
    let work = all.tiles().into_iter().zip(rects.iter().map(room)).collect();
    let come = par::map_into(work, |i, (mut t, rest)| late_tile(&r, &set, &steps, rects[i], rest, &mut t));
    for (_, none) in rest.iter_mut().enumerate().filter(|(k, _)| !come.iter().any(|c| c.rest[*k])) {
        *none = vec![];
    }
    let rest_of = |(c, [_, _, w, h]): (&Come, &[usize; 4])| c.rest.iter().filter(|some| **some).count() * steps.places() * w * h * size_of::<u32>();
    let size = come.iter().zip(&rects).map(|t| rest_of(t) + size_of_val(&t.0.apart[..])).sum();
    let apart = come.into_iter().map(|c| c.apart).collect();
    let (mut standing, _) = all.finish(Squares::new(set.w, set.h, 1));
    standing.items = scene.items.iter().map(|i| (i.id, i.xf[0])).collect();
    standing.camera = scene.camera.clone();
    Late { standing, rects, apart, rest, steps: gate.ends.len(), size }
}

impl Late {
    /// Where the sums begin: before the first picture.
    pub fn begin(&self) -> Came {
        let n = self.standing.w * self.standing.h;
        let there = |k: usize| k == Kind::Apart as usize || !self.rest[k].is_empty();
        let none = || -> Kinds<[f64; 3]> { from_fn(|k| if there(k) { vec![[0.0; 3]; n] } else { vec![] }) };
        let mut came = Came { steps: 0, sum: none(), all: none(), always: none() };
        self.add(0..1, &mut came.always);
        self.add(1..self.steps + 2, &mut came.all);
        came
    }

    /// Go on to picture `k`, which may not lie before the last one asked for.
    pub fn go_to(&self, k: usize, came: &mut Came) {
        assert!(came.steps <= k + 1 && k < self.steps, "pictures come one after another");
        self.add(came.steps + 1..k + 2, &mut came.sum);
        came.steps = k + 1;
    }

    /// Add what is kept in `places`.
    fn add(&self, places: std::ops::Range<usize>, to: &mut Kinds<[f64; 3]>) {
        let (w, all) = (self.standing.w, self.steps + 2);
        for (k, sum) in to.iter_mut().enumerate().filter(|(_, sum)| !sum.is_empty()) {
            // Bands of tiles, each of which has rows of its own.
            let across = w.div_ceil(TILE);
            par::chunks_mut(sum, w * TILE, |band, rows| {
                for (tile, rect) in self.rects.iter().enumerate().skip(band * across).take(across) {
                    let [x0, y0, tw, th] = *rect;
                    let at = |pixel: usize| pixel / tw * w + x0 + pixel % tw;
                    let mut add = |pixel: usize, light: V3| {
                        let s = &mut rows[at(pixel)];
                        *s = [s[0] + light.x as f64, s[1] + light.y as f64, s[2] + light.z as f64];
                    };
                    if k == Kind::Apart as usize {
                        let apart = &self.apart[tile];
                        let from = apart.partition_point(|a| (a.place as usize) < places.start);
                        apart[from..].iter().take_while(|a| (a.place as usize) < places.end).for_each(|a| add(a.pixel as usize, a.light));
                    } else {
                        // Before it are all lines above and the tiles to the left.
                        let rest = &self.rest[k][(y0 * w + x0 * th) * all..];
                        for place in places.clone() {
                            let some = &rest[place * tw * th..][..tw * th];
                            some.iter().enumerate().filter(|(_, p)| **p != 0).for_each(|(pixel, p)| add(pixel, unpacked(*p)));
                        }
                    }
                }
            });
        }
    }

    /// Bytes that the light takes up at most.
    pub fn size(&self) -> usize {
        self.size
    }
}

impl Came {
    /// What is to be seen if the lamps have gone on, or `off`.
    pub fn moment(&self, off: bool) -> Moment {
        from_fn(|k| {
            let lit = |i: usize| -> V3 {
                let (s, all, a) = (self.sum[k][i], self.all[k][i], self.always[k][i]);
                let c: [f64; 3] = from_fn(|c| a[c] + if off { all[c] - s[c] } else { s[c] });
                V3::new(c[0] as f32, c[1] as f32, c[2] as f32)
            };
            par::map(self.sum[k].len().div_ceil(ROW), |r| (r * ROW..((r + 1) * ROW).min(self.sum[k].len())).map(lit).collect::<Vec<V3>>()).concat()
        })
    }

    /// The same with the lamps on since ever.
    pub fn standing(&self) -> Moment {
        from_fn(|k| self.all[k].iter().zip(&self.always[k]).map(|(s, a)| V3::new((s[0] + a[0]) as f32, (s[1] + a[1]) as f32, (s[2] + a[2]) as f32)).collect())
    }
}

/// Pixels that are worked out in one go.
const ROW: usize = 4096;
