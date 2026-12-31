//! Small things far out of focus.
//!
//! A path finds such a thing only if it leaves through the one spot of the
//! pupil that sees it, which almost none do: the discs of city lights, and of
//! snowflakes in front of a lantern, stay speckled at any affordable number of
//! samples. But their image is known. Every point of the film sees the thing
//! through one small patch of the pupil; here that patch is computed, checked
//! against the outline of the pupil (`spot`), looked at for a whole row (`disc`) and
//! tested for things in the way (`hidden`), at whose edges its light bends (`bent`).
//! Lamps are as bright as they say; what other things send to the lens is
//! found by a few paths aimed at each of them (`speck`). Paths of the picture
//! ignore all these, so nothing is counted twice; but what glows, a firefly, they
//! find in mirrors, water and glass. The sun is such a lamp too;
//! where it is almost in focus it gets more samples instead (`sun`).

mod bent;
mod disc;
mod hidden;
mod parts;
mod speck;
mod spot;
mod sun;
mod uneven;

use crate::frame::{Overlay, Settings};
use crate::lens::Lens;
use crate::media;
use crate::prepare::Prepared;
use em_base::{par, V3};
use disc::Disc;
use em_scene::{Light, LightShape, Scene};
use hidden::Hidden;
use parts::Part;
use spot::Spot;
use std::ops::Range;
use uneven::Uneven;
pub(crate) use spot::Image;
pub use sun::SunSeen;

/// Largest image of a thing, relative to its blur disc, that is drawn as one disc.
/// Lamps that are larger are drawn in parts, until paths find them often enough.
const SMALL: f32 = 0.75;
/// Least blur of those, pixels: in focus they are as sharp as everything around.
const BLURRED: f32 = 3.0;
/// Instants during the exposure at which a lamp is looked at, and how many of
/// them each row of the picture shows, all in turns.
const INSTANTS: usize = 16;
const OF_ROW: usize = 4;
/// Every row shows all of them if the disc gets further than this meanwhile,
/// pixels, or rows next to each other would show it in different places. For
/// every pixel that it gets on there is one, up to the most.
const STILL: f32 = 2.0;
const MOST: f32 = 96.0;
/// Rows of the picture that are drawn together.
const BAND: usize = 8;
/// Pixels of discs with something before them that are kept at a time. A lamp that moves
/// far has a disc of its own for every instant: a hundred of them would fill any memory.
const AT_ONCE: usize = 1 << 24;

/// The things of a scene that are drawn instead of found.
#[derive(Default)]
pub struct Bokeh {
    sun: Option<Light>,
    lamps: Vec<(usize, Vec<Part>)>,
    specks: Vec<usize>,
    /// By item.
    drawn: Vec<Option<Drawn>>,
    /// Are lamps shown as they are in the middle of the exposure only?
    once: bool,
}

#[derive(Copy, Clone, PartialEq)]
enum Drawn {
    Lamp,
    /// In parts, over the dark thing itself, which hides what is behind it.
    Large,
    Speck,
    /// One that glows: all but the camera see it as anything else.
    Glowing,
}

impl Bokeh {
    /// For pictures `w` pixels wide, with the `sun` in the sky.
    pub fn new(scene: &Scene, sun: Option<Light>, w: usize) -> Bokeh {
        if scene.camera.panorama {
            return Bokeh::none(scene);
        }
        let (lens, pixel) = (Lens::new(&scene.camera), 2.0 / w as f32);
        let is_lost = |s: &Spot| s.is_lost(&lens, pixel);
        let mut lamps = vec![];
        let mut lamp = |i: usize, light: u32| {
            let spot = Spot::of_lamp(scene, i, 0.5)?;
            let round = !matches!(scene.lights[light as usize].shape, LightShape::Rect { .. });
            let (kind, parts) = match is_lost(&spot) {
                true => (Drawn::Lamp, vec![Part::WHOLE]),
                false if spot.reach() < BLURRED * pixel => return None,
                false => (Drawn::Large, Part::all(spot.half(), round)?),
            };
            lamps.push((i, parts));
            Some(kind)
        };
        let kind = |i: usize| match &scene.items[i] {
            item if item.off_camera => None,
            item if item.light.is_some() => lamp(i, item.light?),
            // Others would miss its shadow and its image in a mirror.
            item if !item.no_shadow || !speck::is_small(item, &scene.camera, w) => None,
            item if item.materials.iter().any(|m| m.emits()) => Some(Drawn::Glowing),
            _ => Some(Drawn::Speck),
        };
        let drawn: Vec<_> = (0..scene.items.len()).map(kind).collect();
        let specks = (0..drawn.len()).filter(|&i| matches!(drawn[i], Some(Drawn::Speck | Drawn::Glowing))).collect();
        let sun = sun.filter(|sun| Spot::of_sun(&scene.camera, sun, 0.5).is_some_and(|s| is_lost(&s)));
        Bokeh { sun, lamps, specks, drawn, once: false }
    }

