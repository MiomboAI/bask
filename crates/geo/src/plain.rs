//! A world for whoever has only a few questions.
//!
//! A few thousand rays have come back before the trees that a picture needs are
//! ready. Here the triangles of a mesh stay in the order in which they were made, and
//! find their corners in the mesh itself: such a tree costs next to nothing, neither
//! time nor memory, and a ray takes a little longer in it.
//!
//! Rays are tested against triangles just as in a `World`, so that every distance is the
//! same to the last bit. Which of several triangles comes first where they meet is
//! another matter: they are as far away but for rounding, and then it counts which of them
//! a tree comes by, and when. Whoever builds upon a hit asks for `PlainWorld::same`, or for
//! `PlainWorld::far` if it is only about the distance.
//!
//! Both look at everything that a ray meets on all of its way, for that is all that a
//! `World` can come by. It surely comes by the first of it if the ray goes through the box
//! around that triangle alone, since all the boxes above that are larger. The few rays that
//! run along the side of such a box, or that meet two things at the very same distance, are
//! left to a `World`.
//!
//! A film that divides by nothing puts things where there is no place, or endlessly far away.
//! A `World` loses others over that, and nobody can tell which: it is asked itself.

use crate::bvh::{Bvh8, Ray, Rays};
use crate::mesh::Mesh;
use crate::world::{meet, to_local, Hit, Parts, Placed, Shape, World};
use em_base::simd::columns3;
use em_base::{Aabb, Fx8, Mx8, Xf, Xf8, LANES, V3, V3x8};
use std::array::from_fn;
use std::sync::{Arc, OnceLock};

/// By this part of all lengths that go into it rounding may move a ray, or the side of
/// a box, with some to spare.
const HAIR: f32 = 2e-6;

/// Eight triangles in a row whose box is so many times as large as their own do not
/// belong together.
const LOOSE: f32 = 20.0;

/// Where coordinates are as large as that, areas are no longer numbers. Trees go by them.
const BEYOND: f32 = 1e15;

/// The largest coordinate.
fn reach(p: V3) -> f32 {
    p.map(f32::abs).max_comp()
}

/// Whether a point is anywhere at all, and not beyond all bounds.
fn is_somewhere(p: V3) -> bool {
    p.x.abs() < BEYOND && p.y.abs() < BEYOND && p.z.abs() < BEYOND
}

/// The most by which a map stretches any length.
fn stretch(m: &Xf) -> f32 {
    (m.x.len2() + m.y.len2() + m.z.len2()).sqrt()
}

/// A box with room for what rounding does to a ray that comes from the origin.
fn roomy(b: Aabb) -> Aabb {
    let hair = V3::splat(HAIR * reach(b.lo).max(reach(b.hi)));
    Aabb::new(b.lo - hair, b.hi + hair)
}

/// A tree over the triangles of a mesh as they come.
pub(crate) struct Plain {
    tree: Bvh8,
    parts: Parts,
    /// So many triangles in a row make a leaf.
    full: usize,
    /// Whether all corners are somewhere.
    whole: bool,
}

/// The triangles from number `first` on, up to `full` of them: which lanes have one, and
/// their corners.
#[inline(always)]
fn leaf(mesh: &Mesh, first: usize, full: usize) -> (Mx8, [V3x8; 3]) {
    let n = full.min(mesh.tri.len() - first);
    let corners = match mesh.tri[first..].first_chunk() {
        Some(eight) if n == LANES => columns3(eight),
        // The last one stands in for those that are missing.
        _ => columns3(&from_fn(|l| mesh.tri[first + l.min(n - 1)])),
    };
    (Mx8::first(n), corners.map(|c| V3x8::load_at(&mesh.p, &c.to_array().map(|i| i as u32))))
}

/// The lower and upper corners of the boxes around them.
#[inline(always)]
fn boxes([a, b, c]: [V3x8; 3]) -> [V3x8; 2] {
    [a.min(b).min(c), a.max(b).max(c)]
}

/// One box around eight.
#[inline(always)]
fn around([lo, hi]: [V3x8; 2]) -> Aabb {
    Aabb::new(V3::new(lo.x.least(), lo.y.least(), lo.z.least()), V3::new(hi.x.most(), hi.y.most(), hi.z.most()))
}

