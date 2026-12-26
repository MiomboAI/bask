//! Shapes, their placement, and scene-level ray queries.

use crate::bvh::{Bvh8, Ray};
use crate::contact::{vertices, Vertex};
use crate::mesh::Mesh;
use em_base::simd::fetch;
use em_base::{par, Aabb, Fx8, Mx8, Xf, LANES, V3, V3x8};
use std::sync::Arc;

/// Eight triangles tested together. Unused lanes are degenerate and belong to
/// triangle `VACANT`.
#[derive(Clone)]
struct Tri8 {
    v0: V3x8,
    e1: V3x8,
    e2: V3x8,
    id: [u32; 8],
}

const VACANT: u32 = u32::MAX;

/// How much longer rays may take through a shape that has moved before it is
/// better built anew.
const PARTED: f32 = 2.0;

/// Change of `v0`, `e1` and `e2` of eight triangles over the shutter interval.
type Tri8Motion = [V3x8; 3];

/// An immutable mesh with its ray-tracing index. Built once, shared by every
/// instance and every frame that uses it.
pub struct Shape {
    pub mesh: Mesh,
    pub(crate) vertices: Vec<Vertex>,
    tris: Vec<Tri8>,
    /// Parallel to `tris` when the mesh deforms, otherwise empty.
    moves: Vec<Tri8Motion>,
    bvh: Bvh8,
    parts: Parts,
}

/// Boxes around the parts of a shape, by centre and half size, eight side by
/// side. When it is turned, these fit into a much smaller box than the one
/// around all of it does.
struct Parts(Vec<[V3x8; 2]>);

impl Parts {
    fn new(bvh: &Bvh8) -> Parts {
        // Grown by a hair, for the rounding that is to come.
        let half = |b: &Aabb| b.size() * 0.5 + (b.lo.map(f32::abs) + b.hi.map(f32::abs)) * 1e-6;
        let eight = |b: &[Aabb]| {
            let at = |l: usize| &b[l.min(b.len() - 1)];
            [V3x8::from_lanes(|l| at(l).center()), V3x8::from_lanes(|l| half(at(l)))]
        };
        Parts(bvh.parts().chunks(LANES).map(eight).collect())
    }

    /// The box around them where `xf` puts them.
    fn around(&self, xf: &Xf) -> Aabb {
        let axes = [xf.x, xf.y, xf.z];
        let (to, size) = (axes.map(V3x8::splat), axes.map(|v| V3x8::splat(v.map(f32::abs))));
        let sum = |by: &V3x8, axes: &[V3x8; 3]| axes[0] * by.x + axes[1] * by.y + axes[2] * by.z;
        let mut all = Aabb::EMPTY;
        for [c, half] in &self.0 {
            let (c, half) = (sum(c, &to) + V3x8::splat(xf.o), sum(half, &size));
            let (lo, hi) = ((c - half).to_lanes(), (c + half).to_lanes());
            lo.into_iter().chain(hi).for_each(|p| all.grow(p));
        }
        all
    }
}

/// `f` of every number below `n`, many at a time on each thread.
fn batched<T: Send + Clone>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    const BATCH: usize = 4096;
    par::map(n.div_ceil(BATCH), |k| (k * BATCH..((k + 1) * BATCH).min(n)).map(&f).collect::<Vec<_>>()).concat()
}

/// All of a triangle while the shutter is open.
fn around(mesh: &Mesh, t: usize) -> Aabb {
    let mut b = Aabb::EMPTY;
    mesh.corners(t, 0.0).into_iter().for_each(|p| b.grow(p));
    if !mesh.motion.is_empty() {
        mesh.corners(t, 1.0).into_iter().for_each(|p| b.grow(p));
    }
    b
}

/// Triangles `id` of a mesh side by side, and how they move.
fn packet(mesh: &Mesh, id: [u32; 8]) -> (Tri8, Option<Tri8Motion>) {
    // First corner and both edges of every triangle at one instant.
    let at = |s: f32| {
        let q = id.map(|t| {
            let [a, b, c] = if t == VACANT { [V3::ZERO; 3] } else { mesh.corners(t as usize, s) };
            [a, b - a, c - a]
        });
        [0, 1, 2].map(|k| V3x8::from_lanes(|i| q[i][k]))
    };
    let [v0, e1, e2] = at(0.0);
    let moves = (!mesh.motion.is_empty()).then(|| {
        let end = at(1.0);
        [end[0] - v0, end[1] - e1, end[2] - e2]
    });
    (Tri8 { v0, e1, e2, id }, moves)
}

