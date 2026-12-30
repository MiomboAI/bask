//! Things that rush by: what flies or tumbles so fast that its outline is
//! smeared over the picture while the shutter is open.
//!
//! Some samples of a pixel in such a smear meet the thing and others what lies
//! behind it, as luck will have it, and no other frame shows the same. So the
//! picture is taken as if these things were off camera, and they are taken by
//! themselves (`Cut`), as they would look before nothing at all, with more
//! samples. The filter knows how smooth they have to be along their way. And
//! what lies behind them is as well known as if they had never come.
//!
//! What they look like and how much of a pixel they cover is told apart: only
//! samples that have met one say anything of its light, and all of them of the
//! other. Along an outline many more only see whether anything is there.

use crate::bokeh::Bokeh;
use crate::camera::Projection;
use crate::frame::{Frame, Overlay, Settings};
use crate::plan::SIDE;
use crate::trail::{Streaks, Trail};
use em_base::{par, V3x8, Xf8, LANES, V3};
use em_scene::{Item, Scene};
use std::array::from_fn;
use std::f32::consts::TAU;

/// How far an outline has to get to be one of a thing that rushes by, pixels.
/// Slower things are the same from frame to frame.
const FAST: f32 = 4.0;
/// And how far as a share of its own size: of a large thing that gets no
/// further, most is the same from frame to frame.
const FAR: f32 = 0.15;
/// Directions in which outlines are compared.
const WAYS: usize = 16;
/// Most corners of a thing that are asked for its outline.
const CORNERS: usize = 16384;
/// How far the ends of a smear may spill over when it is smoothed, as a share
/// of the way: a `Cut` has room for that.
const SPILL: f32 = 0.2;
/// Samples of a pixel that bring light, of all those that look, unless the
/// picture has more paths than that.
pub const LIT: u32 = 8;
/// Samples that see whether anything is there, of a pixel at an outline.
pub const TOUCHES: u32 = 32;

/// What a picture is taken of.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Cast {
    /// Everything but the things that rush by.
    Rest,
    /// Those alone. Anything else hides them where it is in front of them, and
    /// is nothing where it is not.
    Rush,
}

impl Cast {
    pub const ALL: [Cast; 2] = [Cast::Rest, Cast::Rush];
}

/// The things that rush through a picture.
#[derive(Default)]
pub struct Rush {
    /// By item: is it one of them?
    items: Vec<bool>,
    /// The parts of the picture that they sweep over, `[x, y, w, h]`: none
    /// overlaps another.
    parts: Vec<[usize; 4]>,
    /// Where in these they are, and where things are smeared that are part of
    /// the picture.
    streaks: Streaks,
    rest: Streaks,
    /// Where things are in the picture when the shutter opens and closes.
    ends: Option<[Projection; 2]>,
}

/// What samples say of things that rush by: of one, or the mean of several.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// Has it met one of them?
    pub met: f32,
    /// Or something else in front of them?
    pub hid: f32,
    /// How far what it has met gets while the shutter is open, pixels to the
    /// right and down.
    pub way: [f32; 2],
    /// How many samples say so.
    pub looks: f32,
}

impl Told {
    /// Something else, `t` cm from the lens, where things rush by at the
    /// distance `away`.
    pub(crate) fn other(t: f32, away: f32) -> Told {
        Told { hid: (t < away) as u32 as f32, ..Told::default() }
    }

    /// The mean, if this is a sum.
    pub(crate) fn mean(&self) -> Told {
        let k = if self.looks > 0.0 { 1.0 / self.looks } else { 0.0 };
        Told { met: self.met * k, hid: self.hid * k, way: self.way.map(|v| v * k), ..*self }
    }

    pub(crate) fn add(&mut self, more: &Told, weight: f32) {
        self.met += more.met * weight;
        self.hid += more.hid * weight;
        self.way = from_fn(|k| self.way[k] + more.way[k] * weight);
        self.looks += weight;
    }

    /// Do two pixels show the same of them?
    pub(crate) fn like(&self, other: &Told) -> bool {
        (self.met, self.hid) == (other.met, other.hid)
    }
}