impl Plain {
    pub fn new(mesh: &Mesh) -> Plain {
        let rows = mesh.tri.len().div_ceil(LANES);
        let row = |k: usize| boxes(leaf(mesh, k * LANES, LANES).1);
        let whole = |k: usize| {
            let [lo, hi] = row(k);
            let d = hi - lo;
            let own = (d.x * d.y + d.y * d.z + d.z * d.x).sum() / LANES as f32;
            let all = around([lo, hi]);
            (roomy(all), all.half_area() > LOOSE * own)
        };
        let (mut all, loose): (Vec<Aabb>, Vec<bool>) = (0..rows).map(whole).unzip();
        // Whoever makes a mesh mostly puts one triangle next to the other. The blades of a
        // meadow and land that was refined here and there are all over the place.
        let full = if loose.iter().filter(|l| **l).count() * 2 > rows { 1 } else { LANES };
        if full == 1 {
            let each = |k: usize| {
                let [lo, hi] = row(k).map(|v| v.to_lanes());
                (0..LANES.min(mesh.tri.len() - k * LANES)).map(move |l| roomy(Aabb::new(lo[l], hi[l])))
            };
            all = (0..rows).flat_map(each).collect();
        }
        let tree = Bvh8::by_place(&all);
        Plain { parts: Parts::new(&tree), tree, full, whole: mesh.p.iter().all(|p| is_somewhere(*p)) }
    }

    /// `found(t, u, v, triangle)` for whatever a ray meets on its way. It returns up to
    /// where the ray still matters.
    fn meet(&self, mesh: &Mesh, ray: &mut Ray, mut found: impl FnMut(f32, f32, f32, u32) -> f32) {
        self.tree.walk_wide(ray, HAIR * reach(ray.o), |k, r| {
            let first = k as usize * self.full;
            let (there, [a, b, c]) = leaf(mesh, first, self.full);
            let (m, t, u, v) = meet([a, b - a, c - a], r);
            for l in (m & there).each() {
                r.tmax = found(t.lane(l), u.lane(l), v.lane(l), (first + l) as u32);
            }
        });
    }

    /// What each ray of a bundle meets first: `found(lane, u, v, triangle)` for every hit
    /// that is nearer than all before it. How far it is comes to be in `rays.tmax`.
    fn meet_together(&self, mesh: &Mesh, rays: &mut Rays, waist: f32, mut found: impl FnMut(usize, f32, f32, u32)) {
        let mut each = rays.each();
        let mut test = |k: u32, lanes: Mx8, each: &mut [Ray; LANES]| {
            let first = k as usize * self.full;
            let (there, [a, b, c]) = leaf(mesh, first, self.full);
            let these = [a, b - a, c - a];
            for l in lanes.each() {
                let (m, t, u, v) = meet(these, &each[l]);
                for i in (m & there).each() {
                    if t.lane(i) < each[l].tmax {
                        each[l].tmax = t.lane(i);
                        found(l, u.lane(i), v.lane(i), (first + i) as u32);
                    }
                }
            }
        };
        let far = |each: &[Ray; LANES]| Fx8::from_array(from_fn(|l| each[l].tmax));
        let together = self.tree.walk_together(rays, waist, |_| (), |k, lanes, rays| {
            test(k, lanes, &mut each);
            rays.tmax = far(&each);
        });
        if together.is_none() {
            for l in rays.lanes().each() {
                let mut ray = each[l];
                self.tree.walk(&mut ray, |_| (), |k, r| {
                    test(k, Mx8::from_bits(1 << l), &mut each);
                    r.tmax = each[l].tmax;
                });
            }
            rays.tmax = far(&each);
        }
    }
}

/// A shape in its place, and the way back from there.
struct Item {
    shape: Arc<Shape>,
    xf: Xf,
    inv: Xf,
    /// How far off rounding may put anything of it.
    hair: f32,
    /// The box around it, once somebody wanted to be sure of a hit.
    bounds: OnceLock<Aabb>,
    /// The world that has nothing else in it, once there was a doubt.
    alone: OnceLock<World>,
}

impl Item {
    fn new(shape: Arc<Shape>, xf: Xf) -> Item {
        let own = shape.bounds();
        let hair = HAIR * (reach(xf.o) + stretch(&xf) * reach(own.lo).max(reach(own.hi)));
        Item { shape, inv: xf.inverse(), xf, hair, bounds: OnceLock::new(), alone: OnceLock::new() }
    }

    fn placed(&self) -> Placed {
        Placed::new(self.shape.clone(), self.xf, self.xf)
    }

