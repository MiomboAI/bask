//! Scenery reduced to a picture.
//!
//! A room is large and far compared with the cup that stands in it. For its
//! light on the cup, its reflection in the glaze and the blur behind them a
//! panorama is enough, taken once per shot by the path tracer itself. What a
//! plain panorama cannot hold is kept beside it: the distance of every texel,
//! so that the view shifts with the viewer; the windows, as openings through
//! which light is sampled; and the geometry, because the sun shining in still
//! draws the window bars on the table.

use crate::env::{texel_angle, texel_dir, EnvMap, Near};
use crate::frame::Settings;
use crate::lights::cross_rect;
use crate::prepare::{Outside, ShotCache};
use crate::render;
use em_base::{Image, Xf, V3};
use em_geo::{Placed, Ray, World};
use em_scene::{Backdrop, Camera, Light, LightShape, Scene};
use std::sync::Arc;

/// Paths per texel. The picture is filtered, and mostly seen out of focus.
const SPP: u32 = 8;

/// What the picture of the scenery leaves out.
pub struct Scenery {
    /// Openings, with the mean radiance that comes through each.
    pub portals: Vec<Light>,
    world: World,
    /// Scenery outside the windows of this one.
    beyond: Option<Arc<Scenery>>,
}

impl Scenery {
    /// Does the scenery block a ray that leaves the scene?
    pub fn blocks(&self, ray: Ray) -> bool {
        self.world.blocked(ray, 0.0) || self.beyond.as_ref().is_some_and(|b| b.blocks(ray))
    }
}

/// Take the picture.
pub fn bake(b: &Backdrop, cache: &ShotCache) -> Outside {
    let (w, h) = (b.width, b.width / 2);
    let camera = Camera { xf: [Xf::translate(b.center); 2], panorama: true, ..Camera::default() };
    let mut inner = ShotCache::new(cache.filter);
    let outside = inner.environment(&b.scene.env);
    let set = Settings { w, h, spp: SPP, bounces: 9, seed: 0x5e7, ..Settings::default() };
    let f = render(&Scene { camera, ..b.scene.clone() }, &mut inner, &set);
    let map = Image { w, h, px: cache.filter.map_or_else(|| f.beauty(), |filter| filter(&f)) };

    let mut portals: Vec<Light> =
        b.scene.lights.iter().filter(|l| matches!(l.shape, LightShape::Portal { .. })).cloned().collect();
    let mut dist: Vec<f32> = f.guides.depth.iter().map(|d| d.exp2()).collect();
    let mut window = vec![false; w * h];
    for l in &mut portals {
        let LightShape::Portal { c, u, v } = l.shape else { continue };
        let (mut sum, mut angle) = (V3::ZERO, 0.0);
        for i in 0..w * h {
            let d = texel_dir(i % w, i / w, w, h);
            let Some((t, _)) = cross_rect(b.center, d, c, u, v).filter(|c| c.0 < dist[i] * 1.01) else { continue };
            // The view sticks to the pane: what lies far behind it would
            // otherwise vanish for a viewer to whom the wall hides it.
            dist[i] = t;
            window[i] = true;
            let a = texel_angle(i / w, w, h);
            sum += map.px[i] * a;
            angle += a;
        }
        l.emit = sum / angle.max(1e-9);
    }
    portals.retain(|l| l.emit.luma() > 0.0);

    let items = b.scene.items.iter().filter(|i| !i.off_camera);
    let world = World::new(
        items.map(|i| Placed { no_shadow: i.no_shadow, ..Placed::new(i.shape.clone(), i.xf[0], i.xf[0]) }).collect(),
    );
    let near = Near { center: b.center, dist };
    // Windows are sampled as openings, the rest of the picture by brightness.
    let env = EnvMap::around(map, near, |x, y| if window[y * w + x] { 0.0 } else { 1.0 });
    Outside {
        env: Some(Arc::new(env)),
        sun: outside.sun,
        scenery: Some(Arc::new(Scenery { portals, world, beyond: outside.scenery })),
        ..Outside::default()
    }
}
