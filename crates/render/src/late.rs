//! Pictures of light under way: a shot in which one second shows a few
//! nanoseconds.
//!
//! The paths of one picture say how old the light is that they find
//! (`path::late`). It is kept step by step, as the parts of the picture have it,
//! and any moment is a sum over steps: with the lamps going on, all light that
//! has come so far; with the lamps going out, all that has not.
//!
//! Stores that light from many paths goes into without saying how old it is are
//! out of use, as in a reference (`Settings::exact`). Lamps so far out of focus
//! that paths would hardly find them are drawn (`bokeh`), each when it is its turn.
//! And they are things like others: one that is out shows what it is made of.

use crate::frame::{Frame, Overlay, Part, Settings, Squares, PARTS};
use crate::path::{late_tile, unpacked, Bundles, Come, Edge, Extras, Records, Steps, KINDS};
use crate::prepare::{Prepared, ShotCache};
use crate::{tiled, TILE};
use em_base::{par, Aabb, V3};
use em_scene::{Flight, Item, Light, LightShape, Scene, Slot};
use std::array::from_fn;
use std::ops::Range;

/// How far light gets in a nanosecond, cm.
pub const LIGHT: f32 = 29.979_246;

/// Bounces of a path. Light that goes to and fro between things that stand close
/// together makes many in a short time, and may not be lost.
const BOUNCES: u32 = 64;

/// Bytes that light without an edge may take up, if there were some of every kind
/// everywhere. If it needs more, it is told in steps of two pictures, or four.
const ROOM: u64 = 8_000_000_000;
/// What a pixel takes up beside that, bytes: up to 1941 for the picture and its filter, by
/// what a kitchen in haze took more at 1920x1080 than at 960x540, and up to 270 for light
/// that has an edge. The scene comes on top.
const PIXEL: usize = 2220;

/// When pictures are taken.
#[derive(Clone, Debug)]
pub struct Gate {
    /// Nanoseconds that light has been under way at most, from picture to picture
    /// longer. Light that has just left a lamp takes a while to the lens.
    pub ends: Vec<f32>,
    /// For how many the shutter is open, half of them before that.
    pub open: f32,
    /// If light that comes late is to be known as well as that which comes early,
    /// nanoseconds until then: after the lamps have gone out there is no other. It
    /// takes longer.
    pub until: Option<f32>,
}

impl Gate {
    /// What a `flight` shows at `times`, in seconds of the shot and one after
    /// another, with the shutter open for `open` of them, in a shot that is over at
    /// `last`; the light of the nearest lamp takes `first` nanoseconds to the lens.
    /// And for each of them the picture that shows it: before the first light all are
    /// the same.
    pub fn new(flight: &Flight, first: f32, times: &[f32], open: f32, last: f32) -> (Gate, Vec<usize>) {
        let open = open * flight.pace;
        let at = |t: f32| first + (t - flight.after) * flight.pace;
        let mut ends: Vec<f32> = vec![];
        let steps = times.iter().map(|t| {
            let end = at(*t).max(first - open);
            if ends.last().is_none_or(|last| *last < end) {
                ends.push(end);
            }
            ends.len() - 1
        });
        let steps = steps.collect();
        (Gate { ends, open, until: flight.off.then(|| at(last)) }, steps)
    }
}

/// How many pictures share a step for light without an edge, if there are so many of
/// such a size.
fn bundled(pixels: usize, pictures: usize) -> Bundles {
    let mut each = 1;
    while (Bundles::new(pictures, each).places() * pixels) as u64 * (KINDS * size_of::<u32>()) as u64 > ROOM && each < pictures {
        each *= 2;
    }
    Bundles::new(pictures, each)
}

/// Bytes that so many pictures of a size take up at most. There may be light of every kind
/// without haze too: daylight in a window pane counts as seen straight.
pub fn bytes(pixels: usize, pictures: usize) -> usize {
    pixels * (PIXEL + bundled(pixels, pictures).places() * KINDS * size_of::<u32>())
}

