//! Small things far out of focus.
//!
//! A path finds such a thing only if it leaves through the one spot of the
//! pupil that sees it, which almost none do: the discs of city lights, and of
//! snowflakes in front of a lantern, stay speckled at any affordable number of
//! samples. But their image is known. Every point of the film sees the thing
//! through one small patch of the pupil; here that patch is computed, checked
//! against the outline of the pupil and tested for things in the way (`spot`).
//! Lamps are as bright as they say; what other things send to the lens is
//! found by a few paths aimed at each of them (`speck`). Paths of the picture
//! ignore all these, so nothing is counted twice. The sun is such a lamp too;
//! where it is almost in focus it gets more samples instead (`sun`).

mod speck;
mod spot;
mod sun;

use crate::frame::{Frame, Settings};
use crate::lens::Lens;
use crate::media;
use crate::prepare::Prepared;
use em_base::{par, V3};
use em_field::Machine;
use em_scene::{Camera, Light, Scene};
use spot::Spot;
pub(crate) use spot::Image;
pub use sun::SunSeen;

/// Largest image of a thing, relative to its blur disc, that is drawn here;
/// anything larger is found by paths often enough.
const SMALL: f32 = 0.75;
/// Instants during the exposure at which a lamp is looked at, and how many of
/// them each row of the picture shows, each with its own rays per pixel. A twig
/// that moves in front of a lamp cuts its disc in so many steps.
const INSTANTS: usize = 16;
const OF_ROW: usize = 4;
/// Rows of the picture that are drawn together.
const BAND: usize = 8;

/// The things of a scene that are drawn instead of found.
#[derive(Default)]
pub struct Bokeh {
    sun: Option<Light>,
    lamps: Vec<usize>,
    specks: Vec<usize>,
    /// By item.
    drawn: Vec<Option<Drawn>>,
}

#[derive(Copy, Clone, PartialEq)]
enum Drawn {
    Lamp,
    Speck,
}

impl Bokeh {
    /// For pictures `w` pixels wide, with the `sun` in the sky.
    pub fn new(scene: &Scene, sun: Option<Light>, w: usize) -> Bokeh {
        if scene.camera.panorama {
            return Bokeh { drawn: vec![None; scene.items.len()], ..Bokeh::default() };
        }
        let lens = Lens::new(&scene.camera);
        let is_lost = |s: Spot| s.is_lost(&lens, 2.0 / w as f32);
        let is_lamp = |i: usize| Spot::of_lamp(scene, i, 0.5).is_some_and(is_lost);
        let kind = |i: usize| match &scene.items[i] {
            item if item.off_camera => None,
            item if item.light.is_some() => is_lamp(i).then_some(Drawn::Lamp),
            // Others would miss its shadow and its image in a mirror.
            item => (item.no_shadow && speck::is_small(item, &scene.camera, w)).then_some(Drawn::Speck),
        };
        let drawn: Vec<_> = (0..scene.items.len()).map(kind).collect();
        let all = |k: Drawn| (0..drawn.len()).filter(|&i| drawn[i] == Some(k)).collect();
        let sun = sun.filter(|sun| Spot::of_sun(&scene.camera, sun, 0.5).is_some_and(is_lost));
        Bokeh { sun, lamps: all(Drawn::Lamp), specks: all(Drawn::Speck), drawn }
    }

    /// Is this item a lamp whose direct image is drawn here?
    #[inline(always)]
    pub fn draws(&self, item: u32) -> bool {
        self.drawn[item as usize] == Some(Drawn::Lamp)
    }

    /// Is the direct image of the sun drawn here?
    #[inline(always)]
    pub fn draws_sun(&self) -> bool {
        self.sun.is_some()
    }

    /// Is this item something small that nothing else needs to know of?
    pub fn has_speck(&self, item: usize) -> bool {
        self.drawn[item] == Some(Drawn::Speck)
    }

    /// Lay them over a picture of everything else.
    pub fn draw(&self, r: &Prepared, set: &Settings, f: &mut Frame) {
        let (w, h, cam) = (set.w, set.h, &r.scene.camera);
        let lens = Lens::new(cam);
        let mut spots: Vec<Spot> = self.shining(r, set.seed).into_iter().map(|s| s.eased(&lens, 2.0 / w as f32)).collect();
        if !self.specks.is_empty() {
            spots.extend(speck::spots(r, set, &self.specks, f.usual()));
        }
        // Close to the focus the errors of the lens are part of the blur.
        let plain = Camera { flaws: 0.0, ..cam.clone() };
        let plain = Lens::new(&plain);
        let rows: Vec<_> = spots.iter().map(|s| s.rows(w, h, &lens)).collect();
        par::chunks_mut(&mut f.overlay, w * BAND, |band, lines| {
            let mut machine = Machine::default();
            for (spot, _) in spots.iter().zip(&rows).filter(|(_, r)| r.start < (band + 1) * BAND && r.end > band * BAND) {
                let lens = if spot.plain { &plain } else { &lens };
                for (k, line) in lines.chunks_mut(w).enumerate() {
                    spot.draw(r, lens, band * BAND + k, line, h, &mut machine);
                }
            }
        });
    }

    /// The lamps and the sun, some times each.
    fn shining(&self, r: &Prepared, seed: u32) -> Vec<Spot> {
        let mut spots = vec![];
        for (k, sun) in (0..INSTANTS).flat_map(|k| self.sun.iter().map(move |s| (k, s))) {
            let Some(mut spot) = Spot::of_sun(&r.scene.camera, sun, instant(k).0) else { continue };
            let (eye, d, _) = spot.sight();
            let haze = r.scene.haze.map_or(V3::ONE, |h| media::through_haze(&h, eye, d, r.haze_ahead(&h, eye, d)));
            spot.light = sun.emit * haze / OF_ROW as f32;
            spot.seed = seed;
            (spot.instant, spot.at, spot.turn) = (k as u32, instant(k).1, Some(turn(k)));
            spots.push(spot);
        }
        for &i in &self.lamps {
            for k in 0..INSTANTS {
                let Some(mut spot) = Spot::of_lamp(r.scene, i, instant(k).0) else { continue };
                let (eye, d, dist) = spot.sight();
                spot.light = r.lights.radiance(r.scene.items[i].light.expect("a lamp"), eye, d, dist) * passes(r, eye, d, dist) / OF_ROW as f32;
                spot.seed = seed;
                (spot.instant, spot.at, spot.turn) = (k as u32, instant(k).1, Some(turn(k)));
                if spot.light.luma() > 0.0 {
                    spots.push(spot);
                }
            }
        }
        spots
    }
}

/// When number `k` of them is, as a part of the exposure, and the place in every
/// pixel that it looks through.
fn instant(k: usize) -> (f32, (f32, f32)) {
    let s = (k as f32 + 0.5) / INSTANTS as f32;
    (s, (s, [0.375, 0.875, 0.125, 0.625][k % 4]))
}

/// The rows that show instant `k`, counted by `OF_ROW`. Those of one row are
/// spread evenly over the exposure and over the pixel.
fn turn(k: usize) -> usize {
    (k + k / OF_ROW) % OF_ROW
}

/// Share of the light that air and haze let through to `eye` over `dist` cm.
fn passes(r: &Prepared, eye: V3, d: V3, dist: f32) -> V3 {
    let haze = r.scene.haze.map_or(V3::ONE, |h| media::through_haze(&h, eye, d, dist));
    let air = r.sky.as_ref().map_or(V3::ONE, |s| s.between(d, dist).1);
    haze * air
}
