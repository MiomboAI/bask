//! The things in a scene as rays meet them: geometry, and what it is made of.

use crate::bodies::Inside;
use crate::media::Within;
use crate::veils::Veils;
use em_base::hash::{mix32, unit};
use em_base::{Fx8, Mx8, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Lines, Packet, Placed, Ray, Rays, World};
use em_scene::{Item, Material, Slot, Water};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Matter {
    pub world: World,
    pub materials: Vec<Arc<Material>>,
    /// About how long it takes to look each of them up at a place, nanoseconds.
    pub looks: Vec<f32>,
    /// First entry of each item in `slots`, and how many it has.
    item_slots: Vec<(u32, u32)>,
    /// The lamp whose body each item is.
    lamps: Vec<Option<u32>>,
    slots: Vec<u32>,
    /// A number in [0, 1) that tells each thing from its copies.
    pub ids: Vec<f32>,
    pub time: f32,
    pub exposure: f32,
    veils: Veils,
    /// Items that the camera does not show.
    unseen: Vec<bool>,
    /// Those that light goes through as if they were not there.
    clear: Vec<bool>,
    /// Bodies of water that wet whatever stands in or beside them, and each one's item index.
    pub waters: Vec<Water>,
    pub water_items: Vec<u32>,
}

/// What a line of sight heads for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// A lamp of the scene, which does not stand in its own light.
    Lamp(u32),
    /// The sun, which scenery can hide too.
    Sun,
    /// The sky.
    Sky,
    /// Something that shines with the light of others.
    Place,
}

/// A straight way between a point and a light, and the share of the light that
/// gets through.
pub struct Sight {
    pub ray: Ray,
    /// Shutter time in [0, 1].
    pub s: f32,
    pub left: V3,
    pub goal: Goal,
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
    /// What haze does to its light has been counted.
    pub aired: bool,
}

impl Sight {
    pub fn new(ray: Ray, s: f32) -> Sight {
        Sight { ray, s, left: V3::ONE, goal: Goal::Place, lens: false, open: false, seed: 0, turned: None, aired: false }
    }
    /// From `o` to a light in direction `d` at distance `dist`.
    pub fn to_light(o: V3, d: V3, dist: f32, goal: Goal, s: f32, seed: u32) -> Sight {
        Sight { goal, seed, ..Sight::new(Ray { o, d, tmin: 0.0, tmax: dist * 0.9999 }, s) }
    }
    pub fn is_dark(&self) -> bool {
        self.left.max_comp() <= 0.0
    }
}

/// Packets of triangles that are asked one by one whether they are in the way of a
/// sight. If there are more it is quicker to look for them on its way.
const FEW: usize = 24;

/// What may be in the way of sights that keep together.
pub struct Between {
    /// All that is solid, if that is little.
    solid: Option<Vec<Packet>>,
    veiled: bool,
}

impl Between {
    /// Nobody knows what.
    const ANYTHING: Between = Between { solid: None, veiled: true };

    pub fn is_nothing(&self) -> bool {
        !self.veiled && self.solid.as_ref().is_some_and(Vec::is_empty)
    }
}

