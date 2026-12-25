//! Scenery reduced to a picture.
//!
//! A room is large and far compared with the cup that stands in it. For its
//! light on the cup, its reflection in the glaze and the blur behind them a
//! panorama is enough, taken once per shot by the path tracer itself. What a
//! plain panorama cannot hold is kept beside it: the distance of every texel,
//! so that the view shifts with the viewer; the windows, as openings through
//! which light is sampled; and the geometry, because the sun shining in still
//! draws the window bars on the table.

use crate::env::{texel_dir, EnvMap, Near};
use crate::frame::Settings;
use crate::matter::{Matter, Sight};
use crate::openings::Opening;
use crate::prepare::{Outside, ShotCache};
use crate::render;
use em_base::{Image, Xf};
use em_field::Machine;
use em_geo::World;
use em_scene::{Backdrop, Camera, Scene};
use std::sync::Arc;

/// Paths per texel. The picture is filtered, and mostly seen out of focus.
const SPP: u32 = 8;

/// What the picture of the scenery leaves out.
pub struct Scenery {
    pub openings: Vec<Opening>,
    matter: Matter,
    /// Scenery outside the windows of this one.
    beyond: Option<Arc<Scenery>>,
}

impl Scenery {
    /// Dim lines of sight that leave the scene.
    pub fn dim(&self, machine: &mut Machine, sights: &mut [&mut Sight]) {
        self.matter.dim(machine, sights);
        if let Some(b) = &self.beyond {
            b.dim(machine, sights);
        }
    }

    /// All geometry that is only in the picture, nearest first.
    pub fn worlds(&self) -> Vec<&World> {
        let mut all = vec![&self.matter.world];
        all.extend(self.beyond.iter().flat_map(|b| b.worlds()));
        all
    }
}

/// Take the picture.
pub fn bake(b: &Backdrop, cache: &ShotCache) -> Outside {
    let (w, h) = (b.width, b.width / 2);
    let camera = Camera { xf: [Xf::translate(b.center); 2], panorama: true, ..Camera::default() };
    let mut inner = ShotCache::new(cache.filter);
    let outside = inner.environment(&b.scene.env);
    // Exact, because light that a shortcut loses here is missing all shot long.
    let set = Settings { w, h, spp: SPP, seed: 0x5e7, exact: true, ..Settings::default() };
    let f = render(&Scene { camera, ..b.scene.clone() }, &mut inner, &set);
    let map = Image { w, h, px: cache.filter.map_or_else(|| f.beauty(), |filter| filter(&f)) };

    // The view sticks to the windows: what lies far behind a pane would
    // otherwise vanish for a viewer to whom the wall beside it hides it.
    let portals: Vec<_> = b.scene.lights.iter().map(|l| &l.shape).collect();
    let panes: Vec<Opening> = portals.iter().filter_map(|s| Opening::new(s, 0.0)).collect();
    let mut window = vec![false; w * h];
    let mut dist: Vec<f32> = f.guides.depth.iter().map(|d| d.exp2()).collect();
    for i in 0..w * h {
        let d = texel_dir(i % w, i / w, w, h);
        let pane = panes.iter().filter_map(|o| o.cross(b.center, d)).map(|c| c.0).fold(f32::INFINITY, f32::min);
        if pane < dist[i] * 1.01 {
            (dist[i], window[i]) = (pane, true);
        }
    }
    let near = Near { center: b.center, dist };
    // Windows are sampled as openings, the rest of the picture by brightness.
    let env = EnvMap::around(map, near, |x, y| if window[y * w + x] { 0.0 } else { 1.0 });
    let openings = portals.iter().filter_map(|s| Opening::onto(s, &env, b.center)).collect();

    let matter = Matter::new(b.scene.items.iter().filter(|i| !i.off_camera), b.scene.time);
    Outside {
        env: Some(Arc::new(env)),
        sun: outside.sun,
        scenery: Some(Arc::new(Scenery { openings, matter, beyond: outside.scenery })),
        ..Outside::default()
    }
}