    /// The same for a sketch: nothing but lamps and the sun, in the middle of the exposure.
    pub fn lamps(scene: &Scene, sun: Option<Light>, w: usize) -> Bokeh {
        Bokeh { once: true, ..Bokeh::new(scene, sun, w).without_specks() }
    }

    /// Leave it to paths to find what does not shine by itself.
    pub fn without_specks(mut self) -> Bokeh {
        for i in std::mem::take(&mut self.specks) {
            self.drawn[i] = None;
        }
        self
    }

    /// What `draw` lays over a picture for every lamp, with its place among the
    /// items of the scene, and for the sun by itself.
    pub fn draw_each(&self, r: &Prepared, set: &Settings) -> Vec<(Option<usize>, Vec<Overlay>)> {
        let alone = |sun: Option<Light>, lamps: Vec<(usize, Vec<Part>)>| {
            Bokeh { sun, lamps, once: self.once, ..Bokeh::default() }.draw(r, set, || 0.0)
        };
        let sun = self.sun.iter().map(|sun| (None, alone(Some(sun.clone()), vec![])));
        sun.chain(self.lamps.iter().map(|(i, parts)| (Some(*i), alone(None, vec![(*i, parts.clone())])))).collect()
    }

    /// Where none is drawn.
    pub fn none(scene: &Scene) -> Bokeh {
        Bokeh { drawn: vec![None; scene.items.len()], ..Bokeh::default() }
    }

    /// Is this item something that shines, whose direct image is drawn here, and that the
    /// camera looks through as it is so small?
    #[inline(always)]
    pub fn draws(&self, item: u32) -> bool {
        matches!(self.drawn[item as usize], Some(Drawn::Lamp | Drawn::Glowing))
    }

    /// Is it a lamp that is there for the camera, but dark, as its light is drawn here?
    #[inline(always)]
    pub fn darkens(&self, item: u32) -> bool {
        self.drawn[item as usize] == Some(Drawn::Large)
    }

