//! What an object statement evaluates to: placed geometry and lights that
//! move together, and the questions layout asks about them.

use crate::cover::{surface_at, Dent};
use crate::material::Mat;
use crate::sims::Order;
use crate::vista::Vista;
use em_base::{hash, par, v3, Aabb, Xf, V3};
use em_geo::{Hit, Placed, Ray, Shape, World};
use em_scene::{Cue, Item, Light, LightShape, Scene, Volume};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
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
    /// Left lying by use, as crumbs are: one sees it, but nothing rests on it,
    /// runs into it or makes room for it.
    pub slight: bool,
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
    /// Outlines of the parts that the film looks at, by name.
    pub parts: Vec<(Rc<str>, Vec<V3>)>,
    /// How many copies of one thing this is; none unless they were made by a
    /// statement about several.
    pub copies: usize,
}

impl Group {
    /// Its pieces, and those of loose bodies where they begin: all that has a
    /// size and gets in the way.
    pub fn solids(&self) -> impl Iterator<Item = (&Piece, Xf)> {
        let loose = self.sims.iter().flat_map(|o| o.bodies().iter().map(|p| (p, o.xf * p.xf)));
        self.pieces.iter().filter(|p| !p.slight).map(|p| (p, p.xf)).chain(loose)
    }

    pub fn bounds(&self) -> Aabb {
        self.solids().fold(Aabb::EMPTY, |b, (p, xf)| b.union(&p.shape.bounds().transformed(&xf)))
    }

    /// The same made from triangles `k` times as wide, for far away.
    pub fn coarser(&self, k: f32) -> Group {
        Group::all_coarser(&[(self, k)]).swap_remove(0)
    }

    /// Several groups, each made that much coarser, all at the same time.
    pub fn all_coarser(these: &[(&Group, f32)]) -> Vec<Group> {
        let jobs: Vec<(&Arc<Shape>, f32, u64)> = these.iter().flat_map(|&(g, k)| g.pieces.iter().map(move |p| (&p.shape, k, p.id))).collect();
        let done = par::map(jobs.len(), |i| {
            let (shape, k, lot) = jobs[i];
            if k > 1.0 { Arc::new(Shape::new(shape.mesh.coarser(k, lot))) } else { shape.clone() }
        });
        let mut done = done.into_iter();
        let mut now = |p: &Piece| Piece { shape: done.next().expect("every piece was made"), ..p.clone() };
        these.iter().map(|(g, _)| Group { pieces: g.pieces.iter().map(&mut now).collect(), ..(*g).clone() }).collect()
    }

    /// Is there anything in it that bends in the wind?
    pub fn gives(&self) -> bool {
        self.pieces.iter().any(|p| !p.shape.mesh.springs.is_empty())
    }

    /// The same, giving way to the wind `k` times as much.
    pub fn softer(&self, k: f32) -> Group {
        let pieces = self.pieces.iter().map(|p| Piece { shape: Arc::new(p.shape.softer(k)), ..p.clone() }).collect();
        Group { pieces, ..self.clone() }
    }

    /// Add everything in `o`; `id` keeps copies of one definition apart.
    pub fn append(&mut self, o: &Group, id: u64) {
        // What consists of scenery only is scenery.
        self.set = if o.is_empty() { self.set } else { o.set && (self.set || self.is_empty()) };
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
        self.parts.extend(o.parts.iter().cloned());
    }

    /// Add copy number `i` of what is repeated here.
    pub fn repeat(&mut self, o: &Group, i: usize) {
        self.append(o, i as u64);
        self.copies += 1;
    }

    pub fn transform(&mut self, m: &Xf) {
        for p in &mut self.pieces {
            p.xf = *m * p.xf;
        }
        let k = m.mean_scale();
        for l in &mut self.lights {
            l.shape = match l.shape {
                LightShape::Rect { c, u, v } => LightShape::Rect { c: m.point(c), u: m.vector(u), v: m.vector(v) },
                LightShape::Disc { c, n, r } => LightShape::Disc { c: m.point(c), n: m.vector(n).norm(), r: r * k },
                LightShape::Sphere { c, r } => LightShape::Sphere { c: m.point(c), r: r * k },
                LightShape::Sun { dir, angle } => LightShape::Sun { dir: m.vector(dir).norm(), angle },
            };
        }
        let inv = m.inverse();
        for v in &mut self.volumes {
            v.inv = v.inv * inv;
            // A larger one looks the same, only larger.
            (v.scatter, v.absorb, v.emit) = (v.scatter / k, v.absorb / k, v.emit / k);
        }
        for c in &mut self.sounds {
            c.at = c.at.map(|p| m.point(p));
        }
        for s in &mut self.sims {
            s.xf = *m * s.xf;
        }
        // Land has no edges and no front: it can only be moved.
        self.vistas.iter_mut().for_each(|v| v.at = m.point(v.at));
        self.parts.iter_mut().flat_map(|p| &mut p.1).for_each(|q| *q = m.point(*q));
    }

