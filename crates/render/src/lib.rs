//! Path tracing: turns a `Scene` into a `Frame` of light and feature buffers.
//!
//! The integrator works on batches of paths in structure-of-arrays form. Each
//! bounce runs one stage at a time over the whole batch (trace, shade by
//! material, sample lights, trace shadows), so every stage stays 8-wide.

pub mod bodies;
pub mod bokeh;
pub mod camera;
pub mod env;
pub mod frame;
pub mod lens;
pub mod lights;
pub mod media;
pub mod path;
pub mod prepare;
pub mod scenery;
pub mod sky;

pub use frame::{Frame, Part, Settings, PARTS};
pub use prepare::{Filter, Prepared, ShotCache};

use em_base::par;
use em_scene::Scene;

/// Render one frame. `cache` carries work that stays valid between frames of
/// a shot (the sky, light tables); pass the same one for the whole shot.
pub fn render(scene: &Scene, cache: &mut ShotCache, set: &Settings) -> Frame {
    let ready = Prepared::new(scene, cache);
    let tile = 16;
    let (tx, ty) = (set.w.div_ceil(tile), set.h.div_ceil(tile));
    let tiles = par::map(tx * ty, |i| {
        let (x, y) = (i % tx * tile, i / tx * tile);
        let rect = [x, y, tile.min(set.w - x), tile.min(set.h - y)];
        path::render_tile(&ready, set, rect)
    });
    let mut f = Frame::new(set.w, set.h, set.spp);
    for (i, t) in tiles.iter().enumerate() {
        f.blit(t, i % tx * tile, i / tx * tile);
    }
    f.items = scene.items.iter().map(|i| (i.id, i.xf[0].lerp(&i.xf[1], 0.5))).collect();
    f.camera = scene.camera.clone();
    f.lamps = ready.bokeh.draw(&ready, set.w, set.h);
    f
}