impl Shape {
    pub fn new(mesh: Mesh) -> Shape {
        assert!(mesh.motion.is_empty() || mesh.motion.len() == mesh.p.len(), "one motion vector per vertex");
        let boxes = batched(mesh.tri.len(), |t| around(&mesh, t));
        let mut ids = Vec::with_capacity(boxes.len() / 4 + 1);
        let bvh = Bvh8::build(&boxes, 8, |leaf| {
            ids.push(std::array::from_fn(|i| leaf.get(i).copied().unwrap_or(VACANT)));
            ids.len() as u32 - 1
        });
        Shape::filled(mesh, ids, bvh)
    }

    /// The same triangles after their corners have moved: `mesh` may differ
    /// from this shape's in places, normals and motion, not in what joins
    /// what. Several times quicker than a new shape, unless neighbours have
    /// parted and it takes a new one.
    pub fn moved(&self, mesh: Mesh) -> Shape {
        assert!(mesh.is_built_like(&self.mesh), "a shape moves, but stays the same shape");
        let ids: Vec<[u32; 8]> = self.tris.iter().map(|t| t.id).collect();
        let leaf = |k: usize| ids[k].iter().filter(|&&t| t != VACANT).fold(Aabb::EMPTY, |b, &t| b.union(&around(&mesh, t as usize)));
        let boxes = batched(ids.len(), leaf);
        let bvh = self.bvh.refit(|k| boxes[k as usize]);
        if bvh.cost() > self.bvh.cost() * PARTED {
            return Shape::new(mesh);
        }
        Shape::filled(mesh, ids, bvh)
    }

    /// The same shape on its way to `end`, where it is when the shutter
    /// closes. `None` if it stays, or if `end` is another shape.
    pub fn towards(&self, end: &Mesh) -> Option<Shape> {
        let m = &self.mesh;
        if !m.motion.is_empty() || !m.is_built_like(end) || m.p == end.p {
            return None;
        }
        let motion = m.p.iter().zip(&end.p).map(|(a, b)| *b - *a).collect();
        Some(self.moved(Mesh { motion, ..m.clone() }))
    }

    fn filled(mesh: Mesh, ids: Vec<[u32; 8]>, bvh: Bvh8) -> Shape {
        let (tris, moves): (Vec<_>, Vec<_>) = batched(ids.len(), |k| packet(&mesh, ids[k])).into_iter().unzip();
        Shape { vertices: vertices(&mesh), mesh, tris, moves: moves.into_iter().flatten().collect(), parts: Parts::new(&bvh), bvh }
    }

    pub fn bounds(&self) -> Aabb {
        self.bvh.bounds
    }

    /// Packet `k` against a ray at shutter time `s`: `(hit, t, u, v)`.
    #[inline(always)]
    fn test(&self, k: u32, r: &Ray, s: f32) -> (Mx8, Fx8, Fx8, Fx8) {
        let t8 = &self.tris[k as usize];
        let (mut v0, mut e1, mut e2) = (t8.v0, t8.e1, t8.e2);
        if let Some(m) = self.moves.get(k as usize) {
            let s = Fx8::splat(s);
            (v0, e1, e2) = (v0.madd(m[0], s), e1.madd(m[1], s), e2.madd(m[2], s));
        }
        let (o, d) = (V3x8::splat(r.o), V3x8::splat(r.d));
        let p = d.cross(e2);
        let det = e1.dot(p);
        let inv = det.recip();
        let s = o - v0;
        let u = s.dot(p) * inv;
        let q = s.cross(e1);
        let v = d.dot(q) * inv;
        let t = e2.dot(q) * inv;
        // A hair of tolerance keeps shared edges closed.
        let lo = Fx8::splat(-1e-6);
        let m = lo.le(u) & lo.le(v) & (u + v).le(Fx8::splat(1.000_001))
            & Fx8::splat(r.tmin).lt(t)
            & t.lt(Fx8::splat(r.tmax))
            & Fx8::zero().lt(det.abs());
        (m, t, u, v)
    }