/// Nanoseconds that light takes to the lens from the lamp nearest to it, with
/// nothing between them.
pub fn first_light(scene: &Scene) -> Option<f32> {
    let eye = scene.camera.xf[0].o;
    let lamp = |l: &Light| reach(l, eye).start;
    let glows = |i: &Item| i.materials.iter().any(|m| [Slot::EmitR, Slot::EmitG, Slot::EmitB].iter().any(|s| m.drives(*s)));
    // Of a thing that glows it is enough to know about where it is.
    let thing = |i: &Item| {
        let b = i.shape.bounds().corners().map(|c| i.xf[0].point(c)).into_iter().fold(Aabb::EMPTY, |b, c| b.union(&Aabb::new(c, c)));
        (eye - eye.max(b.lo).min(b.hi)).len()
    };
    let all = scene.lights.iter().map(lamp).chain(scene.items.iter().filter(|i| glows(i)).map(thing));
    let nearest = all.fold(f32::INFINITY, f32::min);
    nearest.is_finite().then(|| nearest.max(0.0) / LIGHT)
}

/// How far the nearest point of a light is from the `eye`, cm, and the furthest one
/// that is seen from there.
fn reach(l: &Light, eye: V3) -> Range<f32> {
    match l.shape {
        LightShape::Sun { .. } => f32::INFINITY..f32::INFINITY,
        LightShape::Sphere { c, r } => {
            let far = (c - eye).len();
            far - r..(far * far - r * r).max(0.0).sqrt()
        }
        LightShape::Disc { c, n, r } => {
            let (up, way) = (n.dot(eye - c), eye - c);
            let aside = (way - n * up).len();
            up.hypot((aside - r).max(0.0))..up.hypot(aside + r)
        }
        LightShape::Rect { c, u, v } => {
            let along = |a: V3| a * ((eye - c).dot(a) / a.len2()).clamp(-1.0, 1.0);
            let corners = [u + v, u - v, v - u, -u - v].map(|to| (eye - c - to).len());
            (eye - c - along(u) - along(v)).len()..corners.into_iter().fold(0.0, f32::max)
        }
    }
}

/// Light of one kind each, in the order of `Kind`.
type Kinds<T> = [Vec<T>; 2 * KINDS];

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
    /// Lamps themselves, and the sky, straight or by way of glass and mirrors.
    Apart,
    /// Out of the body and off the gloss of the first rough surface, but the light of
    /// lamps on it, straight or by way of glass and mirrors: it has edges.
    BodyEdge,
    GlossEdge,
}
/// Those with an edge follow after the others, by the part of the picture.
const EDGED: usize = Kind::Apart as usize;
const _: () = assert!(EDGED == KINDS && Kind::BodyEdge as usize == EDGED + Part::Body as usize && Kind::GlossEdge as usize == EDGED + Part::Gloss as usize);

/// How far light with an edge may be off by chance, for `Kind::BodyEdge` and
/// `Kind::GlossEdge`: variances by pixels, added up over colours.
pub type Noise = [Vec<f32>; PARTS - 2];