    /// Whether all of it is somewhere. What has no surface upsets nobody.
    fn is_there(&self) -> bool {
        // A hair is a part of the largest coordinate that anything of it may have.
        self.shape.mesh.tri.is_empty() || self.shape.plain().whole && is_somewhere(self.xf.o) && self.hair < HAIR * BEYOND
    }

    /// `found` for whatever a ray meets in it, which is item number `item`. It returns up to
    /// where the ray still matters.
    fn meet(&self, ray: &Ray, item: u32, mut found: impl FnMut(Hit) -> f32) {
        let found = |t, u, v, tri| found(Hit { t, u, v, tri, item, steps: 0.0 });
        self.shape.plain().meet(&self.shape.mesh, &mut to_local(ray, &self.inv), found);
    }

    /// Whether a ray that ends at `end` comes by it in any `World`.
    fn is_met(&self, ray: &Ray, end: f32) -> bool {
        // No larger than it has to be: other boxes around it have all of this one in them.
        let bounds = self.bounds.get_or_init(|| {
            let (mesh, xf) = (&self.shape.mesh, Xf8::splat(&self.xf));
            let row = |k: usize| around(boxes(leaf(mesh, k, LANES).1.map(|c| xf.point(c))));
            (0..mesh.tri.len()).step_by(LANES).map(row).fold(Aabb::EMPTY, |all, b| all.union(&b))
        });
        Ray { tmax: end, ..*ray }.surely_crosses(bounds, self.hair + HAIR * reach(ray.o))
    }

    /// Whether the full tree in it leads a ray that ends at `end` to one of the triangles.
    fn leads_to(&self, ray: &Ray, tri: u32, end: f32) -> bool {
        let mut own = Aabb::EMPTY;
        self.shape.mesh.corners(tri as usize, 0.0).into_iter().for_each(|p| own.grow(p));
        Ray { tmax: end, ..to_local(ray, &self.inv) }.crosses(&own)
    }
}

/// Shapes in their places as they are when the shutter opens.
#[derive(Default)]
pub struct PlainWorld {
    items: Vec<Item>,
    tree: Bvh8,
    /// Whether something in it is nowhere.
    strange: bool,
    /// The same with all that belongs to it, once there was a doubt.
    world: OnceLock<World>,
}

impl PlainWorld {
    /// Of shapes, each with where it is put.
    pub fn new(placed: impl Iterator<Item = (Arc<Shape>, Xf)>) -> PlainWorld {
        let around = |i: &Item| {
            // What has no surface is nowhere.
            let b = if i.shape.mesh.tri.is_empty() { return Aabb::EMPTY } else { i.shape.plain().parts.around(&i.xf) };
            // What is in it has been turned and moved, and so are rays on their way into it.
            let hair = V3::splat(i.hair);
            roomy(Aabb::new(b.lo - hair, b.hi + hair))
        };
        let items: Vec<Item> = placed.map(|(shape, xf)| Item::new(shape, xf)).collect();
        if !items.iter().all(Item::is_there) {
            return PlainWorld { items, strange: true, ..PlainWorld::default() };
        }
        PlainWorld { tree: Bvh8::by_place(&items.iter().map(around).collect::<Vec<_>>()), items, ..PlainWorld::default() }
    }

    fn world(&self) -> &World {
        self.world.get_or_init(|| World::new(self.items.iter().map(Item::placed).collect()))
    }

    /// Closest hit, or any of several that are as close.
    pub fn hit(&self, mut ray: Ray) -> Hit {
        if self.strange {
            return self.world().hit(ray, 0.0);
        }
        let mut first = Hit { t: ray.tmax, ..Hit::MISS };
        self.tree.walk(&mut ray, |_| (), |k, r| {
            self.items[k as usize].meet(r, k, |hit| {
                if hit.t < first.t {
                    first = hit;
                }
                first.t
            });
            r.tmax = first.t;
        });
        if first.item == Hit::NONE { Hit::MISS } else { first }
    }

    /// The very hit that a `World` finds, for whoever builds upon it.
    pub fn same(&self, ray: Ray) -> Hit {
        self.settled(ray, false)
    }

    /// How far a ray gets in a `World` before it meets anything, to the last bit.
    pub fn far(&self, ray: Ray) -> f32 {
        self.settled(ray, true).t
    }