    /// Closest hit in object space at shutter time `s`: `(u, v, triangle)`,
    /// with the distance left in `ray.tmax`.
    #[inline]
    pub fn hit(&self, ray: &mut Ray, s: f32) -> Option<(f32, f32, u32)> {
        let mut best = None;
        self.bvh.walk(ray, |k| fetch(&self.tris[k as usize]), |k, r| {
            let (m, t, u, v) = self.test(k, r, s);
            let mut bits = m.bits();
            if bits != 0 {
                let t = t.to_array();
                while bits != 0 {
                    let i = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if t[i] < r.tmax {
                        r.tmax = t[i];
                        best = Some((u.lane(i), v.lane(i), self.tris[k as usize].id[i]));
                    }
                }
            }
        });
        best
    }

    #[inline]
    pub fn blocked(&self, ray: &Ray, s: f32) -> bool {
        self.bvh.any(ray, |k| fetch(&self.tris[k as usize]), |k| self.test(k, ray, s).0.any())
    }
}

/// How a thing moves while the shutter is open.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Motion {
    Still,
    /// It hardly turns, like a leaf in the wind: the way back from the world
    /// is blended instead of the way there. That is as good, and what rays ask
    /// for all the time.
    Sways,
    Turns,
}

/// A shape placed in the world, possibly moving during the shutter interval.
#[derive(Clone)]
pub struct Placed {
    pub shape: Arc<Shape>,
    /// Object-to-world at shutter open and close, and world-to-object.
    xf: [Xf; 2],
    inv: [Xf; 2],
    motion: Motion,
    /// Typical length of an object unit in the world.
    pub scale: f32,
    /// Shadow rays ignore this object.
    pub no_shadow: bool,
    /// All rays do, but for those that ask for it alone (`World::hit_item`).
    pub apart: bool,
}

/// Largest change of a unit vector, in the space of the thing, that is no turn.
const SWAY: f32 = 0.03;

impl Placed {
    pub fn new(shape: Arc<Shape>, open: Xf, close: Xf) -> Placed {
        let xf = [open, close];
        let inv = xf.map(|x| x.inverse());
        let motion = if open == close { Motion::Still } else if turn(&inv[0], &close) < SWAY { Motion::Sways } else { Motion::Turns };
        Placed { shape, xf, inv, motion, scale: open.mean_scale().max(1e-9), no_shadow: false, apart: false }
    }

    /// The same, throwing no shadow if `so`.
    pub fn shadowless(self, so: bool) -> Placed {
        Placed { no_shadow: so, ..self }
    }

    /// The same, out of the way of all rays if `so`.
    pub fn aside(self, so: bool) -> Placed {
        Placed { apart: so, ..self }
    }

    pub fn moves(&self) -> bool {
        self.motion != Motion::Still
    }

    /// Object-to-world at shutter time `s` in [0, 1].
    #[inline(always)]
    pub fn at(&self, s: f32) -> Xf {
        match self.motion {
            Motion::Still => self.xf[0],
            Motion::Sways => self.inv_at(s).inverse(),
            Motion::Turns => self.xf[0].lerp(&self.xf[1], s),
        }
    }
    #[inline(always)]
    pub fn inv_at(&self, s: f32) -> Xf {
        match self.motion {
            Motion::Still => self.inv[0],
            Motion::Sways => self.inv[0].lerp(&self.inv[1], s),
            Motion::Turns => self.at(s).inverse(),
        }
    }
    pub fn bounds(&self) -> Aabb {
        let ends = self.xf.map(|x| self.shape.parts.around(&x));
        let mut b = ends[0].union(&ends[1]);
        if self.motion == Motion::Sways {
            // On the way it strays from the straight line by the square of its
            // turn at most.
            let stray = turn(&self.inv[0], &self.xf[1]).powi(2) * b.size().len();
            b = Aabb::new(b.lo - V3::splat(stray), b.hi + V3::splat(stray));
        }
        b
    }
}

/// How far a thing turns or stretches from its place with the inverse `inv` to
/// `to`: the largest change of a coordinate of a unit vector.
fn turn(inv: &Xf, to: &Xf) -> f32 {
    let [x, y, z] = [(to.x, V3::X), (to.y, V3::Y), (to.z, V3::Z)].map(|(v, own)| (inv.vector(v) - own).map(f32::abs).max_comp());
    x.max(y).max(z)
}

#[derive(Copy, Clone, Debug)]
pub struct Hit {
    pub t: f32,
    pub u: f32,
    pub v: f32,
    pub tri: u32,
    /// Index into `World::items`, or `Hit::NONE`.
    pub item: u32,
}

