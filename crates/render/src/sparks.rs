//! Bright things that are small and out of focus: lamps in a drop, the sun in a
//! bead of dew, a bit of sky between leaves.
//!
//! The lens spreads each over a disc. A path that sets out from one place in
//! it finds the thing only by way of the one spot of the pupil that leads
//! there, so a hundred paths per pixel leave the discs speckled and ragged.
//! But what one path has found shows all over its disc: through any other part
//! of the pupil the same thing can be seen from another place on the film, and
//! the path knows from which (`Shift`). So such sparks are taken out of the
//! pixels where they were found, looked for again by way of points all over the
//! pupil, and laid down where these show them.
//!
//! On average that changes nothing. Suppose a spark and all that are found
//! again share its light evenly, each what it brings itself. Any of them might
//! have been the one found first, so together they are found as often as they
//! would have been one by one, and each time bring the mean of all. What lies in
//! the way of some, or shows from a part of the pupil only, is left out by those
//! that miss it.

use crate::camera::{self, Ends};
use crate::frame::{self, Frame, Seen, Settings};
use crate::lens::Lens;
use crate::path::{self, look_again, render_tile, seed, Again, Common, Errand, Extras, Order, Record, Records, Shift, Spark, ONE, PUPIL};
use crate::prepare::Prepared;
use crate::rush::Cast;
use crate::strays;
use em_base::hash::combine;
use em_base::sampler::{disc, Sampler8};
use em_base::{par, Fx8, Ix8, V3x8, LANES, V3};
use std::array::from_fn;
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::iter::once;

/// Fewest paths per pixel for which it is worth it: where a disc is not met at
/// all, there is nothing to share.
const ENOUGH: u32 = 16;
/// How much brighter than what is around it a spark is.
const BRIGHT: f32 = 3.0;
/// Light fainter than this share of the picture's mean is none.
const FAINT: f32 = 0.02;
/// Noise in a disc that need not be any less.
const FINE: f32 = 0.08;
/// How many times less the variance has to be if sparks are shared: that takes
/// time, which more paths would use as well.
const GAIN: f32 = 4.0;
/// Rays that look for sparks for every path that might have found one, and the
/// fewest and most for each that was found.
const EACH: f32 = 1.0;
const TIMES: [f32; 2] = [4.0, 1024.0];

/// How often to look for a spark, where such a share of the samples finds one:
/// the rarer they are, the more has each to do.
fn times(often: f32) -> f32 {
    (EACH / often).clamp(TIMES[0], TIMES[1])
}

/// Over how many pixels that lays it at most.
fn views(often: f32) -> f32 {
    ONE * (1.0 + times(often))
}
/// Share of these rays that has to find it again. Behind a gap that lets less
/// through nothing looks like a disc.
const ALONE: f32 = 0.02;
/// Side of the blocks that are judged together, in pixels, and of those whose
/// light is guessed before.
const BLOCK: usize = 4;
const AHEAD: usize = 16;
/// Rays followed side by side, at least.
const BATCH: usize = 2048;

/// From which luminance on something seen in a picture is a spark, by blocks.
pub struct Limits {
    across: usize,
    of: Vec<f32>,
    /// Blocks whose sparks are already clean enough in place, so `share`
    /// neither extracts nor lays sparks on top of them.
    sparks_common: Vec<bool>,
}

impl Limits {
    /// For the picture that `rects` make up, if sparks are shared out in it. A
    /// few paths go ahead to see how bright it is.
    pub(crate) fn new(r: &Prepared, set: &Settings, rects: &[[usize; 4]]) -> Option<Limits> {
        let cam = &r.scene.camera;
        if set.exact || set.side > 1 || set.spp < ENOUGH || cam.panorama || cam.pupil() <= 0.0 {
            return None;
        }
        // The same ones for every frame.
        let ahead = Settings { seed: 0xa4ead, ..set.clone() };
        let order = Order { errand: Errand::Picture, cast: Cast::Rest, limits: None };
        let one = |x: usize, y: usize| (0, u32::from((x | y) % 2 == 0));
        let light = par::map(rects.len(), |i| {
            let size = [rects[i][2], rects[i][3]];
            let mut all = Records::new(size, size[0].max(size[1]), Extras::default());
            let mut tile = all.tiles().remove(0);
            render_tile(r, &ahead, order, rects[i], &mut tile, one);
            tile.probes(AHEAD).iter().map(|p| p.light).collect::<Vec<_>>()
        });
        let (w, h) = (set.w.div_ceil(AHEAD), set.h.div_ceil(AHEAD));
        let blocks: Vec<[usize; 4]> = rects.iter().map(|r| r.map(|v| v.div_ceil(AHEAD))).collect();
        let light = frame::paste(w, h, &blocks, |i| &light[i]);
        let least = FAINT * light.iter().sum::<f32>() / light.len() as f32;
        let light = near(&light, [w, h], 1);
        let [across, down] = [set.w, set.h].map(|n| n.div_ceil(BLOCK));
        let of = |i: usize| BRIGHT * light[i / across * BLOCK / AHEAD * w + i % across * BLOCK / AHEAD].max(least);
        Some(Limits { across, of: (0..across * down).map(of).collect(), sparks_common: vec![false; across * down] })
    }