impl Matter {
    /// The same if light goes through clear things as if they were not there, for
    /// those who do not follow where it goes.
    pub fn plain<'a>(items: impl Iterator<Item = &'a Item>, time: f32, exposure: f32, waters: &[Water]) -> Matter {
        Matter::of(items, time, exposure, waters, |_| false, |i| i.materials.iter().all(|m| m.drives(Slot::Clear)))
    }

    /// Rays pass by the items that are `apart`, unless they look for them.
    pub fn new<'a>(items: impl Iterator<Item = &'a Item>, time: f32, exposure: f32, waters: &[Water], apart: impl Fn(usize) -> bool) -> Matter {
        Matter::of(items, time, exposure, waters, apart, |_| false)
    }

    /// Those that are `clear` throw no shadow.
    fn of<'a>(items: impl Iterator<Item = &'a Item>, time: f32, exposure: f32, waters: &[Water], apart: impl Fn(usize) -> bool, clear: impl Fn(&Item) -> bool) -> Matter {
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
        let water_items = waters.iter().map(|w| items.iter().position(|i| i.id == w.id).map_or(u32::MAX, |k| k as u32)).collect();
        Matter {
            veils: Veils::new(veils.map(|i| (i as u32, placed(items[i])))),
            world: World::new(
                (0..).zip(&items).map(|(k, i)| placed(i).shadowless(i.no_shadow || is_veil(i) || clear(i)).aside(apart(k))).collect(),
            ),
            looks: materials.iter().map(|m| m.program.cost() + if m.ripples.is_some() { 120.0 } else { 0.0 }).collect(),
            materials,
            item_slots,
            lamps: items.iter().map(|i| i.light).collect(),
            slots,
            ids: items.iter().map(|i| unit(mix32(i.id as u32))).collect(),
            time,
            exposure,
            unseen: items.iter().map(|i| i.off_camera).collect(),
            clear: items.iter().map(|i| clear(i)).collect(),
            waters: waters.to_vec(),
            water_items,
        }
    }

    /// What rays meet if light goes through clear things as if they were not there.
    pub fn meet(&self, rays: Rays, s: Fx8) -> [Hit; LANES] {
        /// Faces of clear things that they go through at the most.
        const FACES: u32 = 8;
        let mut hits = self.world.hit_together(rays, s);
        for _ in 0..FACES {
            let through = Mx8::from_bits((0..LANES).fold(0, |m, l| m | ((hits[l].item != Hit::NONE && self.clear[hits[l].item as usize]) as u32) << l));
            if !through.any() {
                break;
            }
            let on = Fx8::from_array(hits.map(|h| h.t)) * 1.0001 + 1e-3;
            let next = self.world.hit_together(Rays { tmin: on, ..rays }.only(through), s);
            through.each().for_each(|l| hits[l] = next[l]);
        }
        hits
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

    /// Is an item the body of the very lamp that `goal` stands for?
    #[inline(always)]
    pub fn is_goal(&self, item: u32, goal: Goal) -> bool {
        self.lamps[item as usize].is_some_and(|l| goal == Goal::Lamp(l))
    }

    /// Does no light from `goal` get past an item? Every lamp hides what is
    /// behind it, but its own light starts on its body. Veils only dim. What
    /// throws no shadow lets lamps and the sky shine through it, but hides the
    /// places behind it: whoever looks for them sees it instead.
    #[inline(always)]
    pub fn hides(&self, item: u32, goal: Goal) -> bool {
        let shows = !self.world.no_shadow(item) || (goal == Goal::Place && !self.lets_by(item));
        shows && !self.is_goal(item, goal)
    }

    /// Has a line from the lens to `goal` met something there that lets none of its light by?
    pub fn blocks(&self, hit: &Hit, goal: Goal) -> bool {
        hit.item != Hit::NONE && self.hides(hit.item, goal) && !self.unseen[hit.item as usize]
    }

    /// The next surface on a way that begins `inside` of these bodies. One
    /// that stands apart is there only for rays that are within it.
    #[inline(always)]
    pub fn next(&self, ray: Ray, s: f32, inside: &Inside) -> Hit {
        let nearer = |hit: Hit, item: u32| {
            let wall = self.world.hit_item(Ray { tmax: hit.t, ..ray }, s, item);
            if wall.item == Hit::NONE { hit } else { wall }
        };
        inside.items().filter(|&i| self.world.items[i as usize].apart).fold(self.world.hit(ray, s), nearer)
    }

    /// What may be in the way of sights from the lens to `goal` that keep to these
    /// lines.
    pub fn between(&self, all: &Lines, goal: Goal) -> Between {
        let solid = self.world.between(all, FEW, |i| self.hides(i, goal) && !self.unseen[i as usize]);
        Between { solid, veiled: self.veils.between(all) }
    }

    /// Dim lines of sight by everything that stands in their way.
    pub fn dim(&self, machine: &mut Machine, sights: &mut [&mut Sight]) {
        self.dim_by(&Between::ANYTHING, machine, sights);
    }

    /// The same if that is among what is known to be `there`.
    pub fn dim_by(&self, there: &Between, machine: &mut Machine, sights: &mut [&mut Sight]) {
        for s in sights.iter_mut().filter(|s| !s.is_dark() && !s.open) {
            let met = match &there.solid {
                Some(few) => self.world.meets_one_of(few, s.ray, s.s),
                None => self
                    .world
                    .meets_shadow(s.ray, s.s, s.goal != Goal::Place, |i| self.hides(i, s.goal) && !(s.lens && self.unseen[i as usize])),
            };
            if met {
                s.left = V3::ZERO;
            }
        }
        if there.veiled {
            self.veils.dim(self, machine, sights);
        }
    }
}
