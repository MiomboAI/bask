//! Per-frame set-up: resolves a `Scene` into the tables the integrator reads.

use crate::env::{self, EnvMap};
use crate::lights::Lights;
use em_base::{Aabb, V3};
use em_geo::{Placed, World};
use em_scene::{Env, Material, Scene, Sky};
use std::collections::HashMap;
use std::sync::Arc;

/// Work that survives from frame to frame of a shot.
#[derive(Default)]
pub struct ShotCache {
    sky: Option<(Sky, Arc<EnvMap>, V3)>,
    map: Option<(usize, Arc<EnvMap>)>,
}

pub struct Prepared<'a> {
    pub scene: &'a Scene,
    pub world: World,
    pub lights: Lights,
    pub materials: Vec<Arc<Material>>,
    /// First entry of each item in `slots`, and how many it has.
    item_slots: Vec<(u32, u32)>,
    slots: Vec<u32>,
    pub bounds: Aabb,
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
        let (env, sun) = cache.environment(&scene.env);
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
        Prepared { lights: Lights::new(&scene.lights, env, sun), scene, world, materials, item_slots, slots, bounds }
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
    fn environment(&mut self, env: &Env) -> (Option<Arc<EnvMap>>, Option<(V3, V3)>) {
        match env {
            Env::Uniform(c) if c.max_comp() <= 0.0 => (None, None),
            Env::Uniform(c) => {
                let mut m = em_base::Image::new(4, 2);
                m.px.fill(*c);
                (Some(Arc::new(EnvMap::new(m))), None)
            }
            Env::Sky(s) => {
                if self.sky.as_ref().is_none_or(|(k, ..)| k != s) {
                    let (map, sun) = env::bake_sky(s, 512, 256);
                    self.sky = Some((s.clone(), Arc::new(EnvMap::new(map)), sun));
                }
                let (_, map, sun) = self.sky.as_ref().unwrap();
                (Some(map.clone()), (sun.luma() > 0.0).then(|| (s.sun.norm(), *sun)))
            }
            Env::Map(m) => {
                let key = Arc::as_ptr(m) as usize;
                if self.map.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.map = Some((key, Arc::new(EnvMap::new((**m).clone()))));
                }
                (self.map.as_ref().map(|(_, e)| e.clone()), None)
            }
        }
    }
}