    /// For a pixel.
    #[inline(always)]
    pub fn of(&self, x: usize, y: usize) -> f32 {
        self.of[y / BLOCK * self.across + x / BLOCK]
    }

    /// Luminance threshold for sharing a spark at `(x, y)`, infinite where the
    /// block already keeps its own sparks in `Frame::air`.
    #[inline(always)]
    pub fn spark_of(&self, x: usize, y: usize) -> f32 {
        let b = y / BLOCK * self.across + x / BLOCK;
        if self.sparks_common[b] { f32::INFINITY } else { self.of[b] }
    }

    /// See from the first round what is no rarity: sparks about which the paths
    /// agree, or where little would be gained by sharing them, and strays that
    /// many find.
    pub(crate) fn settle(&mut self, rects: &[[usize; 4]], tiles: &mut [Record]) {
        let sparks: Vec<&[Spark]> = tiles.iter().map(|t| &t.sparks[..]).collect();
        let count = |i: usize, px: usize| tiles[i].count(px) as f32;
        let often = self.by_blocks(rects, |i, found| sparks[i].iter().for_each(|s| found(s.pixel, 1.0)), count);
        let strays = self.by_blocks(rects, |i, found| (0..rects[i][2] * rects[i][3]).for_each(|px| found(px as u32, tiles[i].stray_count(px))), count);
        // By blocks: the light of the sparks, and the squares of the noise that it
        // has as it is and that it would have if shared.
        let mut sums = [(); 3].map(|_| vec![0.0f32; self.of.len()]);
        for (i, rect) in rects.iter().enumerate() {
            // The paths of a pixel lie more evenly than chance would have it, so
            // their number says little about the noise. What one half of them has
            // found more than the other does.
            let mut halves = vec![[0.0f32; 2]; rect[2] * rect[3]];
            for s in sparks[i] {
                let (px, light) = (s.pixel as usize, s.brings().luma());
                halves[px][usize::from(2 * s.index >= tiles[i].count(px))] += light;
                let block = self.block(rect, s.pixel);
                sums[2][block] += light * light / s.over.min(views(often[block]));
            }
            for (px, [a, b]) in halves.into_iter().enumerate() {
                let block = self.block(rect, px as u32);
                sums[0][block] += a + b;
                sums[1][block] += (a - b).powi(2);
            }
        }
        let size = [self.across, self.of.len() / self.across];
        let [light, plain, shared] = sums.map(|v| near(&v, size, 1));
        let pixels = (BLOCK * BLOCK) as f32;
        let common = |b: usize| {
            let seen = plain[b] / pixels > (FINE * light[b] / pixels).powi(2);
            Common { sparks: often[b] > 0.0 && !(seen && plain[b] > GAIN * shared[b]), strays: strays[b] > strays::OFTEN }
        };
        for b in 0..self.of.len() {
            self.sparks_common[b] = common(b).sparks;
        }
        for (t, rect) in tiles.iter_mut().zip(rects) {
            t.settle(|px| common(self.block(rect, px as u32)));
            t.sparks.iter_mut().for_each(|s| s.over = s.over.min(views(often[self.block(rect, s.pixel)])));
        }
    }

    /// That of a pixel of the tile that fills `rect`.
    fn block(&self, rect: &[usize; 4], pixel: u32) -> usize {
        let (x, y) = place(rect, pixel);
        y / BLOCK * self.across + x / BLOCK
    }