    /// Is anything of this item drawn here?
    pub fn has(&self, item: usize) -> bool {
        self.drawn[item].is_some()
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

    /// What lies over a picture of everything else, or nothing at all. A pixel of that is
    /// mostly as bright as `usual`.
    pub fn draw(&self, r: &Prepared, set: &Settings, usual: impl FnOnce() -> f32) -> Vec<Overlay> {
        let (w, h, cam) = (set.w, set.h, &r.scene.camera);
        let lens = Lens::new(cam);
        let mut spots: Vec<Spot> = self.shining(r, set).into_iter().map(|s| s.eased(&lens, 2.0 / w as f32)).collect();
        if !self.specks.is_empty() {
            spots.extend(speck::spots(r, set, &self.specks, usual()));
        }
        if spots.is_empty() {
            return vec![];
        }
        let mut over = vec![Overlay::NOTHING; w * h];
        // What a row shows of a thing that stands still is drawn together.
        let together: Vec<&[Spot]> = spots.chunk_by(|a, b| a.when.turn.is_some() && b.when.turn == a.when.turn && b.when.rank == a.when.rank + 1).collect();
        let discs: Vec<Disc> = par::map(together.len(), |i| Disc::new(together[i], r, &lens, (w, h)));
        let lamps: Vec<&[Disc]> = discs.chunk_by(|a, b| a.turn().is_some_and(|turn| b.turn() == Some(turn + 1))).collect();
        let kept = |discs: &&[Disc]| if discs.iter().all(|d| d.open) { 0 } else { discs[0].rows.len().pow(2) };
        for some in batches(lamps.iter().map(kept), AT_ONCE) {
            let lamps = &lamps[some];
            let hidden = Hidden::all(lamps, r, (w, h));
            par::chunks_mut(&mut over, w * BAND, |band, lines| {
                let here = |d: &&Disc| d.rows.start < (band + 1) * BAND && d.rows.end > band * BAND;
                for (discs, hidden) in lamps.iter().zip(&hidden) {
                    for disc in discs.iter().filter(here) {
                        for (k, line) in lines.chunks_mut(w).enumerate() {
                            disc.draw(cam, band * BAND + k, line, h, hidden.as_ref());
                        }
                    }
                }
            });
        }
        over
    }

    /// The lamps and the sun, some times each.
    fn shining(&self, r: &Prepared, set: &Settings) -> Vec<Spot> {
        let mut spots = vec![];
        let mut add = |at: &dyn Fn(f32) -> Option<Spot>, uneven: Uneven, light: &dyn Fn(&Spot) -> V3| {
            let far = at(0.0).zip(at(1.0)).map_or(0.0, |(a, b)| a.way(&b) * 0.5 * set.w as f32);
            for when in if self.once { vec![When::ONCE] } else { instants(far) } {
                let Some(mut spot) = at(when.s) else { continue };
                (spot.light, spot.seed) = (light(&spot) / when.of as f32, set.seed);
                (spot.when, spot.uneven) = (when, uneven);
                if spot.light.luma() > 0.0 {
                    spots.push(spot);
                }
            }
        };
        if let Some(sun) = &self.sun {
            add(&|s| Spot::of_sun(&r.scene.camera, sun, s), Uneven::default(), &|spot| {
                let (eye, d, _) = spot.sight();
                sun.emit * r.scene.haze.map_or(V3::ONE, |h| media::through_haze(&h, eye, d, r.haze_ahead(&h, eye, d)))
            });
        }
        for (i, part) in self.lamps.iter().flat_map(|(i, parts)| parts.iter().map(move |part| (*i, part))) {
            let lamp = r.scene.items[i].light.expect("a lamp");
            // All parts of one have the same bright side, as the whole has when it is smaller.
            add(&|s| Spot::of_part(r.scene, i, part, s), Uneven::of(r.scene.items[i].id, &r.scene.camera), &|spot| {
                let (eye, d, dist) = spot.sight();
                r.lights.radiance(lamp, eye, d, dist) * passes(r, eye, d, dist)
            });
        }
        spots
    }
}

/// Things of such sizes one after the other, as many together as come to no more than
/// `most`, or a single one that is larger.
fn batches(sizes: impl Iterator<Item = usize>, most: usize) -> Vec<Range<usize>> {
    let (mut all, mut sum): (Vec<Range<usize>>, usize) = (vec![], 0);
    for (i, size) in sizes.enumerate() {
        match all.last_mut() {
            Some(last) if sum + size <= most => (last.end, sum) = (i + 1, sum + size),
            _ => {
                all.push(i..i + 1);
                sum = size;
            }
        }
    }
    all
}

/// One of the instants at which a lamp is drawn.
#[derive(Copy, Clone)]
struct When {
    /// Shutter time in [0, 1], and the place in every pixel that it looks through.
    s: f32,
    at: (f32, f32),
    /// Number `rank` of those that a row shows, `of` them in all.
    rank: usize,
    of: usize,
    /// Which rows show it, counted by `OF_ROW`, if not all.
    turn: Option<usize>,
}

impl When {
    /// The middle of the exposure, in all rows.
    const ONCE: When = When { s: 0.5, at: (0.5, 0.5), rank: 0, of: 1, turn: None };
}

/// Those for a disc that gets so many pixels `far`. All that one row shows are
/// spread evenly over the exposure and over the pixel.
fn instants(far: f32) -> Vec<When> {
    if far <= STILL {
        let one = |k: usize| {
            let (turn, rank) = (k / OF_ROW, k % OF_ROW);
            // Each row has one from every fourth of the exposure and of the pixel. On
            // the whole none is earlier or further left than another: a row that looks
            // late in one fourth looks early in the next, or edges would have a comb.
            let there = |fourth: usize| {
                let late = if fourth == 1 || fourth == 2 { OF_ROW - 1 - turn } else { turn };
                (fourth as f32 + (late as f32 + 0.5) / OF_ROW as f32) / 4.0
            };
            let (s, x) = (there(rank), there([1, 3, 0, 2][rank]));
            When { s, at: (x, [0.375, 0.875, 0.125, 0.625][(turn + rank) % 4]), rank, of: OF_ROW, turn: Some(turn) }
        };
        return (0..INSTANTS).map(one).collect();
    }
    let of = far.ceil().clamp(INSTANTS as f32, MOST) as usize;
    // Points of a grid that is turned so that none are in line.
    let one = |k: usize| When { s: (k as f32 + 0.5) / of as f32, at: ((k as f32 * 0.754_877_7).fract(), (k as f32 * 0.569_840_3).fract()), rank: k, of, turn: None };
    (0..of).map(one).collect()
}

/// Share of the light that air and haze let through to `eye` over `dist` cm.
fn passes(r: &Prepared, eye: V3, d: V3, dist: f32) -> V3 {
    let haze = r.scene.haze.map_or(V3::ONE, |h| media::through_haze(&h, eye, d, dist));
    let air = r.sky.as_ref().map_or(V3::ONE, |s| s.between(d, dist).1);
    haze * air
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_have_everything_once_and_are_not_too_large() {
        let sizes = [3, 4, 0, 5, 20, 1, 1, 9, 2];
        let all = batches(sizes.iter().copied(), 10);
        assert_eq!(all.iter().cloned().flatten().collect::<Vec<_>>(), (0..sizes.len()).collect::<Vec<_>>());
        assert!(all.iter().all(|b| b.len() == 1 || sizes[b.clone()].iter().sum::<usize>() <= 10), "{all:?}");
        assert_eq!(all.len(), 6);
        assert!(batches([].into_iter(), 10).is_empty());
    }
}
