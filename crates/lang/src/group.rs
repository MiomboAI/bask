//! What an object statement evaluates to: placed geometry and lights that
//! move together, and the questions layout asks about them.

use crate::cover::{surface_at, Dent};
use crate::material::Mat;
use crate::sims::Order;
use crate::vista::{Land, Vista, Wish};
use em_base::{hash, v3, Aabb, Xf, V3};
use em_geo::{Hit, Placed, Ray, Shape, World};
use em_scene::{Cue, Item, Light, LightShape, Scene, Volume};
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
pub struct Piece {
    pub shape: Arc<Shape>,
    pub xf: Xf,
    pub mats: Arc<[Mat]>,
    /// Stable identity across frames.
    pub id: u64,
    /// Index into the group's lights when this is a lamp's visible body.
    pub light: Option<usize>,
    pub no_shadow: bool,
    pub off_camera: bool,
}

#[derive(Clone, Default)]
pub struct Group {
    pub pieces: Vec<Piece>,
    pub lights: Vec<Light>,
    pub volumes: Vec<Volume>,
    pub sounds: Vec<Cue>,
    /// What is yet to be simulated.
    pub sims: Vec<Order>,
    /// Scenery still to be built for the camera.
    pub vistas: Vec<Vista>,
    /// Scenery (floor, room): never aimed at, never an obstacle.
    pub set: bool,
}

impl Group {
    /// Its pieces, and those of loose bodies where they begin.
    pub fn solids(&self) -> impl Iterator<Item = (&Piece, Xf)> {
        let loose = self.sims.iter().flat_map(|o| o.bodies().iter().map(|p| (p, o.xf * p.xf)));
        self.pieces.iter().map(|p| (p, p.xf)).chain(loose)
    }

    pub fn bounds(&self) -> Aabb {
        self.solids().fold(Aabb::EMPTY, |b, (p, xf)| b.union(&p.shape.bounds().transformed(&xf)))
    }

    /// Add everything in `o`; `id` keeps copies of one definition apart.
    pub fn append(&mut self, o: &Group, id: u64) {
        let base = self.lights.len();
        self.pieces.extend(o.pieces.iter().map(|p| Piece {
            light: p.light.map(|l| l + base),
            id: hash::combine64(id, p.id),
            ..p.clone()
        }));
        self.lights.extend(o.lights.iter().cloned());
        self.volumes.extend(o.volumes.iter().cloned());
        self.sounds.extend(o.sounds.iter().map(|c| Cue { id: hash::combine64(id, c.id), ..c.clone() }));
        self.sims.extend(o.sims.iter().map(|s| Order { id: hash::combine64(id, s.id), ..s.clone() }));
        self.vistas.extend(o.vistas.iter().map(|v| Vista { id: hash::combine64(id, v.id), ..v.clone() }));
    }

    pub fn transform(&mut self, m: &Xf) {
        for p in &mut self.pieces {
            p.xf = *m * p.xf;
        }
        let k = m.mean_scale();
        for l in &mut self.lights {
            l.shape = match l.shape {
                LightShape::Rect { c, u, v } => LightShape::Rect { c: m.point(c), u: m.vector(u), v: m.vector(v) },
                LightShape::Portal { c, u, v } => LightShape::Portal { c: m.point(c), u: m.vector(u), v: m.vector(v) },
                LightShape::Disc { c, n, r } => LightShape::Disc { c: m.point(c), n: m.vector(n).norm(), r: r * k },
                LightShape::Sphere { c, r } => LightShape::Sphere { c: m.point(c), r: r * k },
                LightShape::Sun { dir, angle } => LightShape::Sun { dir: m.vector(dir).norm(), angle },
            };
        }
        let inv = m.inverse();
        for v in &mut self.volumes {
            v.inv = v.inv * inv;
        }
        for c in &mut self.sounds {
            c.at = c.at.map(|p| m.point(p));
        }
        for s in &mut self.sims {
            s.xf = *m * s.xf;
        }
        // Land has no edges and no front: it can only be moved.
        self.vistas.iter_mut().for_each(|v| v.at = m.point(v.at));
    }