    /// Share of the samples around each block that have found something. `finds`
    /// tells for one of the tiles `rects` in which pixels how many did, `count`
    /// how many samples a pixel of it has.
    fn by_blocks(&self, rects: &[[usize; 4]], finds: impl Fn(usize, &mut dyn FnMut(u32, f32)), count: impl Fn(usize, usize) -> f32) -> Vec<f32> {
        let (mut found, mut all) = (vec![0.0f32; self.of.len()], vec![0.0f32; self.of.len()]);
        for (i, rect) in rects.iter().enumerate() {
            finds(i, &mut |px, n| found[self.block(rect, px)] += n);
            (0..rect[2] * rect[3]).for_each(|px| all[self.block(rect, px as u32)] += count(i, px));
        }
        let size = [self.across, self.of.len() / self.across];
        near(&found, size, 1).iter().zip(near(&all, size, 1)).map(|(f, a)| f / a.max(1.0)).collect()
    }
}

/// Where a pixel of the tile that fills `rect` lies in the picture.
fn place(rect: &[usize; 4], pixel: u32) -> (usize, usize) {
    let [x, y, w, _] = *rect;
    (x + pixel as usize % w, y + pixel as usize / w)
}

/// Mean of the squares up to `reach` to each side.
fn near(v: &[f32], [w, h]: [usize; 2], reach: usize) -> Vec<f32> {
    let range = |i: usize, n: usize| i.saturating_sub(reach)..(i + reach + 1).min(n);
    let of = |i: usize| {
        let (rows, columns) = (range(i / w, h), range(i % w, w));
        let n = rows.len() * columns.len();
        rows.flat_map(|y| columns.clone().map(move |x| v[y * w + x])).sum::<f32>() / n as f32
    };
    (0..v.len()).map(of).collect()
}

/// Share the `sparks` of the tiles that fill `rects` out in the picture `f`. What
/// hardly anybody finds again was clipped by a narrow edge or gap, so it stays in
/// its pixel instead of being smeared across unrelated facets.
pub(crate) fn share(r: &Prepared, set: &Settings, limits: &Limits, rects: &[[usize; 4]], sparks: &[Vec<Spark>], f: &mut Frame) {
    let count = &f.air.light.count;
    let samples = |i: usize, px: usize| {
        let (x, y) = place(&rects[i], px as u32);
        count[y * set.w + x] as f32
    };
    let often = limits.by_blocks(rects, |i, found| sparks[i].iter().for_each(|s| found(s.pixel, 1.0)), samples);
    let lens = Lens::new(&r.scene.camera);
    let sharing = Sharing { r, set, limits, lens: &lens, count };
    let mut lights = [Patch::default(), Patch::default()];
    let mut kept_air = vec![];
    // A few tiles at a time, so that what they come to need not all be there at
    // once.
    let some = 4 * par::threads();
    for first in (0..rects.len()).step_by(some) {
        let patches = par::map(some.min(rects.len() - first), |k| {
            let rect = &rects[first + k];
            let one = |s: &Spark| Task { at: place(rect, s.pixel), spark: *s, times: times(often[limits.block(rect, s.pixel)]) as usize };
            sharing.tile(seed(set, rect[0], rect[1]), &sparks[first + k].iter().map(one).collect::<Vec<_>>())
        });
        for (both, lone, kept_shine) in &patches {
            for k in 0..2 {
                lights[k].join(&both[k]);
            }
            kept_air.extend_from_slice(lone);
            kept_shine.iter().for_each(|(px, light)| f.shine.add(*px, *light));
        }
    }
    // A spark that came through known ray differentials and failed `ALONE` was
    // clipped by a facet edge or narrow gap rather than scattered broadly, so
    // return it to its pixel with `add` so `outlier` can still weigh it.
    for (px, light) in kept_air {
        f.air.add(px, light);
    }
    for (patch, dst) in lights.iter().zip([&mut f.air, &mut f.shine]) {
        patch.add_to(dst, set.w);
    }
}

/// A spark, the pixel where it was found, and how often to look for it.
struct Task {
    at: (usize, usize),
    spark: Spark,
    times: usize,
}

struct Sharing<'a> {
    r: &'a Prepared<'a>,
    set: &'a Settings,
    limits: &'a Limits,
    lens: &'a Lens<'a>,
    /// Samples of every pixel.
    count: &'a [u32],
}

/// A ray that shows a spark or may do so: where it comes from on the film and
/// on the pupil, and what that point of it weighs.
#[derive(Copy, Clone)]
struct View {
    film: (f32, f32),
    pupil: (f32, f32),
    weight: f32,
}

impl View {
    fn of(ends: &Ends, weight: Fx8, lane: usize) -> View {
        let at = |p: (Fx8, Fx8)| (p.0.lane(lane), p.1.lane(lane));
        View { film: at(ends.film), pupil: at(ends.pupil), weight: weight.lane(lane) }
    }
}

