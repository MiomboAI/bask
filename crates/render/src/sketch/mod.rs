//! A quick picture: what a scene looks like, long before all of its light has
//! been followed.
//!
//! Light and colour are worked out at one place for every few pixels, by one look
//! at the lamps and one around. The looks follow a pattern that repeats from
//! place to place, so that neighbours on one surface have together seen lamps and
//! surroundings from all sides: their mean has no grain. Light that comes in a
//! second time round counts as the same everywhere.
//!
//! What every pixel shows is looked up, and it takes its colour from the places
//! around it that show the same surface. Only where they do not speak for it, at
//! patterns, at the edges of shadows, in mirrors and in glass, is it drawn by
//! itself.
//!
//! So it shows where things are, what they are made of and how they are lit, for a
//! fraction of what a traced picture costs. Left out are haze, smoke and flames, and the
//! light that clear things throw: where that is much of the picture it says so (`Lack`)
//! and draws nothing.

mod around;
mod blur;
mod brush;
mod draw;
mod edges;
mod eye;
mod grain;
mod lack;
mod lamps;
mod meet;
mod outside;
mod pattern;
mod places;
mod sides;
mod small;
mod smooth;
mod sun;
mod table;
mod windows;

use crate::camera::Projection;
use crate::frame::{Frame, Settings};
use crate::prepare::{Prepared, ShotCache};
use em_base::V3;
use em_scene::Scene;
use eye::Eye;
pub use lack::Lack;
use places::Places;

/// A picture, what a meter has to know of it (`small`), which item each pixel
/// hit first (`u32::MAX` for the sky, strided by `item_step`), and blur disc
/// radii in pixels when any surface is out of focus.
pub struct Sketch {
    pub w: usize,
    pub h: usize,
    pub px: Vec<V3>,
    pub small: Frame,
    pub item: Vec<u32>,
    pub item_step: usize,
    pub blur: Vec<f32>,
}

/// Shutter time at which everything is shown.
const MIDDLE: f32 = 0.5;

/// Draw one frame, unless it has too much of what no sketch shows. `cache` is that of
/// `render`; of the settings only the size counts.
pub fn sketch(scene: &Scene, cache: &mut ShotCache, set: &Settings) -> Result<Sketch, Lack> {
    let r = Prepared::for_sketch(scene, cache, set);
    let (eye, seen) = (Eye::new(&scene.camera, set), Projection::at(&scene.camera, MIDDLE, set.w, set.h));
    let mut places = Places::new(&r, set, &eye, &seen);
    Lack::of(&r, &eye, &places).map_or(Ok(()), Err)?;
    let colours = places.colours(&r, &eye, &seen);
    let (mut px, item, item_step, blur) = draw::draw(&r, set, &eye, &seen, &places, &colours);
    sun::shine(&r, set, &eye, &seen, &mut px);
    let discs = r.bokeh.draw(&r, set, || 0.0);
    px.iter_mut().zip(&discs).for_each(|(c, over)| *c = over.over(*c));
    let small = small::small(&r, &places, &colours, (&discs, set.w));
    Ok(Sketch { w: set.w, h: set.h, px, small, item, item_step, blur })
}

/// What a meter has to know of a frame, with nothing drawn.
pub fn glimpse(scene: &Scene, cache: &mut ShotCache, set: &Settings) -> Result<Frame, Lack> {
    let r = Prepared::for_sketch(scene, cache, set);
    let (eye, seen) = (Eye::new(&scene.camera, set), Projection::at(&scene.camera, MIDDLE, set.w, set.h));
    let mut places = Places::new(&r, set, &eye, &seen);
    Lack::of(&r, &eye, &places).map_or(Ok(()), Err)?;
    let colours = places.colours(&r, &eye, &seen);
    Ok(small::small(&r, &places, &colours, (&r.bokeh.draw(&r, set, || 0.0), set.w)))
}