/// All light that a shot shows, by its age.
pub struct Late {
    /// The picture of the same paths with the lamps on since ever.
    pub standing: Frame,
    pub noise: Noise,
    rects: Vec<[usize; 4]>,
    /// Light with an edge, by tiles.
    edges: Vec<Vec<Edge>>,
    /// All other light as `packed` numbers, tile after tile. Nothing for a kind
    /// that there is none of.
    rest: [Vec<u32>; KINDS],
    /// Before that step no light of a lamp can be on what a pixel shows.
    first: Vec<u32>,
    steps: usize,
    bundles: Bundles,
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
    let set = Settings { exact: true, aged: true, side: 1, bounces: set.bounces.max(BOUNCES), ..set.clone() };
    let r = Prepared::new(scene, cache, &set);
    let bundles = bundled(set.w * set.h, gate.ends.len());
    let steps = Steps { ends: gate.ends.iter().map(|t| t * LIGHT).collect(), open: gate.open * LIGHT, until: gate.until.map(|t| t * LIGHT), bundles };
    let rects = tiled(set.w, set.h);
    let mut all = Records::new([set.w, set.h], TILE, Extras::default());
    // Nobody knows yet what there will be. But memory that is asked for as zeros is
    // only there where something else is written, which is not so for what never
    // comes: steps before and after the light of a tile, and haze where there is none.
    let mut rest: [Vec<u32>; KINDS] = from_fn(|_| vec![0; bundles.places() * set.w * set.h]);
    let mut left = rest.each_mut().map(|r| &mut r[..]);
    let room = |[_, _, w, h]: &[usize; 4]| left.each_mut().map(|l| l.split_off_mut(..bundles.places() * w * h).expect("there is room for all tiles"));
    let work = all.tiles().into_iter().zip(rects.iter().map(room)).collect();
    let mut come = par::map_into(work, |i, (mut t, rest)| late_tile(&r, &set, &steps, rects[i], rest, &mut t));
    for (_, none) in rest.iter_mut().enumerate().filter(|(k, _)| !come.iter().any(|c| c.rest[*k])) {
        *none = vec![];
    }
    let (mut standing, _) = all.finish(Squares::new(set.w, set.h, 1));
    standing.items = scene.items.iter().map(|i| (i.id, i.xf[0])).collect();
    standing.camera = scene.camera.clone();
    standing.overlay = discs(&r, &set, &steps, &mut come);
    let rows = |of: &dyn Fn(&Come) -> &Vec<f32>| crate::frame::paste(set.w, set.h, &rects, |i| &of(&come[i])[..]);
    let noise = from_fn(|k| rows(&|c| &c.var[k]));
    let first = crate::frame::paste(set.w, set.h, &rects, |i| &come[i].first[..]);
    let edges = come.into_iter().map(|c| c.edges).collect();
    Late { standing, noise, rects, edges, rest, first, steps: gate.ends.len(), bundles }
}

/// Lamps so far out of focus that they are drawn: what all of them lay over the
/// picture, which has `come` to its tiles as their light does.
fn discs(r: &Prepared, set: &Settings, steps: &Steps, come: &mut [Come]) -> Vec<Overlay> {
    let mut all: Vec<Overlay> = vec![];
    let eye = r.view.eye();
    for (item, over) in r.bokeh.draw_each(r, set).into_iter().filter(|(_, over)| !over.is_empty()) {
        let lamp = item.and_then(|i| r.scene.items[i].light).map(|l| &r.scene.lights[l as usize]);
        let shares = lamp.map_or(vec![(0, 1.0)], |l| turns(l, eye, steps));
        all.resize(over.len(), Overlay::NOTHING);
        for (i, o) in over.iter().enumerate().filter(|(_, o)| o.light != V3::ZERO) {
            let (x, y) = (i % set.w, i / set.w);
            let (tile, wide) = (y / TILE * set.w.div_ceil(TILE) + x / TILE, TILE.min(set.w - x / TILE * TILE));
            let pixel = (y % TILE * wide + x % TILE) as u16;
            come[tile].edges.extend(shares.iter().map(|(place, share)| Edge { place: *place, pixel, part: Part::Air as u8, light: o.light * *share }));
            all[i] = o.on(&all[i]);
        }
    }
    come.iter_mut().for_each(|c| c.edges.sort_by_key(|e| e.place));
    all
}

/// In which places of `steps` how much of the light of a lamp comes that is seen from the
/// `eye` as a whole: the near parts of it are the first to go on.
fn turns(l: &Light, eye: V3, steps: &Steps) -> Vec<(u32, f32)> {
    /// Moments at which the shutter is open.
    const MOMENTS: usize = 16;
    let Range { start, end } = reach(l, eye);
    let ball = if let LightShape::Sphere { r, .. } = l.shape { Some(r) } else { None };
    // How much of what is seen of it is no further away.
    let within = |way: f32| match ball {
        Some(r) => 1.0 - (1.0 - ((way - start) / r).clamp(0.0, 1.0)).powi(2),
        None => ((way - start) / (end - start).max(1e-6)).clamp(0.0, 1.0),
    };
    let when = |k: usize| ((k as f32 + 0.5) / MOMENTS as f32 - 0.5) * steps.open;
    let come = steps.ends.iter().map(|end| (0..MOMENTS).map(|k| within(end - when(k))).sum::<f32>() / MOMENTS as f32);
    let mut last = 0.0;
    let mut shares: Vec<(u32, f32)> = come.chain([1.0]).zip(1..).map(|(now, place)| (place, now - std::mem::replace(&mut last, now))).collect();
    shares.retain(|s| s.1 > 0.0);
    shares
}