impl Sharing<'_> {
    /// What the sparks of a tile come to (`Air` and `Shine` kept separate so
    /// out-of-focus sun glints stay crisp discs instead of entering the denoiser),
    /// those that stand alone (`strays`), and any `Part::Shine` returned untouched
    /// to `f.shine` when it was not a disc.
    fn tile(&self, seed: u32, mut rest: &[Task]) -> ([Patch; 2], Vec<(usize, V3)>, Vec<(usize, V3)>) {
        let (mut sums, mut lone, mut kept_shine, mut used) = ([Patch::default(), Patch::default()], vec![], vec![], 0);
        while !rest.is_empty() {
            let (mut rays, mut groups) = (vec![], vec![]);
            while let Some((task, more)) = rest.split_first().filter(|_| rays.len() < BATCH) {
                groups.push((task, self.rays(task, (combine(seed, 0x5a4e), used), &mut rays)));
                used += task.times.next_multiple_of(LANES) as u32;
                rest = more;
            }
            let mut found = &look_again(self.r, self.set, &rays)[..];
            for (Task { at: (x, y), spark, .. }, views) in groups {
                let (own, others) = found.split_at(views.len() - 1);
                let again: Vec<_> = own.iter().map(|f| f.filter(|(_, shift)| shift.is_like(&spark.shift))).collect();
                if (again.iter().flatten().count() as f32) < ALONE * own.len() as f32 {
                    let px = y * self.set.w + x;
                    let scale = spark.weight / (self.whole(views[0].film) * self.count[px].max(1) as f32);
                    if spark.light[0].strength() > 0.0 {
                        lone.push((px, spark.light[0] * scale));
                    }
                    if spark.light[1].strength() > 0.0 {
                        kept_shine.push((px, spark.light[1] * scale));
                    }
                } else {
                    let k = usize::from(spark.light[1].strength() > spark.light[0].strength());
                    self.lay(spark, &views, &again, &mut sums[k]);
                }
                found = others;
            }
        }
        (sums, lone, kept_shine)
    }

    /// What the samples that come from a place on the film weigh on average.
    fn whole(&self, (x, y): (f32, f32)) -> f32 {
        self.lens.area(x.hypot(y)) / PI
    }

    /// Rays to look for a spark along, by the random numbers of a seed from an
    /// index on. Views of all of them, and before those the one that has found it.
    fn rays(&self, &Task { at: (x, y), spark, times }: &Task, (seed, first): (u32, u32), rays: &mut Vec<Again>) -> Vec<View> {
        let (cam, set) = (&self.r.scene.camera, self.set);
        let q = Sampler8 { seed: Ix8::splat(path::seed(set, x, y) as i32), index: Ix8::splat(spark.index as i32) };
        let (ends, weight) = camera::ends(self.lens, set.w, set.h, (Fx8::splat(x as f32), Fx8::splat(y as f32)), &q);
        let (at, s) = (camera::aim(cam, self.lens, &ends), q.get1(2));
        let mut views = vec![View::of(&ends, weight, 0)];
        for k in (0..times).step_by(LANES) {
            let index = Ix8::from_array(from_fn(|l| (first as usize + k + l) as i32));
            let q = Sampler8 { seed: Ix8::splat(seed as i32), index };
            let (u, v) = q.get2(PUPIL);
            let pupil = disc(u, v);
            let (dx, dy) = spark.shift.of((pupil.0 - ends.pupil.0, pupil.1 - ends.pupil.1));
            let ends = camera::landing(cam, self.lens, (at.0 + dx, at.1 + dy), pupil);
            let weight = self.lens.weight(pupil.0, pupil.1, ends.film.0, ends.film.1);
            let c = camera::between(cam, self.lens, &ends, s, weight);
            for l in (0..LANES.min(times - k)).filter(|l| weight.lane(*l) > 0.0) {
                let view = View::of(&ends, weight, l);
                let limit = self.pixels(view.film).map(|(px, _)| self.limit(px)).fold(f32::INFINITY, f32::min);
                if limit.is_finite() {
                    views.push(view);
                    rays.push(Again { o: c.o.lane(l), d: c.d.lane(l), s: s.lane(l), seed, index: first + (k + l) as u32, limit });
                }
            }
        }
        views
    }

    /// The pixels that a place on the film belongs to, and to what share: those
    /// whose samples come from there.
    fn pixels(&self, (hx, hy): (f32, f32)) -> impl Iterator<Item = (usize, f32)> {
        let (w, h) = (self.set.w, self.set.h);
        let half = 0.5 * w as f32;
        let (x, y) = ((hx + 1.0) * half - 0.5, (h as f32 / w as f32 - hy) * half - 0.5);
        let (left, top) = (x.floor(), y.floor());
        (0..4).filter_map(move |k| {
            let (px, py) = (left + (k % 2) as f32, top + (k / 2) as f32);
            let share = (1.0 - (x - px).abs()) * (1.0 - (y - py).abs());
            let within = px >= 0.0 && py >= 0.0 && px < w as f32 && py < h as f32 && share > 0.0;
            within.then(|| (py as usize * w + px as usize, share))
        })
    }

    fn limit(&self, px: usize) -> f32 {
        self.limits.spark_of(px % self.set.w, px / self.set.w)
    }

    /// Lay down a spark that was seen as the first of `views` says, and `again`
    /// or not by way of the others.
    fn lay(&self, spark: &Spark, views: &[View], again: &[Option<(V3, Shift)>], sums: &mut Patch) {
        let all = views.iter().zip(once(Some((spark.all(), spark.shift))).chain(again.iter().copied())).filter_map(|(v, f)| Some((v, f?)));
        // The share of its light that is a spark, as it is bright enough for the
        // pixels there; and how many samples might have found it, if each view
        // stands for as much of the pupil as the others.
        let is_one = |v: &View, light: V3| {
            let bright = self.pixels(v.film).filter(|(px, _)| light.strength() > self.limit(*px));
            bright.fold((0.0, 0.0), |(part, could), (px, share)| (part + share, could + share * self.count[px] as f32 / v.weight))
        };
        let seen: Vec<_> = all.map(|(v, (light, shift))| (v, light, shift, is_one(v, light))).collect();
        let could: f32 = seen.iter().map(|s| s.3 .1).sum();
        for (v, light, shift, (part, _)) in seen.into_iter().filter(|s| s.3 .0 > 0.0) {
            let (x, y) = (v.film.0 + shift.off[0], v.film.1 + shift.off[1]);
            let ((px, py), (hx, hy)) = (splat(v.pupil), splat(v.film));
            let marks = self.lens.marks(spark.shift.blur(), 0.0);
            let inside = self.lens.inside(px, py, hx, hy);
            let bent = marks.bent(V3x8::new(inside, inside, inside), V3x8::one());
            let light = light * (bent * marks.at(self.lens, (px, py), (hx, hy))).lane(0);
            let whole = self.whole((x, y));
            let targets: Vec<_> = self.pixels((x, y)).filter(|(px, _)| light.strength() > self.limit(*px)).collect();
            let covered: f32 = targets.iter().map(|(_, s)| *s).sum();
            if covered > 0.0 {
                for (px, share) in targets {
                    sums.add([px % self.set.w, px / self.set.w], light * (part * (share / covered) / (whole * could)));
                }
            }
        }
    }
}

