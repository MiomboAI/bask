//! Scenery reduced to a picture.
//!
//! A room is large and far compared with the cup that stands in it. For its
//! light on the cup, its reflection in the glaze and the blur behind them a
//! panorama is enough, taken once per shot by the path tracer itself. What a
//! plain panorama cannot hold is kept beside it: the distance of every texel,
//! so that the view shifts with the viewer; the windows, as openings through
//! which light is sampled; the sun, whose disc is smaller than a texel; and
//! the geometry, because it still draws the window bars on the table.

use crate::env::{texel_dir, EnvMap, Near};
use crate::frame::Settings;
use crate::matter::{Matter, Sight};
use crate::openings::Opening;
use crate::picture;
use crate::prepare::{Outside, Prepared, ShotCache};
use crate::regain::regain;
use em_base::{Image, Xf};
use em_field::Machine;
use em_geo::World;
use em_scene::{Backdrop, Camera, Scene};
use std::sync::Arc;

/// Share of a shot's paths that the picture may take: every frame profits.
const SHARE: f64 = 0.02;
/// Paths per texel, fewest and most. The picture is filtered, and mostly seen
/// out of focus.
const FEWEST: f64 = 8.0;
const MOST: f64 = 64.0;
/// How few there may be if it would otherwise take longer than all else: for a
/// quick look at a scene.
const HASTY: f64 = 2.0;
/// Paths that end in the picture for the price of one between furniture.
const PRICE: f64 = 4.0;
/// Texels around the horizon beyond which nothing is gained.
const WIDEST: usize = 1024;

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

/// Width of the picture and paths per texel, for a picture of at least `width`
/// and a shot of `paths` paths.
fn effort(width: usize, paths: u64) -> (usize, u32) {
    let all = |w: usize| paths as f64 / (w * w / 2) as f64;
    let finer = 2 * width <= WIDEST && SHARE * all(2 * width) >= 2.0 * FEWEST;
    let w = if finer { 2 * width } else { width };
    let fewest = (all(w) / PRICE).clamp(HASTY, FEWEST);
    (w, (SHARE * all(w)).clamp(fewest, MOST) as u32)
}

/// Take the picture.
pub fn bake(b: &Backdrop, cache: &ShotCache) -> Outside {
    let (w, spp) = effort(b.width, cache.paths);
    let h = w / 2;
    let camera = Camera { xf: [Xf::translate(b.center); 2], panorama: true, ..Camera::default() };
    let (mut inner, set) = cache.inner(Settings { w, h, spp, seed: 0x5e7, sun_aside: true, ..Settings::default() });
    let outside = inner.environment(&b.scene.env);
    let scene = Scene { camera, ..b.scene.clone() };
    let ready = Prepared::new(&scene, &mut inner, &set);
    let f = picture(&ready, &set);
    let map = Image { w, h, px: cache.filter.map_or_else(|| f.beauty(), |filter| regain(&f, filter(&f))) };

    // The view sticks to the windows: what lies far behind a pane would
    // otherwise vanish for a viewer to whom the wall beside it hides it.
    let mut window = vec![false; w * h];
    let mut dist: Vec<f32> = f.guides.depth.iter().map(|d| d.exp2()).collect();
    for i in 0..w * h {
        let d = texel_dir(i % w, i / w, w, h);
        let pane = ready.gaps.iter().filter_map(|g| g.cross(b.center, d)).fold(f32::INFINITY, f32::min);
        if pane < dist[i] * 1.01 {
            (dist[i], window[i]) = (pane, true);
        }
    }
    let near = Near { center: b.center, dist };
    // Windows are sampled as openings, the rest of the picture by brightness.
    let env = EnvMap::around(map, near, |x, y| if window[y * w + x] { 0.0 } else { 1.0 });
    let openings = ready.gaps.iter().filter_map(|g| Opening::onto(g, &env, b.center)).collect();

    let matter = Matter::new(b.scene.items.iter().filter(|i| !i.off_camera), b.scene.time, b.scene.exposure, &b.scene.waters, |_| false);
    Outside {
        env: Some(Arc::new(env)),
        sun: outside.sun,
        scenery: Some(Arc::new(Scenery { openings, matter, beyond: outside.scenery })),
        ..Outside::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_shots_deserve_finer_pictures() {
        let hd = 1920 * 1080 * 32;
        assert_eq!(effort(512, 640 * 360 * 24), (512, 8));
        assert_eq!(effort(512, hd), (512, 10));
        assert_eq!(effort(512, hd * 10), (1024, 25));
        assert_eq!(effort(512, hd * 240), (1024, 64));
        // Five seconds of a film with the fewest paths, as `em render` counts.
        assert_eq!(effort(512, 960 * 540 * 8 * 120), (1024, 18));
    }

    #[test]
    fn a_quick_look_does_not_wait_for_its_surroundings() {
        assert_eq!(effort(512, 960 * 540), (512, 2));
        assert_eq!(effort(512, 960 * 540 * 4), (512, 3));
        assert_eq!(effort(512, 960 * 540 * 24), (512, 8));
    }
}
