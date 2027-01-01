//! What an object statement evaluates to: placed geometry and lights that
//! move together, and the questions layout asks about them.

use crate::cover::{surface_at, Dent};
use crate::material::Mat;
use crate::sims::Order;
use crate::vista::Vista;
use em_base::simd::Ix8;
use em_base::{hash, par, v3, Aabb, Fx8, Xf, Xf8, LANES, V3, V3x8};
use em_geo::{Few, Hit, PlainWorld, Ray, Rays, Shape};
use em_scene::{Cue, Item, Light, LightShape, Scene, Slot, Volume, Water};
use std::array::from_fn;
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
    pub waters: Vec<Water>,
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

    /// Several groups, each made that much coarser, all at the same time. What occurs in more
    /// than one of them, such as a plant for near and far, is taken apart only once.
    pub fn all_coarser(these: &[(&Group, f32)]) -> Vec<Group> {
        type Job<'a> = (&'a Arc<Shape>, u64, Vec<f32>);
        let (mut jobs, mut known): (Vec<Job>, HashMap<_, usize>) = Default::default();
        // Which job makes a piece, and which of its results that is.
        let mut places = vec![];
        for (p, k) in these.iter().flat_map(|&(g, k)| g.pieces.iter().map(move |p| (p, k))).filter(|(_, k)| *k > 1.0) {
            let job = *known.entry((Arc::as_ptr(&p.shape), p.id)).or_insert(jobs.len());
            if job == jobs.len() {
                jobs.push((&p.shape, p.id, vec![]));
            }
            let ks = &mut jobs[job].2;
            let at = ks.iter().position(|q| *q == k).unwrap_or(ks.len());
            if at == ks.len() {
                ks.push(k);
            }
            places.push((job, at));
        }
        let done: Vec<Vec<Arc<Shape>>> = par::map(jobs.len(), |i| {
            let (shape, lot, ks) = &jobs[i];
            shape.mesh.all_coarser(ks, *lot).into_iter().map(|m| Arc::new(Shape::new(m).roughly(shape.is_rough()))).collect()
        });
        let mut places = places.into_iter().map(|(job, at)| done[job][at].clone());
        let mut now = |p: &Piece| Piece { shape: places.next().expect("every piece was made"), ..p.clone() };
        these.iter().map(|(g, k)| if *k > 1.0 { Group { pieces: g.pieces.iter().map(&mut now).collect(), ..(*g).clone() } } else { (*g).clone() }).collect()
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
        self.waters.extend(o.waters.iter().map(|w| Water { id: hash::combine64(id, w.id), ..w.clone() }));
        self.sounds.extend(o.sounds.iter().map(|c| Cue { id: hash::combine64(id, c.id), ..c.clone() }));
        self.sims.extend(o.sims.iter().map(|s| Order { id: hash::combine64(id, s.id), ..s.clone() }));
        self.vistas.extend(o.vistas.iter().map(|v| Vista { id: hash::combine64(id, v.id), ..v.clone() }));
        self.parts.extend(o.parts.iter().cloned());
    }

    /// Add everything in `o` keeping its identities as they are.
    pub fn append_raw(&mut self, o: &Group) {
        self.set = if o.is_empty() { self.set } else { o.set && (self.set || self.is_empty()) };
        let base = self.lights.len();
        self.pieces.extend(o.pieces.iter().map(|p| Piece {
            light: p.light.map(|l| l + base),
            ..p.clone()
        }));
        self.lights.extend(o.lights.iter().cloned());
        self.volumes.extend(o.volumes.iter().cloned());
        self.sounds.extend(o.sounds.iter().cloned());
        self.sims.extend(o.sims.iter().cloned());
        self.vistas.extend(o.vistas.iter().cloned());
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
        for w in &mut self.waters {
            let p = m.point(v3(0.0, w.level, 0.0));
            w.level = p.y;
            if let Some([x0, z0, x1, z1]) = w.span {
                let a = m.point(v3(x0, 0.0, z0));
                let b = m.point(v3(x1, 0.0, z1));
                w.span = Some([a.x.min(b.x), a.z.min(b.z), a.x.max(b.x), a.z.max(b.z)]);
            }
            if w.horizon[3] > 0.0 {
                let e = m.point(v3(w.horizon[0], 0.0, w.horizon[1]));
                (w.horizon[0], w.horizon[1]) = (e.x, e.z);
            }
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

    /// Is there nothing in it but what has a shape of its own that stays?
    pub fn is_solid(&self) -> bool {
        self.lights.is_empty() && self.volumes.is_empty() && self.waters.is_empty() && self.sims.is_empty() && self.vistas.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
            && self.lights.is_empty()
            && self.volumes.is_empty()
            && self.waters.is_empty()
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
        let mut waters = self.waters;
        // Bounded horizontal water surfaces (pools, garden ponds) register as
        // waters automatically so their walls and stones get a wet rim too.
        for p in &self.pieces {
            if waters.iter().any(|w| w.id == p.id) {
                continue;
            }
            let is_water = p.mats.iter().any(|m| m.mat.drives(Slot::Clear) && (m.mat.ior - 1.333).abs() < 0.03);
            if !is_water {
                continue;
            }
            let b = p.shape.bounds().transformed(&p.xf);
            let s = b.size();
            if s.x >= 100.0 && s.z >= 100.0 && s.y < 30.0 {
                waters.push(Water {
                    level: b.center().y,
                    span: Some([b.lo.x, b.lo.z, b.hi.x, b.hi.z]),
                    reach: 2.5,
                    damp: 3.5,
                    horizon: [0.0; 4],
                    id: p.id,
                });
            }
        }
        let item = |p: Piece| Item {
            shape: p.shape,
            xf: [p.xf; 2],
            materials: p.mats.iter().map(|m| m.mat.clone()).collect(),
            id: p.id,
            light: p.light.map(|l| l as u32),
            no_shadow: p.no_shadow,
            off_camera: p.off_camera,
        };
        Scene { items: self.pieces.into_iter().map(item).collect(), lights: self.lights, volumes: self.volumes, waters, ..base }
    }
}

const FARTHEST_DIRS: usize = 128;

/// For each of the directions spread over the sphere, the point farthest out in it.
fn farthest_by_dir(points: &[V3]) -> [Option<V3>; FARTHEST_DIRS] {
    /// So many points in a row are looked at only if the box around them reaches out far
    /// enough.
    const ROW: usize = 32;
    /// One of so many tells beforehand how far that is at least.
    const SOME: usize = 23;
    // Directions spread evenly over the sphere.
    let way = |k: usize| {
        let (y, a) = (1.0 - 2.0 * (k as f32 + 0.5) / FARTHEST_DIRS as f32, k as f32 * 2.399_963);
        let r = (1.0 - y * y).sqrt();
        v3(r * a.cos(), y, r * a.sin())
    };
    let ways: [V3x8; FARTHEST_DIRS / LANES] = from_fn(|k| V3x8::from_lanes(|l| way(k * LANES + l)));
    let none = Fx8::splat(f32::NEG_INFINITY);
    let far = |d: &V3x8, p: &V3| d.x * p.x + d.y * p.y + d.z * p.z;
    // Of two the second one counts where the first is not a number.
    let least = ways.map(|d| points.iter().step_by(SOME).fold(none, |least, p| far(&d, p).max(least)));
    let mut best = [(none, V3x8::zero()); FARTHEST_DIRS / LANES];
    for row in points.chunks(ROW) {
        let mut around = Aabb::EMPTY;
        row.iter().for_each(|p| around.grow(*p));
        for ((d, least), (most, at)) in ways.iter().zip(&least).zip(&mut best) {
            // Added up in the same order as for a point, no point comes out farther.
            let corner = (*d * V3x8::splat(around.lo)).max(*d * V3x8::splat(around.hi));
            let reaches = corner.x + corner.y + corner.z;
            if (reaches.le(*most) | reaches.lt(*least)).all() {
                continue;
            }
            for p in row {
                let here = far(d, p);
                let farther = here.gt(*most);
                (*most, *at) = (farther.select(here, *most), V3x8::select(farther, V3x8::splat(*p), *at));
            }
        }
    }
    let mut out = [None; FARTHEST_DIRS];
    for (chunk, (far, at)) in best.iter().enumerate() {
        let fars = far.to_array();
        let pts = at.to_lanes();
        for l in 0..LANES {
            if fars[l].is_finite() {
                out[chunk * LANES + l] = Some(pts[l]);
            }
        }
    }
    out
}

/// The points that lie farthest out in some direction or other.
fn farthest(points: &[V3]) -> Vec<V3> {
    farthest_by_dir(points).into_iter().flatten().collect()
}

/// A finished object that others can stand on, with a ray index built on
/// first use and a record of the spots already taken.
pub struct Solid {
    pub group: Group,
    pub bounds: Aabb,
    /// Extent of every solid piece in `group`, used to turn away rays that miss it.
    reach: Aabb,
    /// The point it is modelled around.
    pub origin: V3,
    world: OnceCell<PlainWorld>,
    /// What serves the few rays that ask about something rough.
    few: OnceCell<Option<Few>>,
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
        let own = group.bounds();
        // Land goes on forever; its middle is its origin.
        let bounds = match group.vistas.first() {
            Some(v) if group.pieces.is_empty() => Aabb::new(v.at, v.at),
            _ => own.union(&reach),
        };
        let (world, few, feet, peaks, outline) = Default::default();
        Rc::new(Solid { bounds, reach: own, group, origin, world, few, feet, peaks, outline, taken: RefCell::default(), dents: RefCell::default(), covered: RefCell::default() })
    }

    /// What `whole` is when only the points of `outline` matter for its size.
    pub fn part(whole: &Solid, outline: Vec<V3>) -> Rc<Solid> {
        let mut bounds = Aabb::EMPTY;
        outline.iter().for_each(|p| bounds.grow(*p));
        let (world, few, feet, peaks) = Default::default();
        let (group, outline) = (whole.group.clone(), OnceCell::from(outline));
        Rc::new(Solid { bounds, reach: whole.reach, origin: bounds.center(), group, world, few, feet, peaks, outline, taken: RefCell::default(), dents: RefCell::default(), covered: RefCell::default() })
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

    /// Whether it is the same thing in the same place `later`. What flickers or is
    /// yet to be simulated is not.
    pub fn rests(&self, later: &Solid) -> bool {
        let told = |p: &Piece| (Arc::as_ptr(&p.shape), p.xf, p.id, p.off_camera, p.slight);
        let ([a, b], quiet) = ([&self.group, &later.group], |g: &Group| g.volumes.is_empty() && g.sims.is_empty());
        self.bounds == later.bounds
            && a.copies == b.copies
            && quiet(a)
            && quiet(b)
            && a.pieces.len() == b.pieces.len()
            && a.pieces.iter().zip(&b.pieces).all(|(a, b)| told(a) == told(b))
    }

    /// A copy shifted by `offset` with `id` on each piece, keeping its bounds without
    /// re-transforming every shape.
    pub fn translated(&self, offset: V3, id: u64) -> Rc<Solid> {
        let pieces = self
            .group
            .pieces
            .iter()
            .map(|p| Piece { xf: Xf { o: p.xf.o + offset, ..p.xf }, id, ..p.clone() })
            .collect();
        let group = Group { pieces, set: self.group.set, copies: self.group.copies, ..Group::default() };
        let bounds = Aabb::new(self.bounds.lo + offset, self.bounds.hi + offset);
        let reach = Aabb::new(self.reach.lo + offset, self.reach.hi + offset);
        let (world, few, feet, peaks, outline) = Default::default();
        Rc::new(Solid { bounds, reach, group, origin: self.origin + offset, world, few, feet, peaks, outline, taken: RefCell::default(), dents: RefCell::default(), covered: RefCell::default() })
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
            let bits = |v: f32| if v == 0.0 { 0 } else { v.to_bits() };
            let linear_key = |shape: &Arc<Shape>, xf: &Xf| {
                (
                    Arc::as_ptr(shape) as usize,
                    [bits(xf.x.x), bits(xf.x.y), bits(xf.x.z), bits(xf.y.x), bits(xf.y.y), bits(xf.y.z), bits(xf.z.x), bits(xf.z.y), bits(xf.z.z)],
                )
            };
            let mut shapes: HashMap<*const Shape, Vec<V3>> = HashMap::new();
            let mut buckets: HashMap<(usize, [u32; 9]), (&Arc<Shape>, Xf, Vec<V3>)> = HashMap::new();
            for (p, xf) in self.group.solids() {
                let key = linear_key(&p.shape, &xf);
                buckets
                    .entry(key)
                    .or_insert_with(|| (&p.shape, Xf { o: V3::ZERO, ..xf }, vec![]))
                    .2
                    .push(xf.o);
            }
            let mut all = vec![];
            for (_, (shape, linear, origins)) in buckets {
                let own = shapes.entry(Arc::as_ptr(shape)).or_insert_with(|| farthest(&shape.mesh.p));
                if origins.len() <= 2 {
                    for o in origins {
                        let xf = Xf { o, ..linear };
                        all.extend(own.iter().map(|q| xf.point(*q)));
                    }
                } else {
                    // For copies that differ only in position, the farthest point in any direction
                    // is the sum of the farthest point of the shape and the farthest position.
                    let turned: Vec<V3> = own.iter().map(|q| linear.vector(*q)).collect();
                    let best_q = farthest_by_dir(&turned);
                    let best_o = farthest_by_dir(&origins);
                    for (q, o) in best_q.into_iter().zip(best_o) {
                        if let (Some(q), Some(o)) = (q, o) {
                            all.push(q + o);
                        }
                    }
                }
            }
            let flames = self.group.volumes.iter().filter(|v| v.emit != V3::ZERO);
            all.extend(flames.flat_map(|v| v.bounds.corners().map(|p| v.inv.inverse().point(p))));
            farthest(&all)
        })
    }

    /// The vertex farthest up (or down, for `way` -1) in each of `n` by `n`
    /// cells over the footprint.
    fn extremes(&self, way: f32, n: usize) -> Vec<V3> {
        let (lo, size) = (self.bounds.lo, self.bounds.size());
        let last = Fx8::splat(n as f32 - 1.0);
        let cell = |v: Fx8, w: f32| (v / w.max(1e-6) * n as f32).max(Fx8::zero()).min(last).to_int();
        // How far up it gets in each cell, and where.
        let mut best: Vec<Option<(f32, V3)>> = vec![None; n * n];
        for (p, xf) in self.group.solids() {
            let (all, xf) = (&p.shape.mesh.p, Xf8::splat(&xf));
            for k in (0..all.len()).step_by(LANES) {
                let q = xf.point(V3x8::load_at(all, &from_fn(|l| (k + l).min(all.len() - 1) as u32)));
                let cells = cell(q.z - lo.z, size.z) * Ix8::splat(n as i32) + cell(q.x - lo.x, size.x);
                for (l, (c, high)) in cells.to_array().into_iter().zip((q.y * way).to_array()).enumerate() {
                    let b = &mut best[c as usize];
                    if b.is_none_or(|b| high > b.0) {
                        *b = Some((high, q.lane(l)));
                    }
                }
            }
        }
        best.into_iter().flatten().map(|b| b.1).collect()
    }

    /// Whether a ray index has already been built for this object.
    pub(crate) fn has_world(&self) -> bool {
        self.world.get().is_some()
    }

    fn world(&self) -> &PlainWorld {
        self.world.get_or_init(|| PlainWorld::new(self.group.solids().map(|(p, xf)| (p.shape.clone(), xf))))
    }

    fn hit(&self, o: V3, d: V3) -> Option<Hit> {
        if !crosses(&self.reach, o, d) {
            return None;
        }
        let h = self.world().same(endless(o, d));
        (h.item != Hit::NONE).then_some(h)
    }

    /// Distance along `d` from `o` to the first surface.
    pub fn cast(&self, o: V3, d: V3) -> Option<f32> {
        if !crosses(&self.reach, o, d) {
            return None;
        }
        match self.few() {
            Some(few) => few.first(o, d),
            None => Some(self.world().far(endless(o, d))).filter(|t| t.is_finite()),
        }
    }

    /// The same for rays side by side, but for rounding. Those that meet nothing go on
    /// forever.
    pub fn cast_together(&self, rays: Rays) -> [f32; LANES] {
        self.world().hit_together(rays).map(|h| h.t)
    }

    /// First hit for each of eight rays side by side.
    pub fn hits_together(&self, rays: Rays) -> [Hit; LANES] {
        self.world().hit_together(rays)
    }

    /// Whether it is made for a single look and not for a film.
    pub fn is_rough(&self) -> bool {
        self.few().is_some()
    }

    fn few(&self) -> Option<&Few> {
        let of = || Few::new(self.group.solids().map(|(p, xf)| (p.shape.clone(), xf)));
        self.few.get_or_init(|| self.group.solids().any(|(p, _)| p.shape.is_rough()).then(of)).as_ref()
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

    /// The room that nothing else can stand in. The puddle around a pat of butter
    /// is none of it, unless there is nothing but a puddle.
    pub fn room(&self) -> Aabb {
        let firm = |p: &Piece| p.mats.iter().any(|m| m.visc.is_none());
        if self.group.solids().all(|(p, _)| firm(p)) {
            return self.bounds;
        }
        let room = self.group.solids().filter(|(p, _)| firm(p)).fold(Aabb::EMPTY, |b, (p, xf)| b.union(&p.shape.bounds().transformed(&xf)));
        if room.is_empty() { self.bounds } else { room }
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

fn endless(o: V3, d: V3) -> Ray {
    Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }
}

/// Distances `(near, far)` along `d` from `o` where the ray crosses `b`, if at all.
pub(crate) fn box_span(b: &Aabb, o: V3, d: V3) -> Option<(f32, f32)> {
    if b.is_empty() {
        return None;
    }
    let (mut near, mut far) = (0.0f32, f32::INFINITY);
    for (lo, hi, o, d) in [(b.lo.x, b.hi.x, o.x, d.x), (b.lo.y, b.hi.y, o.y, d.y), (b.lo.z, b.hi.z, o.z, d.z)] {
        if d == 0.0 {
            if o < lo - 1e-3 || o > hi + 1e-3 {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo - o) / d, (hi - o) / d);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far * 1.0001 + 1e-3).then_some((near, far))
}

/// Does the ray from `o` along `d` meet `b`?
pub(crate) fn crosses(b: &Aabb, o: V3, d: V3) -> bool {
    box_span(b, o, d).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Film;
    use em_base::hash::Rng;

    fn made(src: &str) -> Group {
        Film::compile(src).unwrap().things()
    }

    fn strewn(rng: &mut Rng, by: f32) -> V3 {
        v3(rng.range(-by, by), rng.range(-by, by), rng.range(-by, by))
    }

    /// Those that stand out farthest are found among many just as if each were tried, and
    /// those that are nowhere do not count.
    #[test]
    fn the_farthest_points_are_those_of_a_plain_search() {
        let mut rng = Rng::new(3);
        // Small heaps, and here and there one that stands out.
        let mut points: Vec<V3> = (0..900).map(|k| strewn(&mut rng, if k % 200 == 7 { 9.0 } else { 1.0 }) + V3::X * (k / 100) as f32).collect();
        points.extend_from_within(100..300);
        let mut torn = points.clone();
        torn.iter_mut().step_by(23).for_each(|p| p.y = f32::NAN);
        let mut endless = torn.clone();
        endless[40].z = f32::INFINITY;
        for some in [&points[..], &points[..3], &points[640..705], &[], &torn, &endless] {
            let way = |k: usize| {
                let (y, a) = (1.0 - 2.0 * (k as f32 + 0.5) / 128.0, k as f32 * 2.399_963);
                let r = (1.0 - y * y).sqrt();
                v3(r * a.cos(), y, r * a.sin())
            };
            let best = |d: V3| some.iter().fold((f32::NEG_INFINITY, V3::ZERO), |b, p| if d.dot(*p) > b.0 { (d.dot(*p), *p) } else { b });
            let plain: Vec<V3> = (0..128).map(|k| best(way(k))).filter(|b| b.0.is_finite()).map(|b| b.1).collect();
            assert_eq!(farthest(some), plain, "{} points", some.len());
        }
    }

    #[test]
    fn feet_and_peaks_are_the_lowest_and_highest_corners_of_each_cell() {
        // Nobody can say how high the ball is.
        let mut g = made("ball 1 at 0,0\nmug\nbox 3,2,4 round .2 at 9 turn 20");
        g.pieces[0].xf.o.y = f32::NAN;
        let s = Solid::new(g);
        let (lo, size) = (s.bounds.lo, s.bounds.size());
        for (way, n) in [(1.0, 5), (-1.0, 4)] {
            let mut plain: Vec<Option<V3>> = vec![None; n * n];
            for (p, xf) in s.group.solids() {
                for q in p.shape.mesh.p.iter().map(|q| xf.point(*q)) {
                    let cell = |v: f32, w: f32| ((v / w * n as f32) as usize).min(n - 1);
                    let best = &mut plain[cell(q.z - lo.z, size.z) * n + cell(q.x - lo.x, size.x)];
                    if best.is_none_or(|b| q.y * way > b.y * way) {
                        *best = Some(q);
                    }
                }
            }
            let told = |all: Vec<V3>| format!("{all:?}");
            assert_eq!(told(s.extremes(way, n)), told(plain.into_iter().flatten().collect()), "{n}");
            assert!(s.extremes(way, n).iter().any(|p| p.y.is_nan()) && s.extremes(way, n).iter().any(|p| p.y.is_finite()));
        }
    }

    /// What several groups have in common is made coarser once, and comes out as if each
    /// had been by itself.
    #[test]
    fn groups_share_what_is_made_coarser_for_them() {
        let g = made("ball 3\nbox 4 round .5 at 9");
        let all = Group::all_coarser(&[(&g, 4.0), (&g, 1.0), (&g, 8.0), (&g, 4.0)]);
        let shared = |a: &Group, b: &Group| a.pieces.iter().zip(&b.pieces).all(|(a, b)| Arc::ptr_eq(&a.shape, &b.shape));
        assert!(shared(&all[0], &all[3]) && shared(&all[1], &g) && !shared(&all[0], &all[2]));
        for (one, k) in [(&all[0], 4.0), (&all[2], 8.0)] {
            for (a, b) in one.pieces.iter().zip(&g.coarser(k).pieces) {
                assert_eq!((&a.shape.mesh.p, &a.shape.mesh.tri, a.id), (&b.shape.mesh.p, &b.shape.mesh.tri, b.id), "{k}");
            }
        }
    }

    /// Rays get as far whether they go alone or side by side, and whatever else is asked of them.
    #[test]
    fn rays_meet_a_thing_at_the_same_place_whoever_asks() {
        let s = Solid::new(made("mug\nball 3 at 9\nplate at -20"));
        let mut rng = Rng::new(4);
        let rays: Vec<(V3, V3)> = (0..800).map(|_| (strewn(&mut rng, 40.0), strewn(&mut rng, 9.0))).map(|(o, to)| (o, (to - o).norm())).collect();
        let mut hits = 0;
        for eight in rays.chunks(LANES) {
            let [o, d] = [V3x8::from_lanes(|l| eight[l].0), V3x8::from_lanes(|l| eight[l].1)];
            let together = s.cast_together(Rays { o, d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) });
            for (&(o, d), far) in eight.iter().zip(together) {
                let alone = s.cast(o, d);
                assert_eq!((alone.unwrap_or(f32::INFINITY), s.met(o, d).map(|m| m.0)), (far, alone));
                let there = s.touch(o, d).map(|(p, _)| p);
                assert_eq!(there.is_some(), alone.is_some());
                assert!(there.is_none_or(|p| (p - (o + d * far)).len() < 1e-3), "{there:?}");
                hits += there.is_some() as u32;
            }
        }
        assert!(hits > 100, "{hits}");
    }

    #[test]
    fn rays_that_miss_the_box_build_no_index() {
        let s = Solid::new(made("box 4 at 0,0,0"));
        assert_eq!(s.cast(v3(20.0, 2.0, 20.0), V3::X), None);
        assert_eq!(s.touch(v3(20.0, 2.0, 20.0), V3::Y), None);
        assert!(s.world.get().is_none(), "no ray crossed the box");
        assert!(s.cast(v3(0.0, 2.0, 20.0), -V3::Z).is_some());
        assert!(s.world.get().is_some());
        // A named part still stops rays anywhere on the whole object.
        let part = Solid::part(&s, vec![v3(10.0, 0.0, 0.0), v3(11.0, 1.0, 1.0)]);
        assert!(part.cast(v3(0.0, 2.0, 20.0), -V3::Z).is_some());
    }

    #[test]
    fn translated_copies_keep_the_exact_outline() {
        let g = made("for i 16\n  box .6,.4,.8 at i%4*2,floor(i/8)*1.5,floor(i/4)%2*2");
        let s = Solid::new(g.clone());
        let mut all = vec![];
        for (p, xf) in g.solids() {
            all.extend(p.shape.mesh.p.iter().map(|q| xf.point(*q)));
        }
        let brute = farthest_by_dir(&all);
        let fast = farthest_by_dir(s.outline());
        for k in 0..FARTHEST_DIRS {
            let way = |k: usize| {
                let (y, a) = (1.0 - 2.0 * (k as f32 + 0.5) / FARTHEST_DIRS as f32, k as f32 * 2.399_963);
                let r = (1.0 - y * y).sqrt();
                v3(r * a.cos(), y, r * a.sin())
            };
            let d = way(k);
            assert!((d.dot(brute[k].unwrap()) - d.dot(fast[k].unwrap())).abs() < 1e-4, "dir {k}");
        }
    }

    #[test]
    fn a_thing_rests_as_long_as_it_is_the_same_one_in_its_place() {
        let g = made("mug");
        let s = Solid::new(g.clone());
        assert!(s.rests(&Solid::new(g.clone())));
        assert!(!s.rests(&s.moved(&Xf::translate(V3::X * 1e-3))));
        assert!(!s.rests(&Solid::new(made("mug"))), "made anew it may be another one");
        let candle = Solid::new(made("candle"));
        assert!(!candle.rests(&candle), "flames flicker");
    }
}