    /// What a `World` finds, or `any`thing that is as far away.
    fn settled(&self, ray: Ray, any: bool) -> Hit {
        if self.strange {
            return self.world().hit(ray, 0.0);
        }
        let (mut all, mut way) = (vec![], ray);
        self.tree.walk_wide(&mut way, HAIR * reach(ray.o), |k, r| {
            self.items[k as usize].meet(r, k, |hit| {
                all.push(hit);
                ray.tmax
            });
        });
        let Some(first) = all.iter().copied().min_by(|a, b| a.t.total_cmp(&b.t)) else { return Hit::MISS };
        let least = |of: &dyn Fn(&Hit) -> bool| all.iter().filter(|h| of(h)).map(|h| h.t).fold(ray.tmax, f32::min);
        // How far the ray gets at least before a `World` looks into the thing that comes first,
        // and before it has come by what comes first in there.
        let (other, next) = (least(&|h| h.item != first.item), least(&|h| h.t > first.t));
        let item = &self.items[first.item as usize];
        if first.t < other && item.is_met(&ray, other) {
            let as_near = || all.iter().filter(|h| h.t == first.t);
            if (any || as_near().count() == 1) && as_near().any(|h| item.leads_to(&ray, h.tri, next)) {
                return first;
            }
            // As long as nothing else is in the way it does not matter what else there is.
            if other == ray.tmax {
                let hit = item.alone.get_or_init(|| World::new(vec![item.placed()])).hit(ray, 0.0);
                return if hit.item == Hit::NONE { hit } else { Hit { item: first.item, ..hit } };
            }
        }
        self.world().hit(ray, 0.0)
    }