/// Things that rush by, in a part of the picture that they sweep over. The
/// frame shows them as if they covered all of every pixel: samples that have met
/// anything else are not in it.
#[derive(Clone)]
pub struct Cut {
    /// Where its left upper corner is in the picture.
    pub at: [usize; 2],
    pub frame: Frame,
    /// By pixel, the mean of what samples have told, if there are any.
    pub told: Vec<Told>,
}

impl Cut {
    /// Does it have something of line `y` of the picture?
    pub(crate) fn meets(&self, y: usize) -> bool {
        (self.at[1]..self.at[1] + self.frame.h).contains(&y)
    }

    /// What a pixel of the picture shows of it as rendered. Nothing outside.
    pub fn raw(&self, x: usize, y: usize) -> Overlay {
        let [x, y] = [x.wrapping_sub(self.at[0]), y.wrapping_sub(self.at[1])];
        if x >= self.frame.w || y >= self.frame.h {
            return Overlay::NOTHING;
        }
        let i = y * self.frame.w + x;
        let met = self.told[i].met;
        Overlay { light: self.frame.radiance(i) * met, left: 1.0 - met }
    }
}

impl Rush {
    /// Nothing rushes through a picture that has to be exact: it is taken as a
    /// whole.
    pub fn new(scene: &Scene, bokeh: &Bokeh, set: &Settings) -> Rush {
        let (cam, w, h) = (&scene.camera, set.w, set.h);
        if set.exact || cam.panorama {
            return Rush::default();
        }
        let ends = [0.0, 1.0].map(|s| Projection::at(cam, s, w, h));
        let trails = par::map(scene.items.len(), |i| {
            let item = &scene.items[i];
            let trail = if bokeh.has(i) { None } else { Trail::new(item, cam, w, h) };
            trail.map(|t| (rushes(item, &t, &ends), t))
        });
        let items: Vec<bool> = trails.iter().map(|t| t.as_ref().is_some_and(|t| t.0)).collect();
        let (fast, slow): (Vec<_>, Vec<_>) = trails.into_iter().flatten().partition(|t| t.0);
        let fast: Vec<Trail> = fast.into_iter().map(|t| t.1.alone()).collect();
        let slow: Vec<Trail> = slow.into_iter().map(|t| t.1).collect();
        Rush { items, parts: parts(&fast, w, h), streaks: Streaks::new(&fast, w, h), rest: Streaks::new(&slow, w, h), ends: Some(ends) }
    }

    /// Is this item one of them?
    #[inline(always)]
    pub fn has(&self, item: u32) -> bool {
        self.items.get(item as usize).is_some_and(|fast| *fast)
    }

    /// The parts of the picture that they sweep over.
    pub fn parts(&self) -> &[[usize; 4]] {
        &self.parts
    }

    /// Least number of samples that a pixel needs for what is taken.
    pub fn samples(&self, cast: Cast, x: usize, y: usize) -> u32 {
        match cast {
            Cast::Rest => self.rest.samples(x, y),
            Cast::Rush => self.streaks.samples(x, y),
        }
    }

    /// How far from the lens the nearest of them comes by.
    pub fn away(&self, x: usize, y: usize) -> f32 {
        self.streaks.away(x, y)
    }

    /// What is to be told of a place on one of them, `pos` in its own space.
    pub(crate) fn told(&self, item: &Item, pos: V3) -> Told {
        let Some(ends) = &self.ends else { return Told::default() };
        let at = |k: usize| ends[k].of(item.xf[k].point(pos));
        let way = match [at(0), at(1)] {
            [Some(a), Some(b)] => [b.0 - a.0, b.1 - a.1],
            _ => [0.0; 2],
        };
        Told { met: 1.0, way, ..Told::default() }
    }
}

/// Does a thing rush by on this `trail`? What the lens smears more than its way
/// does is soft from frame to frame, too, and may cover all of the picture: no
/// number of looks would do.
fn rushes(item: &Item, trail: &Trail, ends: &[Projection; 2]) -> bool {
    sweep(item, ends) >= trail.blur.max(FAST).max(FAR * trail.reach)
}