impl Late {
    /// Where the sums begin: before the first picture.
    pub fn begin(&self) -> Came {
        let n = self.standing.w * self.standing.h;
        let there = |k: usize| k >= EDGED || !self.rest[k].is_empty();
        let none = || -> Kinds<[f64; 3]> { from_fn(|k| if there(k) { vec![[0.0; 3]; n] } else { vec![] }) };
        let mut came = Came { steps: 0, sum: none(), all: none(), always: none() };
        self.add(0..1, &[(0, 1.0)], &mut came.always);
        let bundles: Vec<(usize, f64)> = (1..self.bundles.places()).map(|b| (b, 1.0)).collect();
        self.add(1..self.steps + 2, &bundles, &mut came.all);
        came
    }

    /// Go on to picture `k`, which may not lie before the last one asked for.
    pub fn go_to(&self, k: usize, came: &mut Came) {
        assert!(came.steps <= k + 1 && k < self.steps, "pictures come one after another");
        let mut bundles: Vec<(usize, f64)> = vec![];
        for (b, share) in (came.steps..k + 1).map(|s| self.bundles.of(s)) {
            match bundles.last_mut().filter(|last| last.0 == b + 1) {
                Some(last) => last.1 += share,
                None => bundles.push((b + 1, share)),
            }
        }
        self.add(came.steps + 1..k + 2, &bundles, &mut came.sum);
        came.steps = k + 1;
    }

    /// Is pixel `i` still as it was before anything `came`, but for lamps that are seen
    /// themselves, and haze? Nobody knows if it shows no surface that a lamp could light,
    /// but only the lamp itself.
    #[inline(always)]
    pub fn waits(&self, i: usize, came: &Came) -> Option<bool> {
        let first = self.first[i] as usize;
        (first > 0).then(|| first > came.steps)
    }

    /// Add the light with an edge that is kept in `places`, and of the other such shares
    /// of what is in these `bundles`.
    fn add(&self, places: Range<usize>, bundles: &[(usize, f64)], to: &mut Kinds<[f64; 3]>) {
        let (w, all) = (self.standing.w, self.bundles.places());
        let (rest, edged) = to.split_at_mut(EDGED);
        // Bands of tiles, each of which has rows of its own.
        let across = w.div_ceil(TILE);
        let band = |i: usize| self.rects.iter().enumerate().skip(i * across).take(across);
        let at = |pixel: usize, [x0, _, tw, _]: &[usize; 4]| pixel / tw * w + x0 + pixel % tw;
        let add = |s: &mut [f64; 3], light: V3, share: f64| *s = [s[0] + light.x as f64 * share, s[1] + light.y as f64 * share, s[2] + light.z as f64 * share];
        for (light, sum) in self.rest.iter().zip(rest).filter(|(light, _)| !light.is_empty()) {
            par::chunks_mut(sum, w * TILE, |i, rows| {
                for (_, rect) in band(i) {
                    let [x0, y0, tw, th] = *rect;
                    // Before it are all lines above and the tiles to the left.
                    let light = &light[(y0 * w + x0 * th) * all..];
                    for (place, share) in bundles {
                        let some = &light[place * tw * th..][..tw * th];
                        some.iter().enumerate().filter(|(_, p)| **p != 0).for_each(|(pixel, p)| add(&mut rows[at(pixel, rect)], unpacked(*p), *share));
                    }
                }
            });
        }
        for (part, sum) in edged.iter_mut().enumerate() {
            par::chunks_mut(sum, w * TILE, |i, rows| {
                for (tile, rect) in band(i) {
                    let edges = &self.edges[tile];
                    let from = edges.partition_point(|e| (e.place as usize) < places.start);
                    let some = edges[from..].iter().take_while(|e| (e.place as usize) < places.end);
                    some.filter(|e| e.part as usize == part).for_each(|e| add(&mut rows[at(e.pixel as usize, rect)], e.light, 1.0));
                }
            });
        }
    }

    /// Bytes that the light takes up at most.
    pub fn size(&self) -> usize {
        self.rest.iter().map(|r| size_of_val(&r[..])).sum::<usize>() + self.edges.iter().map(|e| size_of_val(&e[..])).sum::<usize>()
    }