    /// The same for rays that run side by side.
    pub fn hit_together(&self, rays: Rays) -> [Hit; LANES] {
        let one_by_one = |lanes: Mx8| {
            let each = rays.each();
            from_fn(|l| if lanes.has(l) { self.hit(each[l]) } else { Hit::MISS })
        };
        if self.strange {
            return one_by_one(rays.lanes());
        }
        let mut best = [Hit::MISS; LANES];
        let lanes = rays.meet(&self.tree.bounds);
        // Most of them pass by the whole of it.
        if !lanes.any() {
            return best;
        }
        let all = rays.only(lanes);
        let mut rays = all;
        // Distances are the same in the space of a shape.
        let waist = all.waist();
        let mut meet = |k: u32, lanes: Mx8, rays: &mut Rays| {
            let Item { shape, inv, .. } = &self.items[k as usize];
            let inv = Xf8::splat(inv);
            let mut local = Rays { o: inv.point(rays.o), d: inv.vector(rays.d), ..rays.only(lanes) };
            shape.plain().meet_together(&shape.mesh, &mut local, waist, |l, u, v, tri| best[l] = Hit { u, v, tri, item: k, ..best[l] });
            rays.tmax = lanes.select(local.tmax, rays.tmax);
        };
        // Most things are of one piece.
        if self.items.len() == 1 {
            meet(0, lanes, &mut rays);
        } else if self.tree.walk_together(&mut rays, waist, |_| (), meet).is_none() {
            return one_by_one(lanes);
        }
        let t = rays.tmax.to_array();
        from_fn(|l| Hit { t: if best[l].item == Hit::NONE { f32::INFINITY } else { t[l] }, ..best[l] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;
    use em_base::{hash::Rng, v3};

    /// Round and square things on a floor, some turned and stretched, two that touch and
    /// two of which one goes through the other.
    fn things() -> Vec<(Arc<Shape>, Xf)> {
        let [ball, cube, cup] = [shapes::sphere(1.0, 24), shapes::rounded_box(V3::splat(2.0), 0.0, 1), shapes::lathe(&[(0.0, 0.0), (1.0, 0.0), (1.2, 2.0)], 32)].map(|m| Arc::new(Shape::new(m)));
        let turned = Xf::translate(v3(4.0, 1.5, -3.0)) * Xf::rotate(v3(1.0, 2.0, 0.5).norm(), 0.7) * Xf::scale(v3(1.0, 2.0, 0.5));
        let at = |x: f32, y: f32, z: f32| Xf::translate(v3(x, y, z));
        vec![
            (Arc::new(Shape::new(shapes::plane(20.0, 20.0))), Xf::ID),
            (Arc::new(Shape::new(Mesh::default())), Xf::ID),
            (ball.clone(), at(0.0, 1.0, 0.0)),
            (cube.clone(), at(2.0, 0.0, 0.0)),
            (cube, turned),
            (cup, at(-3.0, 0.0, 1.0)),
            (ball, at(4.5, 1.0, -3.0)),
        ]
    }

    fn ray(from: V3, to: V3) -> Ray {
        Ray { o: from, d: (to - from).norm(), tmin: 0.0, tmax: f32::INFINITY }
    }

    /// Rays from all around to places among the things.
    fn some(count: usize) -> Vec<Ray> {
        let mut rng = Rng::new(7);
        let mut any = |by: f32| v3(rng.range(-by, by), rng.range(0.0, by), rng.range(-by, by));
        (0..count).map(|k| ray(any(if k % 4 == 0 { 3000.0 } else { 12.0 }), any(4.0))).collect()
    }

    /// Rays that meet several triangles at once: along the axes, where the pole of a ball and
    /// the middle of a square are, and to the corners and edges of everything.
    fn awkward(things: &[(Arc<Shape>, Xf)]) -> Vec<Ray> {
        let mut all = vec![];
        for (shape, xf) in things {
            let c = xf.point(shape.bounds().center());
            all.extend([V3::X, V3::Y, V3::Z].into_iter().flat_map(|d| [ray(c + d * 9.0, c), ray(c - d * 9.0, c)]));
            for t in (0..shape.mesh.tri.len()).step_by(3) {
                let [a, b, _] = shape.mesh.corners(t, 0.0).map(|p| xf.point(p));
                all.extend([ray(v3(1.0, 9.0, 7.0), a), ray(v3(-8.0, 5.0, 2.0), (a + b) * 0.5), ray(a + V3::Y * 5.0, a)]);
            }
        }
        all
    }

    fn worldly(things: &[(Arc<Shape>, Xf)]) -> World {
        World::new(things.iter().map(|(shape, xf)| Placed::new(shape.clone(), *xf, *xf)).collect())
    }

    fn bits(h: &Hit) -> [u32; 5] {
        [h.t.to_bits(), h.u.to_bits(), h.v.to_bits(), h.tri, h.item]
    }

    #[test]
    fn finds_the_very_hit_of_a_world() {
        let things = things();
        let (plain, world) = (PlainWorld::new(things.iter().cloned()), worldly(&things));
        let same = |r: &Ray| {
            let hit = world.hit(*r, 0.0);
            assert_eq!((bits(&plain.same(*r)), plain.far(*r).to_bits()), (bits(&hit), hit.t.to_bits()), "{r:?}");
            hit
        };
        assert!(some(3000).iter().filter(|r| same(r).item != Hit::NONE).count() > 1500);
        let awkward = awkward(&things);
        let other = awkward.iter().filter(|r| bits(&same(r)) != bits(&plain.hit(**r))).count();
        assert!(other > 20, "these are the rays for which it takes care: {other} of {}", awkward.len());
    }

    /// Where there is no doubt no other tree is made.
    #[test]
    fn makes_a_world_only_where_there_is_a_doubt() {
        let worlds = |w: &PlainWorld| (w.items.iter().filter(|i| i.alone.get().is_some()).count(), w.world.get().is_some());
        let down = |x: f32, z: f32| ray(v3(x, 9.0, z), v3(x, 0.0, z));
        let all = PlainWorld::new(things().into_iter());
        for (x, z) in [(0.1, 0.2), (-4.1, 1.07), (7.0, -7.1), (30.0, 0.0)] {
            all.same(down(x, z));
        }
        assert_eq!(worlds(&all), (0, false));
        // In the middle of a floor its two halves meet, and both are as far away.
        let floor = PlainWorld::new(things().into_iter().take(1));
        assert_eq!(floor.far(down(0.0, 0.0)), 9.0);
        assert_eq!(worlds(&floor), (0, false));
        floor.same(down(0.0, 0.0));
        assert_eq!(worlds(&floor), (1, false));
        // At the pole of a ball many triangles meet. The floor behind it might be found before.
        all.same(down(0.0, 0.0));
        assert_eq!(worlds(&all), (0, true));
    }

    /// A world that loses a thing over another that is nowhere is still what a picture shows.
    #[test]
    fn it_loses_what_a_world_loses() {
        let torn = |lost: V3| {
            let mut m = shapes::sphere(1.0, 24);
            for t in (0..m.tri.len()).step_by(5) {
                m.tri[t][t % 3] = m.push(lost, V3::Y, [0.0; 2]);
            }
            m
        };
        let (ball, middle) = (shapes::sphere(1.0, 24), v3(0.5, 1.0, -4.0));
        let strange = [
            (torn(v3(0.2, f32::NAN, 0.4)), middle),
            (torn(v3(f32::INFINITY, 0.1, 0.0)), middle),
            (ball.clone(), v3(0.0, f32::NAN, 0.0)),
            (ball.clone(), v3(f32::INFINITY, 0.0, 0.0)),
            (ball, v3(1e25, -1e25, 0.0)),
        ];
        let (mut lost, few) = (0, PlainWorld::new(things().into_iter().take(3)));
        for (mesh, at) in strange {
            let mut things = things();
            things.insert(3, (Arc::new(Shape::new(mesh)), Xf::translate(at)));
            let (plain, world) = (PlainWorld::new(things.iter().cloned()), worldly(&things));
            for eight in some(400).chunks_exact(LANES) {
                let [o, d] = [V3x8::from_lanes(|l| eight[l].o), V3x8::from_lanes(|l| eight[l].d)];
                let together = plain.hit_together(Rays { o, d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) });
                for (r, one) in eight.iter().zip(&together) {
                    let hit = world.hit(*r, 0.0);
                    assert_eq!([&plain.same(*r), &plain.hit(*r), one].map(bits), [bits(&hit); 3], "{at:?}: {r:?}");
                    assert_eq!(plain.far(*r).to_bits(), hit.t.to_bits(), "{at:?}: {r:?}");
                    lost += (hit.t > few.hit(*r).t) as u32;
                }
            }
        }
        assert!(lost > 0, "it takes these to upset it");
    }

    /// Together or one by one, a hit is as far away as in a world.
    #[test]
    fn everything_is_as_far_away_as_in_a_world() {
        let things = things();
        let (plain, world) = (PlainWorld::new(things.iter().cloned()), worldly(&things));
        // A bundle from one place, and bundles from everywhere.
        let mut rays: Vec<Ray> = (0..64).map(|k| ray(v3(0.1, 3.0, 14.0), v3((k % 8) as f32 - 4.1, (k / 8) as f32 * 0.43, 0.0))).collect();
        rays.extend(some(800));
        for eight in rays.chunks_exact(LANES) {
            let of = |f: &dyn Fn(&Ray) -> V3| V3x8::from_lanes(|l| f(&eight[l]));
            let there = Mx8::from_bits(0b1101_1111);
            let together = plain.hit_together(Rays { o: of(&|r| r.o), d: of(&|r| r.d), tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) }.only(there));
            for (l, r) in eight.iter().enumerate() {
                let far = world.hit(*r, 0.0).t;
                assert_eq!([plain.hit(*r).t, together[l].t], [far, if there.has(l) { far } else { f32::INFINITY }], "{r:?}");
                assert_eq!(together[l].item == Hit::NONE, together[l].t == f32::INFINITY);
            }
        }
        // Where several triangles meet it is as far but for rounding, which also has the say
        // where a ray only just touches the side of a thing.
        let awkward = awkward(&things);
        let other = awkward.iter().filter(|r| (plain.hit(**r).t - world.hit(**r, 0.0).t).abs() > 1e-6 * reach(r.o)).count();
        assert!(other * 50 < awkward.len(), "{other} of {}", awkward.len());
    }

    /// Eight triangles that have nothing to do with each other would make a leaf that every ray
    /// has to look into.
    #[test]
    fn triangles_all_over_the_place_hang_by_themselves() {
        let tidy = shapes::sphere(1.0, 32);
        let mut strewn = tidy.clone();
        let count = strewn.tri.len();
        strewn.tri = (0..count).map(|k| tidy.tri[k * 7919 % count]).collect();
        assert_eq!([&tidy, &strewn].map(|m| Plain::new(m).full), [LANES, 1]);
        let [a, b] = [tidy, strewn].map(|m| PlainWorld::new(std::iter::once((Arc::new(Shape::new(m)), Xf::ID))));
        let mut hits = 0;
        for r in some(400) {
            let (a, b) = (a.hit(r), b.hit(r));
            assert_eq!(a.t, b.t);
            hits += (a.item != Hit::NONE) as u32;
        }
        assert!(hits > 20, "{hits}");
    }
}