/// How far the outline of a thing gets in the picture while the shutter is
/// open, pixels. That of a record stays where it is, however fast it turns.
/// Nothing for what comes from behind the lens.
fn sweep(item: &Item, ends: &[Projection; 2]) -> f32 {
    let mesh = &item.shape.mesh;
    let step = mesh.p.len().div_ceil(CORNERS).max(1);
    let corners: Vec<usize> = (0..mesh.p.len()).step_by(step).collect();
    let ways: [(f32, f32); WAYS] = from_fn(|k| (k as f32 * TAU / WAYS as f32).sin_cos());
    let outline = |k: usize| {
        let place = Xf8::load([&item.xf[k]; LANES]);
        let mut far = [f32::NEG_INFINITY; WAYS];
        for some in corners.chunks(LANES) {
            let corner = |l: usize| {
                let i = some[l.min(some.len() - 1)];
                mesh.p[i] + mesh.motion.get(i).map_or(V3::ZERO, |m| *m * k as f32)
            };
            let (seen, x, y) = ends[k].eight(place.point(V3x8::from_lanes(corner)));
            if !seen.all() {
                return None;
            }
            let (x, y) = ends[k].held(x, y);
            for (far, (s, c)) in far.iter_mut().zip(&ways) {
                *far = (x * *c + y * *s).to_array().into_iter().fold(*far, f32::max);
            }
        }
        Some(far)
    };
    match [outline(0), outline(1)] {
        [Some(a), Some(b)] => a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max),
        _ => 0.0,
    }
}