    /// The land in this group and where its origin stands.
    pub fn land(&self) -> Option<(&Rc<Land>, V3)> {
        self.vistas.iter().find_map(|v| match &v.wish {
            Wish::Land(l) => Some((l, v.at)),
            _ => None,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
            && self.lights.is_empty()
            && self.volumes.is_empty()
            && self.sounds.is_empty()
            && self.sims.is_empty()
            && self.vistas.is_empty()
    }

    /// Divide into the pieces that `keep` accepts, with their lights, and all
    /// the rest.
    pub fn split(mut self, keep: impl Fn(&Piece) -> bool) -> (Group, Group) {
        let (a, b): (Vec<Piece>, Vec<Piece>) = std::mem::take(&mut self.pieces).into_iter().partition(|p| keep(p));
        let mut lights: Vec<Option<Light>> = std::mem::take(&mut self.lights).into_iter().map(Some).collect();
        let mut one = Group { set: self.set, ..Group::default() };
        for mut p in a {
            if let Some(l) = p.light {
                one.lights.extend(lights[l].take());
                p.light = Some(one.lights.len() - 1);
            }
            one.pieces.push(p);
        }
        // Lights without a body stay here; those that left close the gaps.
        let mut left = 0;
        let place: Vec<usize> = lights
            .iter()
            .map(|l| {
                left += l.is_some() as usize;
                left
            })
            .collect();
        self.pieces = b.into_iter().map(|p| Piece { light: p.light.map(|l| place[l] - 1), ..p }).collect();
        self.lights = lights.into_iter().flatten().collect();
        (one, self)
    }

    /// Hand the contents to the renderer.
    pub fn into_scene(self, base: Scene) -> Scene {
        let item = |p: Piece| Item {
            shape: p.shape,
            xf: [p.xf; 2],
            materials: p.mats.iter().map(|m| m.mat.clone()).collect(),
            id: p.id,
            light: p.light.map(|l| l as u32),
            no_shadow: p.no_shadow,
            off_camera: p.off_camera,
        };
        Scene { items: self.pieces.into_iter().map(item).collect(), lights: self.lights, volumes: self.volumes, ..base }
    }
}

/// A finished object that others can stand on, with a ray index built on
/// first use and a record of the spots already taken.
pub struct Solid {
    pub group: Group,
    pub bounds: Aabb,
    world: OnceCell<World>,
    pub taken: RefCell<Vec<Aabb>>,
    /// Marks left by what has been set into the surface.
    pub dents: RefCell<Vec<Dent>>,
}

impl Solid {
    pub fn new(group: Group) -> Rc<Solid> {
        let (world, taken, dents) = (OnceCell::new(), RefCell::default(), RefCell::default());
        // Land goes on forever; its middle is its origin.
        let bounds = match group.land() {
            Some((_, o)) if group.pieces.is_empty() => Aabb::new(o, o),
            _ => group.bounds(),
        };
        Rc::new(Solid { bounds, group, world, taken, dents })
    }

    fn hit(&self, o: V3, d: V3) -> Option<Hit> {
        let w = self.world.get_or_init(|| {
            World::new(self.group.solids().map(|(p, xf)| Placed::new(p.shape.clone(), xf, xf)).collect())
        });
        let h = w.hit(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
        (h.item != Hit::NONE).then_some(h)
    }

    /// Distance along `d` from `o` to the first surface.
    pub fn cast(&self, o: V3, d: V3) -> Option<f32> {
        self.hit(o, d).map(|h| h.t)
    }

    /// First surface point along `d` from `o`, and the normal there.
    pub fn touch(&self, o: V3, d: V3) -> Option<(V3, V3)> {
        self.hit(o, d).map(|h| {
            let p = &self.group.pieces[h.item as usize];
            surface_at(&p.shape.mesh, &p.xf, h.tri as usize, h.u, h.v)
        })
    }

    /// Highest surface at `(x, z)`.
    pub fn top_at(&self, x: f32, z: f32) -> Option<f32> {
        let y = self.bounds.hi.y + 1.0;
        let top = self.cast(v3(x, y, z), -V3::Y).map(|t| y - t);
        let land = self.group.land().map(|(l, o)| l.at(x - o.x, z - o.z) + o.y);
        [top, land].into_iter().flatten().reduce(f32::max)
    }

    /// Lowest surface at `(x, z)`.
    pub fn bottom_at(&self, x: f32, z: f32) -> Option<f32> {
        let y = self.bounds.lo.y - 1.0;
        self.cast(v3(x, y, z), V3::Y).map(|t| y + t)
    }
}
