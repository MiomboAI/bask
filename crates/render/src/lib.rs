//! Path tracing: turns a `Scene` into a `Frame` of light and feature buffers.
//!
//! The integrator works on batches of paths in structure-of-arrays form. Each
//! bounce runs one stage at a time over the whole batch (trace, shade by
//! material, sample lights, trace shadows), so every stage stays 8-wide.

pub mod airlight;
pub mod blurred;
pub mod bodies;
pub mod bokeh;
pub mod bounced;
pub mod camera;
pub mod cells;
pub mod caustics;
pub mod clouds;
mod dust;
pub mod emission;
pub mod env;
pub mod frame;
mod gaps;
pub mod glow;
pub mod lens;
pub mod lights;
pub mod matter;
pub mod media;
mod neighbours;
pub mod openings;
pub mod openness;
pub mod outlook;
pub mod patches;
pub mod path;
mod places;
pub mod plan;
mod pooled;
pub mod prepare;
pub mod regain;
mod ridges;
mod rings;
pub mod rush;
pub mod scenery;
pub mod shafts;
pub mod sky;
pub mod sparks;
mod strays;
pub mod spots;
pub mod sunshine;
pub mod table;
pub mod trail;
pub mod veils;
pub mod view;
pub mod walk;

pub use camera::Projection;
pub use frame::{Frame, Light, Lit, Overlay, Part, Seen, Settings, Squares, PARTS};
pub use prepare::{Filter, Prepared, ShotCache};
pub use rush::{Cut, Told};

use em_base::par;
use em_scene::Scene;
use path::{Errand, Order, Record};
use plan::{Plan, SIDE};
use rush::Cast;
use sparks::Limits;

/// Render one frame. `cache` carries work that stays valid between frames of
/// a shot (the sky, light tables); pass the same one for the whole shot.
pub fn render(scene: &Scene, cache: &mut ShotCache, set: &Settings) -> Frame {
    picture(&Prepared::new(scene, cache, set), set)
}

/// The picture of a scene that is `ready`.
pub(crate) fn picture(ready: &Prepared, set: &Settings) -> Frame {
    let mut f = trace(ready, set);
    f.rush = ready.rush.parts().iter().map(|part| cut(ready, set, *part)).collect();
    f.items = ready.scene.items.iter().map(|i| (i.id, i.xf[0].lerp(&i.xf[1], 0.5))).collect();
    f.camera = ready.scene.camera.clone();
    ready.bokeh.draw(ready, set, &mut f);
    f
}

/// Side of the tiles that are traced by themselves.
const TILE: usize = 16;

/// Those that fill a picture of `w` by `h`.
fn tiled(w: usize, h: usize) -> Vec<[usize; 4]> {
    (0..h).step_by(TILE).flat_map(|y| (0..w).step_by(TILE).map(move |x| [x, y, TILE.min(w - x), TILE.min(h - y)])).collect()
}

/// Trace the paths of all but what rushes by, in two rounds unless the picture
/// has to be exact.
fn trace(r: &Prepared, set: &Settings) -> Frame {
    let whole = set.w % set.side == 0 && set.h % set.side == 0;
    assert!(whole && !(set.exact && set.side > 1), "squares have to fill the picture, and exact ones have none");
    let rects = tiled(set.w, set.h);
    let mut limits = Limits::new(r, set, &rects);
    let first = if set.exact { set.spp } else { plan::first_round(set.spp) };
    let order = Order { errand: Errand::Picture, cast: Cast::Rest, limits: limits.as_ref() };
    let mut tiles = par::map(rects.len(), |i| path::render_tile(r, set, order, rects[i], |x, y| (0, set.share(first, x, y))));
    if let Some(l) = &mut limits {
        l.settle(&rects, &mut tiles);
    }
    if !set.exact {
        let [picture, glance] = [Errand::Picture, Errand::Glance].map(|errand| Order { errand, cast: Cast::Rest, limits: limits.as_ref() });
        let side = SIDE * set.squares().side;
        let probes = par::map(rects.len(), |i| tiles[i].probes(side));
        let judged: Vec<[usize; 4]> = rects.iter().map(|r| r.map(|v| v.div_ceil(side))).collect();
        let (w, h) = (set.w.div_ceil(side), set.h.div_ceil(side));
        let plan = Plan::new([w, side], first, set.spp, &frame::paste(w, h, &judged, |i| &probes[i]));
        let paths = |x: usize, y: usize| set.share(plan.paths(x, y), x, y);
        let sun = r.lights.sun().and_then(|l| bokeh::SunSeen::new(&r.lights.list()[l as usize], &r.scene.camera, set.w, set.h));
        let least = |x: usize, y: usize| sun.as_ref().map_or(0, |s| s.samples(x, y)).max(r.rush.samples(Cast::Rest, x, y));
        let looks = |x: usize, y: usize| set.share(plan.samples(x, y), x, y).max(plan::LEAST).max(least(x, y));
        tiles = par::map_into(tiles, |i, mut t| {
            t.extend(&path::render_tile(r, set, picture, rects[i], |x, y| (set.share(first, x, y), paths(x, y))));
            t.extend(&path::render_tile(r, set, glance, rects[i], |x, y| (paths(x, y), looks(x, y))));
            t
        });
    }
    let found: Vec<_> = tiles.iter_mut().map(|t| std::mem::take(&mut t.sparks)).collect();
    let strays: Vec<_> = tiles.iter().map(|t| t.strays()).collect();
    let tiles = par::map_into(tiles, |_, t| t.finish().0);
    let mut f = Frame::of_tiles(set.squares(), &rects, &tiles);
    if let Some(l) = &limits {
        let mut strays = frame::paste(set.w, set.h, &rects, |i| &strays[i]);
        sparks::share(r, set, l, &rects, &found, &mut strays, &mut f);
        strays::spread(&strays, &mut f);
    }
    f
}

/// Trace what rushes by in a part of the picture.
fn cut(r: &Prepared, set: &Settings, [x0, y0, w, h]: [usize; 4]) -> Cut {
    let rects = tiled(w, h);
    let looks = |x: usize, y: usize| r.rush.samples(Cast::Rush, x, y);
    let lit = |x: usize, y: usize| looks(x, y).min(rush::LIT);
    let tiles = par::map(rects.len(), |i| {
        let [x, y, w, h] = rects[i];
        let there = [x0 + x, y0 + y, w, h];
        let of = |errand: Errand| Order { errand, cast: Cast::Rush, limits: None };
        let mut t: Record = path::render_tile(r, set, of(Errand::Picture), there, |x, y| (0, lit(x, y)));
        t.extend(&path::render_tile(r, set, of(Errand::Glance), there, |x, y| (lit(x, y), looks(x, y))));
        t.finish()
    });
    let (frames, told): (Vec<_>, Vec<_>) = tiles.into_iter().unzip();
    let told = frame::paste(w, h, &rects, |i| &told[i]);
    Cut { at: [x0, y0], frame: Frame::of_tiles(Squares::new(w, h, 1), &rects, &frames), told }
}