fn splat((x, y): (f32, f32)) -> (Fx8, Fx8) {
    (Fx8::splat(x), Fx8::splat(y))
}

/// Light by pixels, where there is any: in squares, by row and column of these.
#[derive(Default)]
struct Patch {
    squares: BTreeMap<[usize; 2], Seen>,
}

/// Side of such a square.
const SQUARE: usize = 16;

impl Patch {
    fn square(&mut self, at: [usize; 2]) -> &mut Seen {
        self.squares.entry(at).or_insert_with(|| Seen::new(SQUARE * SQUARE))
    }

    fn add(&mut self, [x, y]: [usize; 2], light: V3) {
        self.square([y / SQUARE, x / SQUARE]).add(y % SQUARE * SQUARE + x % SQUARE, light);
    }

    fn join(&mut self, other: &Patch) {
        for (at, more) in &other.squares {
            let own = self.square(*at);
            (0..SQUARE * SQUARE).for_each(|k| own.add_all(k, more, k));
        }
    }

    /// Add it to a picture `w` pixels wide.
    fn add_to(&self, seen: &mut Seen, w: usize) {
        for ([row, column], more) in &self.squares {
            for k in (0..SQUARE * SQUARE).filter(|k| more.var[*k] > 0.0) {
                seen.add_all((row * SQUARE + k / SQUARE) * w + column * SQUARE + k % SQUARE, more, k);
            }
        }
    }
}
