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
pub mod scenery;
pub mod shafts;
pub mod sky;
pub mod spots;
pub mod streaks;
pub mod sunshine;
pub mod table;
pub mod veils;
pub mod view;
pub mod walk;

pub use camera::Projection;
pub use frame::{Frame, Light, Lit, Overlay, Part, Seen, Settings, Squares, PARTS};
pub use prepare::{Filter, Prepared, ShotCache};

use em_base::par;
use em_scene::Scene;
use path::Errand;
use plan::{Plan, SIDE};
use streaks::Streaks;

/// Render one frame. `cache` carries work that stays valid between frames of
/// a shot (the sky, light tables); pass the same one for the whole shot.
pub fn render(scene: &Scene, cache: &mut ShotCache, set: &Settings) -> Frame {
    picture(&Prepared::new(scene, cache, set), set)
}

/// The picture of a scene that is `ready`.
pub(crate) fn picture(ready: &Prepared, set: &Settings) -> Frame {
    let mut f = trace(ready, set);
    f.items = ready.scene.items.iter().map(|i| (i.id, i.xf[0].lerp(&i.xf[1], 0.5))).collect();
    f.camera = ready.scene.camera.clone();
    ready.bokeh.draw(ready, set, &mut f);
    f
}

/// Trace the paths of a picture, in two rounds unless it has to be exact.
fn trace(r: &Prepared, set: &Settings) -> Frame {
    let whole = set.w % set.side == 0 && set.h % set.side == 0;
    assert!(whole && !(set.exact && set.side > 1), "squares have to fill the picture, and exact ones have none");
    const TILE: usize = 16;
    let rects: Vec<[usize; 4]> = (0..set.h)
        .step_by(TILE)
        .flat_map(|y| (0..set.w).step_by(TILE).map(move |x| [x, y, TILE.min(set.w - x), TILE.min(set.h - y)]))
        .collect();
    let first = if set.exact { set.spp } else { plan::first_round(set.spp) };
    let mut tiles = par::map(rects.len(), |i| path::render_tile(r, set, Errand::Picture, rects[i], |x, y| (0, set.share(first, x, y))));
    if !set.exact {
        let side = SIDE * set.squares().side;
        let probes = par::map(rects.len(), |i| tiles[i].probes(side));
        let judged: Vec<[usize; 4]> = rects.iter().map(|r| r.map(|v| v.div_ceil(side))).collect();
        let (w, h) = (set.w.div_ceil(side), set.h.div_ceil(side));
        let plan = Plan::new([w, side], first, set.spp, &frame::paste(w, h, &judged, |i| &probes[i]));
        let paths = |x: usize, y: usize| set.share(plan.paths(x, y), x, y);
        let sun = r.lights.sun().and_then(|l| bokeh::SunSeen::new(&r.lights.list()[l as usize], &r.scene.camera, set.w, set.h));
        let streaks = Streaks::new(r.scene, set.w, set.h);
        let least = |x: usize, y: usize| sun.as_ref().map_or(0, |s| s.samples(x, y)).max(streaks.as_ref().map_or(0, |s| s.samples(x, y)));
        let looks = |x: usize, y: usize| set.share(plan.samples(x, y), x, y).max(plan::LEAST).max(least(x, y));
        tiles = par::map_into(tiles, |i, mut t| {
            t.extend(&path::render_tile(r, set, Errand::Picture, rects[i], |x, y| (set.share(first, x, y), paths(x, y))));
            t.extend(&path::render_tile(r, set, Errand::Glance, rects[i], |x, y| (paths(x, y), looks(x, y))));
            t
        });
    }
    let tiles = par::map_into(tiles, |_, t| t.finish());
    Frame::of_tiles(set.squares(), &rects, &tiles)
}

