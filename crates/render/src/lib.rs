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
pub mod late;
pub mod lens;
pub mod lights;
pub mod lines;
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
pub mod rush;
pub mod scenery;
pub mod shafts;
pub mod sketch;
pub mod sky;
pub mod sparks;
mod strays;
pub mod spots;
mod wet;
pub mod sunshine;
pub mod table;
pub mod trail;
pub mod veils;
pub mod view;
pub mod walk;

pub use camera::Projection;
pub use late::{late, Came, Gate, Kind, Late, Moment, Noise};
pub use frame::{Frame, Light, Lit, Overlay, Part, Seen, Settings, Squares, PARTS};
pub use lines::Lines;
pub use prepare::{Filter, Prepared, ShotCache};
pub use rush::{Cut, Told};

use em_base::par;
use em_scene::Scene;
use path::{Errand, Extras, Found, Order, Records};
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
    f.lamps = ready.scene.lights.iter().chain(&ready.clouds.lamps).filter_map(|l| l.place()).collect();
    f.overlay = ready.bokeh.draw(ready, set, || f.usual());
    f
}

/// Side of the tiles that are traced by themselves. In smaller ones there are
/// too few paths to keep all lanes busy.
const TILE: usize = 32;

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
    let mut all = Records::new([set.w, set.h], TILE, Extras { finds: limits.is_some(), told: false });
    let first = if set.exact { set.spp } else { plan::first_round(set.spp) };
    let order = Order { errand: Errand::Picture, cast: Cast::Rest, limits: limits.as_ref() };
    par::map_into(all.tiles(), |i, mut t| path::render_tile(r, set, order, rects[i], &mut t, |x, y| (0, set.share(first, x, y))));
    if let Some(l) = &mut limits {
        l.settle(&rects, &mut all.tiles());
    }
    if !set.exact {
        let [picture, glance] = [Errand::Picture, Errand::Glance].map(|errand| Order { errand, cast: Cast::Rest, limits: limits.as_ref() });
        let side = SIDE * set.squares().side;
        let probes = par::map_into(all.tiles(), |_, t| t.probes(side));
        all.forget();
        let judged: Vec<[usize; 4]> = rects.iter().map(|r| r.map(|v| v.div_ceil(side))).collect();
        let (w, h) = (set.w.div_ceil(side), set.h.div_ceil(side));
        let plan = Plan::new([w, side], first, set.spp, &frame::paste(w, h, &judged, |i| &probes[i]));
        let paths = |x: usize, y: usize| set.share(plan.paths(x, y), x, y);
        let sun = r.lights.sun().and_then(|l| bokeh::SunSeen::new(&r.lights.list()[l as usize], &r.scene.camera, set.w, set.h));
        let least = |x: usize, y: usize| sun.as_ref().map_or(0, |s| s.samples(x, y)).max(r.rush.samples(Cast::Rest, x, y));
        let looks = |x: usize, y: usize| set.share(plan.samples(x, y), x, y).max(plan::LEAST).max(least(x, y));
        par::map_into(all.tiles(), |i, mut t| {
            path::render_tile(r, set, picture, rects[i], &mut t, |x, y| (set.share(first, x, y), paths(x, y)));
            path::render_tile(r, set, glance, rects[i], &mut t, |x, y| (paths(x, y), looks(x, y)));
        });
    }
    let (mut f, Found { mut strays, sparks, .. }) = all.finish(set.squares());
    if let Some(l) = &limits {
        sparks::share(r, set, l, &rects, &sparks, &mut strays, &mut f);
        strays::spread(&strays, &mut f);
    }
    f
}

/// Trace what rushes by in a part of the picture. Where an outline is, pixels
/// differ from those next to them, and get more looks.
fn cut(r: &Prepared, set: &Settings, [x0, y0, w, h]: [usize; 4]) -> Cut {
    let rects = tiled(w, h);
    // As many as the picture has, if those are more.
    let paths = |x: usize, y: usize| set.share(set.spp, x, y);
    let looks = |x: usize, y: usize| match r.rush.samples(Cast::Rush, x, y) {
        0 => 0,
        n => n.max(paths(x, y)),
    };
    let lit = |x: usize, y: usize| looks(x, y).min(rush::LIT.max(paths(x, y)));
    let mut all = Records::new([w, h], TILE, Extras { told: true, finds: false });
    let there = |i: usize| [x0 + rects[i][0], y0 + rects[i][1], rects[i][2], rects[i][3]];
    let of = |errand: Errand| Order { errand, cast: Cast::Rush, limits: None };
    let seen = par::map_into(all.tiles(), |i, mut t| {
        path::render_tile(r, set, of(Errand::Picture), there(i), &mut t, |x, y| (0, lit(x, y)));
        path::render_tile(r, set, of(Errand::Glance), there(i), &mut t, |x, y| (lit(x, y), looks(x, y)));
        t.told()
    });
    let seen = frame::paste(w, h, &rects, |i| &seen[i]);
    let edge = |x: usize, y: usize| {
        let near = |v: usize, n: usize| v.saturating_sub(1)..(v + 2).min(n);
        near(y, h).any(|b| near(x, w).any(|a| !seen[b * w + a].like(&seen[y * w + x])))
    };
    let touches = |x: usize, y: usize| if looks(x, y) > 0 && edge(x - x0, y - y0) { rush::TOUCHES } else { 0 };
    par::map_into(all.tiles(), |i, mut t| path::touch_tile(r, set, there(i), &mut t, |x, y| (looks(x, y), touches(x, y))));
    let (frame, Found { told, .. }) = all.finish(Squares::new(w, h, 1));
    Cut { at: [x0, y0], frame, told }
}
