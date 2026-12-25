//! Per-frame set-up: resolves a `Scene` into the tables the integrator reads.

use crate::bokeh::Bokeh;
use crate::env::EnvMap;
use crate::lights::Lights;
use crate::sky::Dome;
use em_base::{Aabb, V3};
use em_geo::{Placed, World};
use em_scene::{Env, Material, Scene, Sky};
use std::collections::HashMap;
use std::sync::Arc;

/// Work that survives from frame to frame of a shot.
#[derive(Default)]
pub struct ShotCache {
    sky: Option<(Sky, Arc<EnvMap>, Arc<Dome>)>,
    map: Option<(usize, Arc<EnvMap>)>,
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
}

impl<'a> Prepared<'a> {
    pub fn new(scene: &'a Scene, cache: &mut ShotCache) -> Prepared<'a> {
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
        let lights = Lights::new(&scene.lights, &outside);
        Prepared { scene, world, lights, sky: outside.sky, materials, item_slots, slots, bounds, bokeh: Bokeh::new(scene) }
    }

    /// Index into `materials` for a mesh slot of an item.
    #[inline(always)]
    pub fn material(&self, item: u32, slot: u8) -> u32 {
        let (first, n) = self.item_slots[item as usize];
        self.slots[(first + (slot as u32).min(n - 1)) as usize]
    }

    /// Material that fills an item, for nested clear bodies.
    #[inline(always)]
    pub fn body(&self, item: u32) -> &Material {
        &self.materials[self.material(item, 0) as usize]
    }
}

impl ShotCache {
    fn environment(&mut self, env: &Env) -> Outside {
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
                Outside { env: Some(map.clone()), sun, sky: Some(dome.clone()), drift: s.drift }
            }
            Env::Map(m) => {
                let key = Arc::as_ptr(m) as usize;
                if self.map.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.map = Some((key, Arc::new(EnvMap::new((**m).clone()))));
                }
                Outside { env: self.map.as_ref().map(|(_, e)| e.clone()), ..Outside::default() }
            }
        }
    }
}
