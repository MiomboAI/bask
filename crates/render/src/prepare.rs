//! Per-frame set-up: resolves a `Scene` into the tables the integrator reads.

use crate::bokeh::Bokeh;
use crate::caustics::Caustics;
use crate::env::EnvMap;
use crate::frame::{Frame, Settings};
use crate::lights::Lights;
use crate::scenery::{self, Scenery};
use crate::sky::Dome;
use crate::sunshine::Sunshine;
use em_base::{Aabb, V3};
use em_geo::{Hit, Placed, Ray, World};
use em_scene::{Backdrop, Env, Material, Scene, Sky};
use std::collections::HashMap;
use std::sync::Arc;

/// Turns a noisy frame into clean radiance.
pub type Filter = fn(&Frame) -> Vec<V3>;

/// Work that survives from frame to frame of a shot.
#[derive(Default)]
pub struct ShotCache {
    /// Applied to the pictures the renderer takes for its own use.
    pub filter: Option<Filter>,
    sky: Option<(Sky, Arc<EnvMap>, Arc<Dome>)>,
    map: Option<(usize, Arc<EnvMap>)>,
    backdrop: Option<(Arc<Backdrop>, Outside)>,
}

/// Everything that lights a scene from outside.
#[derive(Clone, Default)]
pub struct Outside {
    pub env: Option<Arc<EnvMap>>,
    /// Direction to the sun and its illuminance.
    pub sun: Option<(V3, V3)>,
    /// The solved sky that `env` is a coarse picture of.
    pub sky: Option<Arc<Dome>>,
    /// How far the wind has carried the clouds, km.
    pub drift: V3,
    /// Present when `env` is a picture of scenery.
    pub scenery: Option<Arc<Scenery>>,
}

pub struct Prepared<'a> {
    pub scene: &'a Scene,
    pub world: World,
    pub lights: Lights,
    /// The sky, when the scene stands under one.
    pub sky: Option<Arc<Dome>>,
    pub materials: Vec<Arc<Material>>,
    /// First entry of each item in `slots`, and how many it has.
    item_slots: Vec<(u32, u32)>,
    slots: Vec<u32>,
    pub bounds: Aabb,
    pub bokeh: Bokeh,
    scenery: Option<Arc<Scenery>>,
    pub caustics: Caustics,
}

impl<'a> Prepared<'a> {
    pub fn new(scene: &'a Scene, cache: &mut ShotCache, set: &Settings) -> Prepared<'a> {
        let world = World::new(
            scene
                .items
                .iter()
                .map(|i| Placed { no_shadow: i.no_shadow, ..Placed::new(i.shape.clone(), i.xf[0], i.xf[1]) })
                .collect(),
        );
        let outside = cache.environment(&scene.env);
        let mut materials = vec![];
        let mut seen: HashMap<*const Material, u32> = HashMap::new();
        let (mut item_slots, mut slots) = (vec![], vec![]);
        for i in &scene.items {
            item_slots.push((slots.len() as u32, i.materials.len() as u32));
            for m in &i.materials {
                slots.push(*seen.entry(Arc::as_ptr(m)).or_insert_with(|| {
                    materials.push(m.clone());
                    materials.len() as u32 - 1
                }));
            }
        }
        let bounds = world.bounds();
        let around = outside.scenery.as_ref().map_or(vec![], |s| s.worlds());
        let sunshine = outside.sun.map(|(dir, _)| Sunshine::new(dir, &world, &around));
        let lights = Lights::new(&scene.lights, &outside, sunshine);
        let Outside { sky, scenery, .. } = outside;
        let bokeh = Bokeh::new(scene);
        let caustics = Caustics::default();
        let mut r = Prepared { scene, world, lights, sky, materials, item_slots, slots, bounds, bokeh, scenery, caustics };
        r.caustics = Caustics::new(&r, set);
        r
    }

    /// Does scenery that is only a picture hide the sun along `ray`?
    pub fn sun_hidden(&self, ray: Ray) -> bool {
        self.scenery.as_ref().is_some_and(|s| s.blocks(ray))
    }

    /// Index into `materials` for a mesh slot of an item.
    #[inline(always)]
    pub fn material(&self, item: u32, slot: u8) -> u32 {
        let (first, n) = self.item_slots[item as usize];
        self.slots[(first + (slot as u32).min(n - 1)) as usize]
    }

    /// Index into `materials` where a ray has hit.
    #[inline(always)]
    pub fn material_at(&self, h: &Hit) -> u32 {
        self.material(h.item, self.world.items[h.item as usize].shape.mesh.slot_of(h.tri as usize))
    }

    /// Material that fills an item, for nested clear bodies.
    #[inline(always)]
    pub fn body(&self, item: u32) -> &Material {
        &self.materials[self.material(item, 0) as usize]
    }
}

impl ShotCache {
    pub fn new(filter: Option<Filter>) -> ShotCache {
        ShotCache { filter, ..ShotCache::default() }
    }

    pub(crate) fn environment(&mut self, env: &Env) -> Outside {
        match env {
            Env::Uniform(c) if c.max_comp() <= 0.0 => Outside::default(),
            Env::Uniform(c) => Outside { env: Some(Arc::new(EnvMap::paint(4, 2, |_| *c))), ..Outside::default() },
            Env::Sky(s) => {
                // The wind only shifts what has been painted already.
                let still = Sky { drift: V3::ZERO, ..s.clone() };
                if self.sky.as_ref().is_none_or(|(k, ..)| *k != still) {
                    let dome = Dome::new(&still);
                    let map = EnvMap::paint(512, 256, |d| dome.radiance(d, 0.012, V3::ZERO));
                    self.sky = Some((still, Arc::new(map), Arc::new(dome)));
                }
                let (_, map, dome) = self.sky.as_ref().unwrap();
                let direct = dome.direct();
                let sun = (direct.luma() > 0.0).then_some((s.sun, direct));
                Outside { env: Some(map.clone()), sun, sky: Some(dome.clone()), drift: s.drift, scenery: None }
            }
            Env::Map(m) => {
                let key = Arc::as_ptr(m) as usize;
                if self.map.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.map = Some((key, Arc::new(EnvMap::new((**m).clone()))));
                }
                Outside { env: self.map.as_ref().map(|(_, e)| e.clone()), ..Outside::default() }
            }
            Env::Backdrop(b) => {
                if self.backdrop.as_ref().is_none_or(|(k, _)| !Arc::ptr_eq(k, b)) {
                    self.backdrop = Some((b.clone(), scenery::bake(b, self)));
                }
                self.backdrop.as_ref().unwrap().1.clone()
            }
        }
    }
}