/// Rectangles that hold all `trails`, as far as they are in the picture. Those
/// that would overlap are one.
fn parts(trails: &[Trail], w: usize, h: usize) -> Vec<[usize; 4]> {
    let mut parts: Vec<[usize; 4]> = vec![];
    for t in trails {
        let [left, up, right, down] = t.around(SPILL);
        let from = |v: f32, n: usize| (v.max(0.0) as usize).min(n) / SIDE * SIDE;
        let to = |v: f32, n: usize| (v.max(0.0).ceil() as usize).next_multiple_of(SIDE).min(n);
        let mut own = [from(left, w), from(up, h), to(right, w), to(down, h)];
        if own[0] >= own[2] || own[1] >= own[3] {
            continue;
        }
        // Grown together with one, it may reach others.
        while let Some(k) = parts.iter().position(|p| own[0] < p[2] && p[0] < own[2] && own[1] < p[3] && p[1] < own[3]) {
            let p = parts.swap_remove(k);
            own = [own[0].min(p[0]), own[1].min(p[1]), own[2].max(p[2]), own[3].max(p[3])];
        }
        parts.push(own);
    }
    parts.iter().map(|[x, y, right, down]| [*x, *y, right - x, down - y]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;
    use em_base::{v3, Xf};
    use std::f32::consts::FRAC_PI_2;
    use em_geo::{shapes, Shape};
    use em_scene::Camera;
    use std::sync::Arc;

    const W: usize = 320;
    const H: usize = 180;

    fn camera() -> Camera {
        Camera { xf: [Xf::look_at(v3(0.0, 0.0, 100.0), V3::ZERO, V3::Y); 2], focus: [100.0; 2], ..Camera::default() }
    }

    /// A round, flat thing 20 cm across, seen from its axis.
    fn disc(xf: [Xf; 2]) -> Item {
        let shape = Arc::new(Shape::new(shapes::lathe(&[(0.0, 0.0), (10.0, 0.0), (10.0, 1.0), (0.0, 1.0)], 96)));
        let facing = Xf::rotate(V3::X, FRAC_PI_2);
        Item { shape, xf: xf.map(|x| x * facing), materials: vec![], id: 0, light: None, no_shadow: false, off_camera: false }
    }

    #[test]
    fn a_turning_record_stays_in_the_picture() {
        let ends = [0.0, 1.0].map(|s| Projection::at(&camera(), s, W, H));
        let turned = sweep(&disc([Xf::ID, Xf::rotate(V3::Z, 0.5)]), &ends);
        assert!(turned < 0.3, "its outline gets {turned} pixels far");
        // One cm is so many pixels.
        let cm = ends[0].of(V3::X).unwrap().0 - ends[0].of(V3::ZERO).unwrap().0;
        let thrown = sweep(&disc([Xf::ID, Xf::translate(v3(6.0, 0.0, 0.0))]), &ends);
        assert!((thrown - 6.0 * cm).abs() < 0.05 * thrown, "it gets {thrown} pixels far, {} would be right", 6.0 * cm);
    }

    /// What stands right beside the lens gets thousands of pixels far when that
    /// moves by a hair, all of them outside of the picture.
    #[test]
    fn what_stands_beside_the_lens_stays_in_the_picture() {
        let moving = |by: f32| Camera { xf: [0.0, by].map(|z| Xf::translate(v3(0.0, 0.0, -z)) * camera().xf[0]), ..camera() };
        let beside = disc([Xf::translate(v3(14.0, 0.0, 98.0)); 2]);
        let far = |by: f32| sweep(&beside, &[0.0, 1.0].map(|s| Projection::at(&moving(by), s, W, H)));
        assert_eq!(far(0.2), 0.0);
        // What comes into the picture from there does rush.
        let thrown = sweep(&disc([Xf::translate(v3(60.0, 0.0, 0.0)), Xf::translate(v3(20.0, 0.0, 0.0))]), &[0.0, 1.0].map(|s| Projection::at(&camera(), s, W, H)));
        assert!(thrown > FAST, "it gets {thrown} pixels far");
    }

    /// A blade of grass at the lens is a veil over the whole picture, however
    /// it moves. The same in focus rushes by.
    #[test]
    fn what_the_lens_smears_more_than_its_way_stays_in_the_picture() {
        let open = Camera { fstop: 2.0, ..camera() };
        let flies = |z: f32, by: f32| {
            let item = disc([0.0, by].map(|x| Xf::translate(v3(x, 0.0, z)) * Xf::scale(V3::splat(0.1))));
            let trail = Trail::new(&item, &open, W, H).expect("it moves");
            (rushes(&item, &trail, &[0.0, 1.0].map(|s| Projection::at(&open, s, W, H))), trail.blur)
        };
        let ((near, veil), (far, sharp)) = (flies(88.0, 0.3), flies(0.0, 8.0));
        assert!(!near && veil > 35.0, "a veil {veil} pixels wide");
        assert!(far && sharp < 1.0, "blurred by {sharp} pixels");
    }

    /// Most of what is large and gets a little way only is the same in the
    /// frames around.
    #[test]
    fn what_is_large_has_to_get_further() {
        let camera = camera();
        let flies = |(size, by): (f32, f32)| {
            let item = disc([0.0, by].map(|x| Xf::translate(v3(x, 0.0, 0.0)) * Xf::scale(V3::splat(size))));
            let trail = Trail::new(&item, &camera, W, H).expect("it moves");
            rushes(&item, &trail, &[0.0, 1.0].map(|s| Projection::at(&camera, s, W, H)))
        };
        assert_eq!([(1.0, 1.0), (0.1, 1.0), (1.0, 4.0)].map(flies), [false, true, true]);
    }

    /// Every pixel is taken once at most, and none is left out that a thing
    /// comes by.
    #[test]
    fn parts_hold_all_ways_and_never_overlap() {
        let mut rng = Rng::new(7);
        for n in 1..40 {
            let mut place = || v3(80.0 * rng.f() - 40.0, 50.0 * rng.f() - 25.0, 20.0 * rng.f());
            let small = |way: [V3; 2]| Item { xf: way.map(|p| Xf::translate(p) * Xf::scale(V3::splat(0.1))), ..disc([Xf::ID; 2]) };
            let trails: Vec<Trail> = (0..n).filter_map(|_| Trail::new(&small([place(), place()]), &camera(), W, H)).collect();
            let parts = parts(&trails, W, H);
            let mut taken = vec![0; W * H];
            for [x, y, w, h] in &parts {
                assert!(x + w <= W && y + h <= H && w * h > 0, "{x} {y} {w} {h}");
                (*y..y + h).for_each(|y| taken[y * W + x..y * W + x + w].iter_mut().for_each(|t| *t += 1));
            }
            assert!(taken.iter().all(|t| *t < 2), "{n} things: two parts overlap");
            let streaks = Streaks::new(&trails, W, H);
            let held = |i: usize| taken[i] == 1 || streaks.samples(i % W, i / W) == 0;
            assert!((0..W * H).all(held), "{n} things: one leaves its part");
        }
    }
}