impl Hit {
    pub const NONE: u32 = u32::MAX;
    pub const MISS: Hit = Hit { t: f32::INFINITY, u: 0.0, v: 0.0, tri: 0, item: Hit::NONE };
}

/// All placed shapes of one frame plus the top-level tree.
#[derive(Clone, Default)]
pub struct World {
    pub items: Vec<Placed>,
    top: Bvh8,
}

#[inline(always)]
fn to_local(r: &Ray, inv: &Xf) -> Ray {
    // The direction is not renormalised, so `t` means the same in both spaces.
    Ray { o: inv.point(r.o), d: inv.vector(r.d), ..*r }
}

impl World {
    pub fn new(items: Vec<Placed>) -> World {
        // What has no surface is nowhere, and has no bounds to sort it by.
        let there = |i: &Placed| !i.apart && !i.shape.mesh.tri.is_empty();
        let there: Vec<u32> = (0..items.len() as u32).filter(|&i| there(&items[i as usize])).collect();
        let boxes = batched(there.len(), |k| items[there[k] as usize].bounds());
        let top = Bvh8::build(&boxes, 1, |ids| there[ids[0] as usize]);
        World { items, top }
    }

    pub fn bounds(&self) -> Aabb {
        self.top.bounds
    }

    /// Closest hit at shutter time `s`.
    #[inline]
    pub fn hit(&self, ray: Ray, s: f32) -> Hit {
        let mut best = Hit::MISS;
        let mut ray = ray;
        self.top.walk(&mut ray, |i| fetch(&self.items[i as usize]), |i, r| {
            let it = &self.items[i as usize];
            let mut local = to_local(r, &it.inv_at(s));
            if let Some((u, v, tri)) = it.shape.hit(&mut local, s) {
                r.tmax = local.tmax;
                best = Hit { t: local.tmax, u, v, tri, item: i };
            }
        });
        best
    }

    /// Closest hit against one item only: inside closed media, and on things
    /// that stand apart.
    #[inline]
    pub fn hit_item(&self, ray: Ray, s: f32, item: u32) -> Hit {
        let it = &self.items[item as usize];
        let mut local = to_local(&ray, &it.inv_at(s));
        match it.shape.hit(&mut local, s) {
            Some((u, v, tri)) => Hit { t: local.tmax, u, v, tri, item },
            None => Hit::MISS,
        }
    }

    /// Is anything that casts shadows between `tmin` and `tmax`?
    #[inline]
    pub fn blocked(&self, ray: Ray, s: f32) -> bool {
        self.meets(ray, s, |i| !self.items[i as usize].no_shadow)
    }

