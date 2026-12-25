//! Path tracing: turns a `Scene` into a `Frame` of light and feature buffers.
//!
//! The integrator works on batches of paths in structure-of-arrays form. Each
//! bounce runs one stage at a time over the whole batch (trace, shade by
//! material, sample lights, trace shadows), so every stage stays 8-wide.

pub mod bodies;
pub mod bokeh;
pub mod camera;
pub mod cells;
pub mod caustics;
pub mod env;
pub mod frame;
pub mod lens;
pub mod lights;
pub mod media;
pub mod openings;
pub mod path;
pub mod plan;
pub mod prepare;
pub mod scenery;
pub mod sky;
pub mod sunshine;
pub mod table;

pub use camera::Projection;
pub use frame::{Frame, Light, Part, Settings, PARTS};
pub use prepare::{Filter, Prepared, ShotCache};

use em_base::par;
use em_scene::Scene;

/// Render one frame. `cache` carries work that stays valid between frames of
/// a shot (the sky, light tables); pass the same one for the whole shot.
pub fn render(scene: &Scene, cache: &mut ShotCache, set: &Settings) -> Frame {
    let ready = Prepared::new(scene, cache, set);
    let mut f = trace(&ready, set);
    f.items = scene.items.iter().map(|i| (i.id, i.xf[0].lerp(&i.xf[1], 0.5))).collect();
    f.camera = scene.camera.clone();
    f.lamps = ready.bokeh.draw(&ready, set.w, set.h);
    f
}

/// Trace the paths of a picture, in two rounds unless it has to be exact.
fn trace(r: &Prepared, set: &Settings) -> Frame {
    const TILE: usize = 16;
    let rects: Vec<[usize; 4]> = (0..set.h)
        .step_by(TILE)
        .flat_map(|y| (0..set.w).step_by(TILE).map(move |x| [x, y, TILE.min(set.w - x), TILE.min(set.h - y)]))
        .collect();
    let few = if set.exact { set.spp } else { plan::first_round(set.spp) };
    let mut tiles = par::map(rects.len(), |i| path::render_tile(r, set, rects[i], |_, _| (0, few)));
    if few < set.spp {
        let mut probes = vec![path::Probe::default(); set.w * set.h];
        for ([x, y, w, h], t) in rects.iter().zip(&tiles) {
            (0..w * h).for_each(|px| probes[(y + px / w) * set.w + x + px % w] = t.probe(px));
        }
        let plan = plan::Plan::new(set.w, few, set.spp, &probes);
        let more = par::map(rects.len(), |i| path::render_tile(r, set, rects[i], |x, y| (few, plan.total(x, y))));
        tiles.iter_mut().zip(&more).for_each(|(t, m)| t.extend(m));
    }
    let mut f = Frame::new(set.w, set.h);
    for ([x, y, ..], t) in rects.into_iter().zip(tiles) {
        f.blit(&t.finish(), x, y);
    }
    f
}
