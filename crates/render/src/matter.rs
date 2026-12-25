//! The things in a scene as rays meet them: geometry, and what it is made of.

use crate::media::Within;
use crate::veils::Veils;
use em_base::hash::{mix32, unit};
use em_base::V3;
use em_field::Machine;
use em_geo::{Hit, Placed, Ray, World};
use em_scene::{Item, Material};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Matter {
    pub world: World,
    pub materials: Vec<Arc<Material>>,
    /// First entry of each item in `slots`, and how many it has.
    item_slots: Vec<(u32, u32)>,
    slots: Vec<u32>,
    /// A number in [0, 1) that tells each thing from its copies.
    pub ids: Vec<f32>,
    pub time: f32,
    veils: Veils,
    /// Items that the camera does not show.
    unseen: Vec<bool>,
}

/// A straight way between a point and a light, or a place that shines with
/// the light of others, and the share of the light that gets through.
pub struct Sight {
    pub ray: Ray,
    /// Shutter time in [0, 1].
    pub s: f32,
    pub left: V3,
    /// Heading for the sun, which scenery can hide.
    pub sun: bool,
    /// Heading for a lit place.
    pub place: bool,
    /// Setting out from the lens, before which nothing stands in the way that
    /// the camera does not show.
    pub lens: bool,
    /// Known to meet nothing solid.
    pub open: bool,
    /// Decides where smoke on the way is looked at.
    pub seed: u32,
    /// Where it starts in a cloud, and the cosine by which the cloud turns the
    /// light there towards the viewer.
    pub turned: Option<(Within, f32)>,
}

impl Sight {
    pub fn new(ray: Ray, s: f32) -> Sight {
        Sight { ray, s, left: V3::ONE, sun: false, place: false, lens: false, open: false, seed: 0, turned: None }
    }
    /// From `o` to a light in direction `d` at distance `dist`.
    pub fn to_light(o: V3, d: V3, dist: f32, sun: bool, s: f32, seed: u32) -> Sight {
        Sight { sun, seed, ..Sight::new(Ray { o, d, tmin: 0.0, tmax: dist * 0.9999 }, s) }
    }
    pub fn is_dark(&self) -> bool {
        self.left.max_comp() <= 0.0
    }
}

impl Matter {
    /// Rays pass by the items that are `apart`, unless they look for them.
    pub fn new<'a>(items: impl Iterator<Item = &'a Item>, time: f32, apart: impl Fn(usize) -> bool) -> Matter {
        let items: Vec<&Item> = items.collect();
        let mut seen: HashMap<*const Material, u32> = HashMap::new();
        let (mut materials, mut item_slots, mut slots) = (vec![], vec![], vec![]);
        for i in &items {
            item_slots.push((slots.len() as u32, i.materials.len() as u32));
            for m in &i.materials {
                slots.push(*seen.entry(Arc::as_ptr(m)).or_insert_with(|| {
                    materials.push(m.clone());
                    materials.len() as u32 - 1
                }));
            }
        }
        let placed = |i: &Item| Placed::new(i.shape.clone(), i.xf[0], i.xf[1]);
        let is_veil = |i: &Item| i.materials.iter().any(|m| m.lets_light_by());
        let veils = (0..items.len()).filter(|&i| is_veil(items[i]) && !items[i].no_shadow);
        Matter {
            veils: Veils::new(veils.map(|i| (i as u32, placed(items[i])))),
            world: World::new(
                (0..).zip(&items).map(|(k, i)| placed(i).shadowless(i.no_shadow || is_veil(i)).aside(apart(k))).collect(),
            ),
            materials,
            item_slots,
            slots,
            ids: items.iter().map(|i| unit(mix32(i.id as u32))).collect(),
            time,
            unseen: items.iter().map(|i| i.off_camera).collect(),
        }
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

    /// Does item `i` let light by, as a pane does?
    pub fn lets_by(&self, i: u32) -> bool {
        self.veils.has(i)
    }

    /// Dim lines of sight by everything that stands in their way.
    pub fn dim(&self, machine: &mut Machine, sights: &mut [&mut Sight]) {
        for s in sights.iter_mut().filter(|s| !s.is_dark() && !s.open) {
            // Lamps cast no shadows, so that they do not stand in their own
            // light. But they hide the places around them that they light up.
            let hidden = if s.place {
                self.world.meets(s.ray, s.s, |i| !self.veils.has(i))
            } else if s.lens {
                self.world.meets(s.ray, s.s, |i| !self.world.items[i as usize].no_shadow && !self.unseen[i as usize])
            } else {
                self.world.blocked(s.ray, s.s)
            };
            if hidden {
                s.left = V3::ZERO;
            }
        }
        self.veils.dim(self, machine, sights);
    }
}