    /// Is any of the items that count there?
    #[inline]
    pub fn meets(&self, ray: Ray, s: f32, counts: impl Fn(u32) -> bool) -> bool {
        self.top.any(&ray, |i| fetch(&self.items[i as usize]), |i| {
            let it = &self.items[i as usize];
            counts(i) && it.shape.blocked(&to_local(&ray, &it.inv_at(s)), s)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;
    use em_base::{hash::Rng, v3};

    fn brute(w: &World, r: Ray, s: f32) -> f32 {
        let mut best = f32::INFINITY;
        for it in &w.items {
            let l = to_local(&r, &it.inv_at(s));
            for t in 0..it.shape.mesh.tri.len() {
                let [a, b, c] = it.shape.mesh.corners(t, s);
                let (e1, e2) = (b - a, c - a);
                let p = l.d.cross(e2);
                let inv = 1.0 / e1.dot(p);
                let q = (l.o - a).cross(e1);
                let (u, v, t) = ((l.o - a).dot(p) * inv, l.d.dot(q) * inv, e2.dot(q) * inv);
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > r.tmin && t < best {
                    best = t;
                }
            }
        }
        best
    }

    /// One thing without a surface does not make all others vanish.
    #[test]
    fn nothing_at_all_harms_nobody() {
        let (ball, none) = (Arc::new(Shape::new(shapes::sphere(1.0, 12))), Arc::new(Shape::new(Mesh::default())));
        let sway = |k: f32| Xf { y: v3(k, 1.0, 0.0), ..Xf::ID };
        for ends in [0.0, 1e-3, 0.3].map(|k| [Xf::ID, sway(k)]) {
            let mut things: Vec<Placed> = (0..20).map(|_| Placed::new(none.clone(), ends[0], ends[1])).collect();
            things.push(Placed::new(ball.clone(), Xf::ID, Xf::ID));
            let w = World::new(things);
            assert_eq!(w.hit(Ray { o: v3(0.0, 0.0, 5.0), d: -V3::Z, tmin: 0.0, tmax: f32::INFINITY }, 0.3).item, 20);
            assert!((w.bounds().size().x - 2.0).abs() < 0.1, "{:?}", w.bounds());
        }
    }

    /// What sways a little and what turns fast both stay within their bounds,
    /// arrive where they should, and are where `at` and `inv_at` both say.
    #[test]
    fn moving_things_are_where_they_say() {
        let ball = Arc::new(Shape::new(shapes::sphere(1.0, 12)));
        let here = Xf::translate(v3(40.0, 5.0, -80.0)) * Xf::rotate(v3(0.3, 1.0, 0.2).norm(), 0.8) * Xf::scale(v3(3.0, 20.0, 5.0));
        let lean = |k: f32| Xf { y: v3(k, 1.0, 0.4 * k), ..Xf::ID };
        for (step, kind) in [(Xf::ID, Motion::Still), (lean(0.004), Motion::Sways), (Xf::rotate(V3::Z, 0.5), Motion::Turns)] {
            let there = here * step;
            let i = Placed::new(ball.clone(), here, there);
            assert_eq!(i.motion, kind);
            assert!([(0.0, here), (1.0, there)].iter().all(|(s, x)| (i.at(*s).point(V3::ONE) - x.point(V3::ONE)).len() < 1e-3));
            let b = i.bounds();
            for s in [0.0, 0.3, 0.5, 0.9] {
                for q in i.shape.mesh.p.iter().step_by(7) {
                    let p = i.at(s).point(*q);
                    assert!((i.inv_at(s).point(p) - *q).len() < 1e-4);
                    assert!((p.max(b.lo).min(b.hi) - p).len() < 1e-4, "{p:?} outside {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_shape_that_has_moved_is_as_good_as_new() {
        let old = shapes::sphere(1.0, 40);
        let mut now = old.clone();
        now.p.iter_mut().for_each(|p| *p = v3(p.x * 1.5 + 0.3 * (4.0 * p.y).sin(), p.y * 0.7, p.z + 0.2 * p.x * p.x));
        now.motion = now.p.iter().map(|p| v3(0.1 * p.y, 0.2, -0.1 * p.x)).collect();
        let (moved, new) = (Shape::new(old).moved(now.clone()), Shape::new(now));
        assert_eq!((moved.bounds().lo, moved.bounds().hi), (new.bounds().lo, new.bounds().hi));
        let mut rng = Rng::new(3);
        let mut hits = 0;
        for i in 0..2000 {
            let mut at = |r: f32| v3(rng.range(-r, r), rng.range(-r, r), rng.range(-r, r));
            let (o, to) = (at(4.0), at(1.2));
            let ray = Ray { o, d: (to - o).norm(), tmin: 0.0, tmax: f32::INFINITY };
            let s = (i % 5) as f32 * 0.25;
            let far = |shape: &Shape| {
                let mut r = ray;
                shape.hit(&mut r, s).map(|_| r.tmax)
            };
            let (a, b) = (far(&moved), far(&new));
            assert_eq!(a, b, "{ray:?}");
            assert_eq!(moved.blocked(&ray, s), new.blocked(&ray, s));
            hits += a.is_some() as u32;
        }
        assert!(hits > 500, "{hits}");
    }

    #[test]
    fn a_shape_goes_to_where_it_is_later() {
        let ball = shapes::sphere(1.0, 24);
        let mut later = ball.clone();
        later.p.iter_mut().for_each(|p| *p = v3(p.x * 1.2, p.y + 0.4, p.z));
        let shape = Shape::new(ball.clone());
        let on_its_way = shape.towards(&later).expect("it moves");
        for t in 0..later.tri.len() {
            let [a, b] = [on_its_way.mesh.corners(t, 1.0), later.corners(t, 0.0)];
            assert!((0..3).all(|k| (a[k] - b[k]).len() < 1e-6));
        }
        assert!(shape.towards(&ball).is_none() && shape.towards(&shapes::sphere(1.0, 25)).is_none());
    }

    #[test]
    fn a_shape_whose_parts_have_changed_places_is_as_quick_as_new() {
        let mut rng = Rng::new(5);
        let mut strewn = || {
            let mut all = Mesh::default();
            for _ in 0..800 {
                let mut bit = shapes::sphere(0.05, 6);
                bit.transform(&Xf::translate(v3(rng.range(-9.0, 9.0), rng.range(-9.0, 9.0), rng.range(-9.0, 9.0))));
                all.append(&bit);
            }
            all
        };
        let (old, now) = (Shape::new(strewn()), strewn());
        let (moved, new) = (old.moved(now.clone()).bvh.cost(), Shape::new(now).bvh.cost());
        assert!(moved < new * PARTED, "{moved}, new {new}");
    }

    #[test]
    fn tree_agrees_with_brute_force() {
        let mut rng = Rng::new(7);
        let ball = Arc::new(Shape::new(shapes::sphere(1.0, 24)));
        let cube = Arc::new(Shape::new(shapes::rounded_box(v3(2.0, 1.0, 1.5), 0.2, 3)));
        // A drop that stretches, swings and twists while the shutter is open.
        let mut drop = shapes::sphere(1.0, 24);
        drop.motion = drop.p.iter().map(|p| v3(p.y * 0.8 - p.z * 0.3, p.y.abs() - 0.5, p.x * p.y)).collect();
        let drop = Arc::new(Shape::new(drop));
        let items = (0..40)
            .map(|i| {
                let mut at = || v3(rng.range(-6.0, 6.0), rng.range(-6.0, 6.0), rng.range(-6.0, 6.0));
                let (a, b) = (at(), at());
                let r = Xf::rotate(v3(0.3, 0.9, 0.2).norm(), i as f32);
                let open = Xf::translate(a) * r;
                let close = if i % 3 == 0 { Xf::translate(a + b * 0.05) * r } else { open };
                Placed::new([&ball, &cube, &drop][i / 2 % 3].clone(), open, close)
            })
            .collect();
        let w = World::new(items);
        let mut hits = 0;
        for _ in 0..3000 {
            let o = v3(rng.range(-9.0, 9.0), rng.range(-9.0, 9.0), rng.range(-9.0, 9.0));
            let to = v3(rng.range(-5.0, 5.0), rng.range(-5.0, 5.0), rng.range(-5.0, 5.0));
            let d = (to - o).norm();
            let (r, s) = (Ray { o, d, tmin: 1e-4, tmax: f32::INFINITY }, rng.f());
            let (a, b) = (w.hit(r, s).t, brute(&w, r, s));
            assert!((a - b).abs() < 1e-3 || (a.is_infinite() && b.is_infinite()), "{a} vs {b}");
            assert_eq!(w.blocked(r, s), b.is_finite());
            hits += b.is_finite() as u32;
        }
        assert!(hits > 500);
    }

    /// A box holds its shape however it is turned and wherever it goes while
    /// the shutter is open, and with less room to spare than a turned box has.
    #[test]
    fn boxes_fit_turned_shapes() {
        let ball = Arc::new(Shape::new(shapes::sphere(10.0, 32)));
        let mut rng = Rng::new(5);
        for turn in [0.0, 0.02, 0.4] {
            let (mut fits, mut loose) = (0.0, 0.0);
            for _ in 0..20 {
                let axis = v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)).norm();
                let (far, a) = (v3(rng.range(-500.0, 500.0), 0.0, 40.0), rng.range(0.0, 6.0));
                let at = |a: f32| Xf::translate(far) * Xf::rotate(axis, a) * Xf::translate(v3(0.0, 10.0, 0.0));
                let placed = Placed::new(ball.clone(), at(a), at(a + turn));
                let (b, mut own) = (placed.bounds(), Aabb::EMPTY);
                for s in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let xf = placed.at(s);
                    ball.mesh.p.iter().for_each(|p| own.grow(xf.point(*p)));
                }
                assert_eq!((b.lo.min(own.lo), b.hi.max(own.hi)), (b.lo, b.hi), "turned by {turn}");
                fits += b.half_area() / own.half_area();
                loose += ball.bounds().transformed(&placed.at(0.0)).half_area() / own.half_area();
            }
            assert!(fits < 0.85 * loose, "turned by {turn}: {fits} against {loose}");
        }
    }
}