    /// How many pictures share a step for light without an edge.
    pub fn bundled(&self) -> usize {
        self.bundles.each()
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

    /// The same before any light of a lamp has come or gone.
    pub fn before(&self, off: bool) -> Moment {
        if off { self.standing() } else { self.always.each_ref().map(|v| v.iter().map(|a| V3::new(a[0] as f32, a[1] as f32, a[2] as f32)).collect()) }
    }

    /// The same with the lamps on since ever.
    pub fn standing(&self) -> Moment {
        from_fn(|k| self.all[k].iter().zip(&self.always[k]).map(|(s, a)| V3::new((s[0] + a[0]) as f32, (s[1] + a[1]) as f32, (s[2] + a[2]) as f32)).collect())
    }
}

/// Pixels that are worked out in one go.
const ROW: usize = 4096;

#[cfg(test)]
mod tests {
    use super::*;

    /// A film as somebody writes it: lamps that go out after a second at 2 ns a second,
    /// 5 ns from the lens.
    #[test]
    fn a_picture_shows_what_has_come_by_then() {
        let flight = |off| Flight { pace: 2.0, after: 1.0, off };
        let times: Vec<f32> = (0..9).map(|k| k as f32 * 0.25).collect();
        let (on, steps) = Gate::new(&flight(false), 5.0, &times, 0.05, 2.0);
        // Until then all pictures are the same, and the shutter is not open for so long that
        // one of them could show anything.
        assert_eq!(steps, [0, 0, 0, 0, 1, 2, 3, 4, 5]);
        assert!(on.ends[0] <= 5.0 - 0.5 * on.open);
        for (k, want) in [5.0, 5.5, 6.0, 6.5, 7.0].into_iter().enumerate() {
            assert!((on.ends[k + 1] - want).abs() < 1e-5, "{:?}", on.ends);
        }
        assert!((on.open - 0.1).abs() < 1e-6 && on.until.is_none());
        // The last light of lamps that go out is all there is then, also if only the first
        // few pictures are asked for.
        assert_eq!(Gate::new(&flight(true), 5.0, &times[..2], 0.05, 2.0).0.until, Some(7.0));
    }

    /// Lamps that are drawn come step by step: a ball from its middle to its rim.
    #[test]
    fn the_near_parts_of_a_lamp_are_the_first() {
        let steps = Steps { ends: (0..60).map(|k| 95.0 + k as f32 * 0.25).collect(), open: 0.0, until: None, bundles: Bundles::new(60, 1) };
        let at = V3::new(0.0, 0.0, -100.0);
        let ball = LightShape::Sphere { c: at, r: 4.0 };
        let tube = LightShape::Rect { c: at, u: V3::new(30.0, 0.0, 0.0), v: V3::new(0.0, 0.5, 0.0) };
        for (shape, first, half, last) in [(ball, 96.0, 97.17, 100.0), (tube, 100.0, 102.2, 104.5)] {
            let shares = turns(&Light::new(shape, V3::ONE), V3::ZERO, &steps);
            let way = |place: u32| 95.0 + (place - 1) as f32 * 0.25;
            assert!((shares.iter().map(|s| s.1).sum::<f32>() - 1.0).abs() < 1e-5);
            let mut sum = 0.0;
            let middle = shares.iter().find(|s| { sum += s.1; sum >= 0.5 }).unwrap().0;
            let got = [shares[0].0, middle, shares.last().unwrap().0].map(way);
            let near = |(a, b): (f32, f32)| (a - b).abs() < 0.3;
            assert!(got.into_iter().zip([first, half, last]).all(near), "{got:?}");
        }
    }

    /// As many pictures share a step as have to, and no more.
    #[test]
    fn long_and_large_films_find_room() {
        let each = |w: usize, h: usize, n| bundled(w * h, n).each();
        assert_eq!([each(960, 540, 1080), each(1920, 1080, 960), each(1920, 1080, 40)], [1, 4, 1]);
        for n in [1, 2, 7, 240, 1500] {
            assert!((bundled(1920 * 1080, n).places() * 1920 * 1080 * KINDS * 4) as u64 <= ROOM);
        }
    }
}