    /// Its lights, and after them a lamp for every flame.
    pub fn shining(&self) -> Vec<Light> {
        self.lights.iter().cloned().chain(self.volumes.iter().filter_map(|v| v.glow(0.0))).collect()
    }

    /// Height of the land or water in this group.
    pub fn ground(&self, x: f32, z: f32) -> Option<f32> {
        self.vistas.iter().filter_map(|v| v.top(x, z)).reduce(f32::max)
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

/// The points that lie farthest out in some direction or other.
fn farthest(points: impl Iterator<Item = V3>) -> Vec<V3> {
    const N: usize = 128;
    // Directions spread evenly over the sphere.
    let way = |k: usize| {
        let (y, a) = (1.0 - 2.0 * (k as f32 + 0.5) / N as f32, k as f32 * 2.399_963);
        let r = (1.0 - y * y).sqrt();
        v3(r * a.cos(), y, r * a.sin())
    };
    let ways: Vec<V3> = (0..N).map(way).collect();
    let mut best = vec![(f32::NEG_INFINITY, V3::ZERO); N];
    for p in points {
        for (d, b) in ways.iter().zip(&mut best) {
            let far = d.dot(p);
            if far > b.0 {
                *b = (far, p);
            }
        }
    }
    best.into_iter().filter(|b| b.0.is_finite()).map(|b| b.1).collect()
}

/// A finished object that others can stand on, with a ray index built on
/// first use and a record of the spots already taken.
pub struct Solid {
    pub group: Group,
    pub bounds: Aabb,
    /// The point it is modelled around.
    pub origin: V3,
    world: OnceCell<World>,
    /// Lowest and highest points all over its footprint, and those that stand
    /// out farthest in any direction.
    feet: OnceCell<Vec<V3>>,
    peaks: OnceCell<Vec<V3>>,
    outline: OnceCell<Vec<V3>>,
    pub taken: RefCell<Vec<Aabb>>,
    /// Marks left by what has been set into the surface.
    pub dents: RefCell<Vec<Dent>>,
    /// The same with a cloth over it, once there is one: what comes later
    /// stands on that.
    pub covered: RefCell<Option<Rc<Solid>>>,
}

impl Solid {
    pub fn new(group: Group) -> Rc<Solid> {
        Solid::around(V3::ZERO, group)
    }

    pub fn around(origin: V3, group: Group) -> Rc<Solid> {
        Solid::reaching(Aabb::EMPTY, origin, group)
    }

    /// One that will also fill `reach`, such as liquid still to come.
    pub fn reaching(reach: Aabb, origin: V3, group: Group) -> Rc<Solid> {
        // Land goes on forever; its middle is its origin.
        let bounds = match group.vistas.first() {
            Some(v) if group.pieces.is_empty() => Aabb::new(v.at, v.at),
            _ => group.bounds().union(&reach),
        };
        let (world, feet, peaks, outline) = Default::default();
        Rc::new(Solid { bounds, group, origin, world, feet, peaks, outline, taken: RefCell::default(), dents: RefCell::default(), covered: RefCell::default() })
    }

    /// What `whole` is when only the points of `outline` matter for its size.
    pub fn part(whole: &Solid, outline: Vec<V3>) -> Rc<Solid> {
        let mut bounds = Aabb::EMPTY;
        outline.iter().for_each(|p| bounds.grow(*p));
        let (world, feet, peaks) = Default::default();
        let (group, outline) = (whole.group.clone(), OnceCell::from(outline));
        Rc::new(Solid { bounds, origin: bounds.center(), group, world, feet, peaks, outline, taken: RefCell::default(), dents: RefCell::default(), covered: RefCell::default() })
    }

    /// Its surface as it is by now.
    pub fn top(self: &Rc<Solid>) -> Rc<Solid> {
        self.covered.borrow().as_ref().map_or(self.clone(), |s| s.top())
    }

    /// Put something over it that later things stand on.
    pub fn cover_with(self: &Rc<Solid>, cloth: &Piece) {
        let under = self.top();
        let mut group = under.group.clone();
        group.pieces.push(cloth.clone());
        let over = Solid::around(under.origin, group);
        over.taken.replace(under.taken.borrow().clone());
        self.covered.replace(Some(over));
    }

    /// Take over what stands on `before` and what covers it: that is the same
    /// thing before it was moved by `m`.
    pub fn carry(&self, before: &Solid, m: &Xf) {
        self.taken.replace(before.taken.borrow().iter().map(|b| b.transformed(m)).collect());
        self.covered.replace(before.covered.borrow().as_ref().map(|s| s.moved(m)));
    }

    pub fn moved(&self, m: &Xf) -> Rc<Solid> {
        let mut g = self.group.clone();
        g.transform(m);
        Solid::around(m.point(self.origin), g)
    }

    /// Where things go that stand on it: its axis, handle or no handle. An
    /// outline drawn from its corner has none, and its centre serves.
    pub fn middle(&self) -> V3 {
        let (c, reach) = (self.bounds.center(), self.bounds.size() * 0.25);
        let off = (self.origin - c).map(f32::abs);
        if off.x < reach.x && off.z < reach.z { self.origin } else { c }
    }

    /// The lowest points of the surface, one from each part of the footprint:
    /// whatever it stands on touches one of them.
    pub fn feet(&self) -> &[V3] {
        self.feet.get_or_init(|| self.extremes(-1.0, 12))
    }

    /// Is it flat on top, and as high and wide as what one puts things on?
    pub fn is_table(&self) -> bool {
        const SPOTS: [(f32, f32); 5] = [(0.0, 0.0), (0.3, 0.1), (-0.3, -0.1), (0.1, 0.3), (-0.1, -0.3)];
        let (c, size, high) = (self.bounds.center(), self.bounds.size(), self.bounds.hi.y);
        let level = |x: f32, z: f32| self.top_at(c.x + x * size.x, c.z + z * size.z).is_some_and(|y| high - y < 2.0);
        (35.0..125.0).contains(&high) && size.x.min(size.z) > 38.0 && SPOTS.iter().all(|&(x, z)| level(x, z))
    }

    /// Of its footprint, seen from above.
    pub fn area(&self) -> f32 {
        self.bounds.size().x * self.bounds.size().z
    }

    /// Height of the very lowest; `bounds` around a leaning thing reach deeper.
    pub fn lowest(&self) -> f32 {
        self.feet().iter().map(|f| f.y).reduce(f32::min).unwrap_or(self.bounds.lo.y)
    }

    /// The highest points likewise.
    pub fn peaks(&self) -> &[V3] {
        self.peaks.get_or_init(|| self.extremes(1.0, 24))
    }

    /// Points enough to tell how large it appears from any side, flames
    /// included.
    pub fn outline(&self) -> &[V3] {
        self.outline.get_or_init(|| {
            let mut shapes: HashMap<*const Shape, Vec<V3>> = HashMap::new();
            let all = self.group.solids().flat_map(|(p, xf)| {
                let own = shapes.entry(Arc::as_ptr(&p.shape)).or_insert_with(|| farthest(p.shape.mesh.p.iter().copied()));
                own.iter().map(|q| xf.point(*q)).collect::<Vec<_>>()
            });
            let flames = self.group.volumes.iter().filter(|v| v.emit != V3::ZERO);
            farthest(all.chain(flames.flat_map(|v| v.bounds.corners().map(|p| v.inv.inverse().point(p)))))
        })
    }

    /// The vertex farthest up (or down, for `way` -1) in each of `n` by `n`
    /// cells over the footprint.
    fn extremes(&self, way: f32, n: usize) -> Vec<V3> {
        let (lo, size) = (self.bounds.lo, self.bounds.size());
        let cell = |v: f32, w: f32| ((v / w.max(1e-6) * n as f32) as usize).min(n - 1);
        let mut best: Vec<Option<V3>> = vec![None; n * n];
        for (p, xf) in self.group.solids() {
            for q in p.shape.mesh.p.iter().map(|q| xf.point(*q)) {
                let c = &mut best[cell(q.z - lo.z, size.z) * n + cell(q.x - lo.x, size.x)];
                if c.is_none_or(|b| q.y * way > b.y * way) {
                    *c = Some(q);
                }
            }
        }
        best.into_iter().flatten().collect()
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

    /// The piece that a ray meets first, and how far away.
    pub fn met(&self, o: V3, d: V3) -> Option<(f32, &Piece)> {
        let h = self.hit(o, d)?;
        self.group.solids().nth(h.item as usize).map(|(p, _)| (h.t, p))
    }

    /// First surface point along `d` from `o`, and the normal there.
    pub fn touch(&self, o: V3, d: V3) -> Option<(V3, V3)> {
        self.hit(o, d).and_then(|h| {
            let (p, xf) = self.group.solids().nth(h.item as usize)?;
            Some(surface_at(&p.shape.mesh, &xf, h.tri as usize, h.u, h.v))
        })
    }

    /// Highest surface at `(x, z)`.
    pub fn top_at(&self, x: f32, z: f32) -> Option<f32> {
        let y = self.bounds.hi.y + 1.0;
        let top = self.cast(v3(x, y, z), -V3::Y).map(|t| y - t);
        [top, self.group.ground(x, z)].into_iter().flatten().reduce(f32::max)
    }

    /// Lowest surface at `(x, z)`.
    pub fn bottom_at(&self, x: f32, z: f32) -> Option<f32> {
        let y = self.bounds.lo.y - 1.0;
        self.cast(v3(x, y, z), V3::Y).map(|t| y + t)
    }
}
