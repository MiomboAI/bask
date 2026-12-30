//! A world for whoever has only a few questions.
//!
//! A few thousand rays have come back before the trees that a picture needs are
//! ready. Here the triangles of a mesh stay in the order in which they were made, and
//! find their corners in the mesh itself: such a tree costs next to nothing, neither
//! time nor memory, but a ray takes longer in it. Once so many have been sent that a `World`
//! would have been ready in the same time, all others go into one: nobody knows beforehand how
//! many there will be, and like this they never take much longer than they would have there.
//!
//! Rays are tested against triangles just as in a `World`, so that every distance is the
//! same to the last bit. Which of several triangles comes first where they meet is
//! another matter: they are as far away but for rounding, and then it counts which of them
//! a tree comes by, and when. Whether a thing is said to be of oak or of glass hangs on it
//! where one is let into the other, and whether a ray goes in or out where one stands on the
//! other. So wherever something else is as near, `PlainWorld::same` has the last word: it
//! gives the very hit that a `World` finds.
//!
//! For that it looks at everything that a ray meets on all of its way, for that is all that
//! a `World` can come by. It surely comes by the first of it if the ray goes through the box
//! around that triangle alone, since all the boxes above that are larger. Some rays run
//! along the side of such a box, or meet two things at the very same distance, as they do
//! where a glass stands on a table. They are sent once more, into the full trees of the few things
//! that are as near if these tell enough, and else into a `World` of all.
//!
//! One case is left out. Where a ray runs in the very plane of a triangle, or a triangle has no
//! area, rounding may say that they meet though they do not, and a `World` may happen to look there.
//!
//! A film that divides by nothing puts things where there is no place, or endlessly far away.
//! A `World` loses others over that, and nobody can tell which: it is asked itself.

use crate::bvh::{Bvh8, Ray, Rays};
use crate::mesh::Mesh;
use crate::world::{meet, to_local, Hit, Parts, Placed, Shape, World};
use em_base::simd::columns3;
use em_base::{Aabb, Fx8, Mx8, Xf, Xf8, LANES, V3, V3x8};
use std::array::from_fn;
use std::cell::{Cell, OnceCell};
use std::collections::HashSet;
use std::sync::Arc;

/// While a `World` is made rays could take about so many steps here for each triangle and each
/// thing in it.
const STEPS: usize = 3;

/// By this part of all lengths that go into it rounding may move a ray, or the side of
/// a box, with some to spare.
const HAIR: f32 = 2e-6;

/// Eight triangles in a row whose box is so many times as large as their own do not
/// belong together.
const LOOSE: f32 = 20.0;

/// Where coordinates are as large as that, areas are no longer numbers. Trees go by them.
const BEYOND: f32 = 1e15;

/// Trees let a ray that runs straight along an axis drift off it, by a millionth of a millionth
/// of its way. In the space of a thing that is stretched so many times that is not much less than
/// a hair.
const FAR_TOO_LARGE: f32 = 1e5;

/// What is no farther away than so many times as far as another counts as near to it.
const CLOSE: f32 = 1.0001;

/// The largest coordinate.
fn reach(p: V3) -> f32 {
    p.map(f32::abs).max_comp()
}

/// How far off rounding may put a ray that starts at `o`: boxes have room for what is in
/// them, but not for one that comes from much farther away.
fn astray(o: V3) -> f32 {
    HAIR * reach(o)
}

/// The most of that for eight.
#[inline(always)]
fn astray_together(o: V3x8) -> f32 {
    let o = o.abs();
    HAIR * o.x.max(o.y).max(o.z).most()
}

/// Whether a point is anywhere at all, and not beyond all bounds.
fn is_somewhere(p: V3) -> bool {
    p.x.abs() < BEYOND && p.y.abs() < BEYOND && p.z.abs() < BEYOND
}

/// The most by which a map stretches any length.
fn stretch(m: &Xf) -> f32 {
    (m.x.len2() + m.y.len2() + m.z.len2()).sqrt()
}

fn larger(b: Aabb, hair: f32) -> Aabb {
    Aabb::new(b.lo - V3::splat(hair), b.hi + V3::splat(hair))
}

/// A box with room for what rounding does to a ray that comes from the origin.
fn roomy(b: Aabb) -> Aabb {
    larger(b, HAIR * reach(b.lo).max(reach(b.hi)))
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

/// The corners of eight triangles side by side.
#[inline(always)]
fn corners(mesh: &Mesh, eight: &[[u32; 3]; LANES]) -> [V3x8; 3] {
    columns3(eight).map(|c| V3x8::load_at(&mesh.p, &c.to_array().map(|i| i as u32)))
}

/// The triangles from number `first` on, up to `full` of them: which lanes have one, and
/// their corners.
#[inline(always)]
fn leaf(mesh: &Mesh, first: usize, full: usize) -> (Mx8, [V3x8; 3]) {
    let n = full.min(mesh.tri.len() - first);
    let corners = match mesh.tri[first..].first_chunk() {
        Some(eight) if n == LANES => corners(mesh, eight),
        // The last one stands in for those that are missing.
        _ => corners(mesh, &from_fn(|l| mesh.tri[first + l.min(n - 1)])),
    };
    (Mx8::first(n), corners)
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
    /// where the ray still matters. Tells how many steps it took.
    pub fn meet(&self, mesh: &Mesh, ray: &mut Ray, mut found: impl FnMut(f32, f32, f32, u32) -> f32) -> u32 {
        self.tree.walk_wide(ray, astray(ray.o), |k, r| {
            let first = k as usize * self.full;
            let (there, [a, b, c]) = leaf(mesh, first, self.full);
            let (m, t, u, v) = meet([a, b - a, c - a], r);
            for l in (m & there).each() {
                r.tmax = found(t.lane(l), u.lane(l), v.lane(l), (first + l) as u32);
            }
        })
    }

    /// The same for a bundle: `found(lane, t, u, v, triangle)`. Up to where each ray still
    /// matters comes to be in `rays.tmax`.
    fn meet_together(&self, mesh: &Mesh, rays: &mut Rays, waist: f32, mut found: impl FnMut(usize, f32, f32, f32, u32) -> f32) {
        let mut each = rays.each();
        let mut test = |k: u32, lanes: Mx8, each: &mut [Ray; LANES]| {
            let first = k as usize * self.full;
            let (there, [a, b, c]) = leaf(mesh, first, self.full);
            let these = [a, b - a, c - a];
            for l in lanes.each() {
                let (m, t, u, v) = meet(these, &each[l]);
                for i in (m & there).each() {
                    each[l].tmax = found(l, t.lane(i), u.lane(i), v.lane(i), (first + i) as u32);
                }
            }
        };
        let far = |each: &[Ray; LANES]| Fx8::from_array(from_fn(|l| each[l].tmax));
        let hair = astray_together(rays.o);
        let together = self.tree.walk_together_wide(rays, waist, hair, |k, lanes, rays| {
            test(k, lanes, &mut each);
            rays.tmax = far(&each);
        });
        if together.is_none() {
            for l in rays.lanes().each() {
                let mut ray = each[l];
                self.tree.walk_wide(&mut ray, hair, |k, r| {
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
    /// How far off along each axis rounding may put anything of it.
    hair: V3,
    /// The boxes around some of it and around all of it, once somebody wanted to be sure of
    /// a hit.
    bounds: [OnceCell<Aabb>; 2],
    /// The world that has nothing else in it, once there was a doubt.
    world: OnceCell<World>,
}

impl Item {
    fn new(shape: Arc<Shape>, xf: Xf) -> Item {
        let own = shape.bounds();
        let own = own.lo.map(f32::abs).max(own.hi.map(f32::abs));
        let [x, y, z, o] = [xf.x, xf.y, xf.z, xf.o].map(|v| v.map(f32::abs));
        let hair = (x * own.x + y * own.y + z * own.z + o) * HAIR;
        Item { shape, inv: xf.inverse(), xf, hair, bounds: Default::default(), world: OnceCell::new() }
    }

    fn placed(&self) -> Placed {
        Placed::new(self.shape.clone(), self.xf, self.xf)
    }

    fn alone(&self) -> &World {
        self.world.get_or_init(|| World::new(vec![self.placed()]))
    }

    /// Whether all of it is somewhere, and a ray still has a direction in it. What has no
    /// surface upsets nobody.
    fn is_there(&self) -> bool {
        // A hair is a part of the largest coordinate that anything of it may have.
        let there = || self.shape.plain().whole && is_somewhere(self.xf.o) && reach(self.hair) < HAIR * BEYOND;
        self.shape.mesh.tri.is_empty() || there() && stretch(&self.xf) < FAR_TOO_LARGE
    }

    /// The box that a ray has to come through if it is to meet any of it.
    fn around(&self) -> Aabb {
        // What has no surface is nowhere.
        if self.shape.mesh.tri.is_empty() {
            return Aabb::EMPTY;
        }
        let (b, own) = (self.shape.plain().parts.around(&self.xf), self.shape.bounds());
        // What is in it has been turned and moved, and so are rays on their way into it.
        roomy(larger(b, HAIR * (reach(self.xf.o) + stretch(&self.xf) * reach(own.lo).max(reach(own.hi)))))
    }

    /// `found` for whatever a ray meets in it, which is item number `item`. It returns up to
    /// where the ray still matters. Tells how many steps it took.
    fn meet(&self, ray: &Ray, item: u32, mut found: impl FnMut(Hit) -> f32) -> u32 {
        let found = |t, u, v, tri| found(Hit { t, u, v, tri, item, steps: 0.0 });
        self.shape.plain().meet(&self.shape.mesh, &mut to_local(ray, &self.inv), found)
    }

    /// The corners of a triangle of it for every lane.
    fn corners(&self, tri: [u32; LANES]) -> [V3x8; 3] {
        corners(&self.shape.mesh, &tri.map(|t| self.shape.mesh.tri[t as usize]))
    }

    /// The box around `all` of it, or around some that is evenly spread.
    fn inner(&self, all: bool) -> &Aabb {
        self.bounds[all as usize].get_or_init(|| {
            let (mesh, xf) = (&self.shape.mesh, Xf8::splat(&self.xf));
            let row = |k: usize| around(boxes(leaf(mesh, k * LANES, LANES).1.map(|c| xf.point(c))));
            let rows = mesh.tri.len().div_ceil(LANES);
            let step = if all { 1 } else { rows.div_ceil(64) };
            (0..rows).step_by(step).map(row).fold(Aabb::EMPTY, |all, b| all.union(&b))
        })
    }

    /// Half the area of the box around it in any `World`, at least and at most.
    fn size(&self) -> [f32; 2] {
        let all = larger(self.shape.bounds().transformed(&self.xf), reach(self.hair));
        [self.inner(false).half_area(), all.half_area()]
    }

    /// Lanes whose rays surely enter the box around it in any `World` before they end. Each of
    /// them meets a triangle of it with corners `own`.
    fn is_met(&self, rays: &Rays, own: &[V3x8; 3]) -> Mx8 {
        let xf = Xf8::splat(&self.xf);
        let hair = V3x8::splat(self.hair) + rays.o.abs() * HAIR;
        // The box around it has all of these in it. Mostly the triangle alone tells enough, and
        // if not a few others do.
        let [mut lo, mut hi] = boxes(own.map(|c| xf.point(c)));
        let mut met = rays.surely_enter([lo, hi], hair);
        for all in [false, true] {
            if (rays.lanes() & !met).any() {
                let more = self.inner(all);
                (lo, hi) = (lo.min(V3x8::splat(more.lo)), hi.max(V3x8::splat(more.hi)));
                met = rays.surely_enter([lo, hi], hair);
            }
        }
        met
    }

    /// Lanes whose rays the full tree in it leads to those triangles before they end.
    fn leads_to(&self, rays: &Rays, own: &[V3x8; 3]) -> Mx8 {
        let inv = Xf8::splat(&self.inv);
        Rays { o: inv.point(rays.o), d: inv.vector(rays.d), ..*rays }.enter(boxes(*own)).0
    }
}

/// Whether two hits are one.
fn alike(a: &Hit, b: &Hit) -> bool {
    (a.t, a.tri, a.item) == (b.t, b.tri, b.item)
}

/// What a ray has met first so far.
#[derive(Copy, Clone)]
struct First {
    hit: Hit,
    /// Which of its materials the thing shows there.
    slot: u8,
    /// How far it is to the next one that is another thing or of another material, if that is
    /// close to the first.
    next: f32,
}

impl First {
    const NOTHING: First = First { hit: Hit::MISS, slot: 0, next: f32::INFINITY };

    /// Takes in a hit, and tells up to where the ray still matters.
    fn meets(&mut self, hit: Hit, slot: u8) -> f32 {
        let same = (hit.item, slot) == (self.hit.item, self.slot);
        if hit.t < self.hit.t {
            self.next = if same { self.next } else { self.hit.t };
            (self.hit, self.slot) = (hit, slot);
        } else if !same {
            self.next = self.next.min(hit.t);
        }
        self.hit.t * CLOSE
    }
}

/// Shapes in their places as they are when the shutter opens.
#[derive(Default)]
pub struct PlainWorld {
    items: Vec<Item>,
    tree: Bvh8,
    /// Whether in a `World` they all hang side by side, once that mattered.
    flat: OnceCell<bool>,
    /// How many more steps rays may take before all of them are sent into a `World`.
    left: Cell<usize>,
    /// The same with all that belongs to it, once there was a doubt or many rays.
    world: OnceCell<World>,
}

impl PlainWorld {
    /// Of shapes, each with where it is put.
    pub fn new(placed: impl Iterator<Item = (Arc<Shape>, Xf)>) -> PlainWorld {
        let items: Vec<Item> = placed.map(|(shape, xf)| Item::new(shape, xf)).collect();
        if !items.iter().all(Item::is_there) {
            return PlainWorld { items, left: Cell::new(0), ..PlainWorld::default() };
        }
        let mut seen = HashSet::new();
        let meshes = items.iter().filter(|i| seen.insert(Arc::as_ptr(&i.shape))).map(|i| &i.shape.mesh);
        let left = STEPS * (items.len() + meshes.map(|m| m.tri.len()).sum::<usize>());
        PlainWorld { tree: Bvh8::by_place(&items.iter().map(Item::around).collect::<Vec<_>>()), items, left: Cell::new(left), ..PlainWorld::default() }
    }

    fn world(&self) -> &World {
        self.world.get_or_init(|| World::new(self.items.iter().map(Item::placed).collect()))
    }

    /// The very hit that a `World` finds.
    pub fn same(&self, ray: Ray) -> Hit {
        self.settled(ray, false)
    }

    /// How far a ray gets in a `World` before it meets anything, to the last bit.
    pub fn far(&self, ray: Ray) -> f32 {
        self.settled(ray, true).t
    }

    /// What a `World` finds, or `any`thing that is as far away.
    fn settled(&self, ray: Ray, any: bool) -> Hit {
        if self.left.get() == 0 {
            return self.world().hit(ray, 0.0);
        }
        let (mut all, mut way, mut inner) = (vec![], ray, 0);
        let outer = self.tree.walk_wide(&mut way, astray(ray.o), |k, r| {
            inner += self.items[k as usize].meet(r, k, |hit| {
                all.push(hit);
                ray.tmax
            });
        });
        self.left.set(self.left.get().saturating_sub((outer + inner) as usize));
        let Some(first) = all.iter().copied().min_by(|a, b| a.t.total_cmp(&b.t)) else { return Hit::MISS };
        let least = |of: &dyn Fn(&Hit) -> bool| all.iter().filter(|h| of(h)).map(|h| h.t).fold(ray.tmax, f32::min);
        // How far the ray gets at least before a `World` looks into the thing that comes first,
        // and before it has come by what comes first in there.
        let next = least(&|h| h.t > first.t);
        let other = if any { next } else { least(&|h| h.item != first.item) };
        let as_near: Vec<u32> = all.iter().filter(|h| (h.t, h.item) == (first.t, first.item)).map(|h| h.tri).collect();
        if first.t < other && (any || as_near.len() == 1) {
            let item = &self.items[first.item as usize];
            let own = item.corners(from_fn(|l| as_near[l % as_near.len()]));
            let up_to = |tmax: f32| Rays::all(&Ray { tmax, ..ray });
            if item.is_met(&up_to(other), &own).any() && item.leads_to(&up_to(next), &own).any() {
                return first;
            }
        }
        // What is farther away than rounding can make up for has no say in what comes first.
        let mut few: Vec<u32> = all.iter().filter(|h| h.t <= first.t * CLOSE).map(|h| h.item).collect();
        few.sort_unstable();
        few.dedup();
        let beyond = least(&|h| !few.contains(&h.item));
        self.first_of(few, ray, beyond).unwrap_or_else(|| self.world().hit(ray, 0.0))
    }

    /// What a `World` finds if of all things only these `few` meet the ray before `beyond`. None
    /// if they do not tell enough.
    fn first_of(&self, few: Vec<u32>, ray: Ray, beyond: f32) -> Option<Hit> {
        let mut hits: Vec<Hit> = few.iter().filter_map(|k| self.look_into(*k, ray)).collect();
        hits.sort_by(|a, b| a.t.total_cmp(&b.t));
        let Some(first) = hits.first() else { return (beyond == ray.tmax).then_some(Hit::MISS) };
        // The others may be looked into before it, and end the ray there.
        let next = hits.get(1).map_or(beyond, |h| h.t.min(beyond));
        let again = self.look_into(first.item, Ray { tmax: next, ..ray });
        if again.is_some_and(|h| alike(&h, first)) { Some(*first) } else { self.in_turn(&few, ray, beyond) }
    }

    /// The same where it matters which of them a `World` looks into before the others. If all
    /// hang side by side in it a ray comes to them in the order in which it enters the boxes
    /// around them. None if nobody can tell.
    fn in_turn(&self, few: &[u32], ray: Ray, beyond: f32) -> Option<Hit> {
        let there = self.items.iter().filter(|i| !i.shape.mesh.tri.is_empty());
        if !*self.flat.get_or_init(|| Bvh8::is_flat(there.map(Item::size))) {
            return None;
        }
        let enters = |item: u32| {
            let b = self.items[item as usize].alone().bounds();
            let (enters, at) = Rays::all(&ray).enter([b.lo, b.hi].map(V3x8::splat));
            enters.any().then(|| (at.lane(0), item))
        };
        let mut order: Vec<(f32, u32)> = few.iter().filter_map(|k| enters(*k)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        if order.windows(2).any(|two| two[0].0 == two[1].0) {
            return None;
        }
        // Others may have ended the ray, though not before `beyond`.
        let [first, other] = [ray.tmax, beyond].map(|tmax| {
            let (mut ray, mut first) = (Ray { tmax, ..ray }, Hit::MISS);
            for &(at, item) in &order {
                if let Some(hit) = self.look_into(item, ray).filter(|_| at <= ray.tmax) {
                    (ray.tmax, first) = (hit.t, hit);
                }
            }
            first
        });
        (alike(&first, &other) && first.item != Hit::NONE).then_some(first)
    }

    /// What a `World` finds in one of the things.
    fn look_into(&self, item: u32, ray: Ray) -> Option<Hit> {
        let hit = self.items[item as usize].alone().hit(ray, 0.0);
        (hit.item != Hit::NONE).then_some(Hit { item, ..hit })
    }

    /// What a ray meets first.
    fn first(&self, mut ray: Ray) -> First {
        let mut first = First::NOTHING;
        let hair = astray(ray.o);
        self.tree.walk_wide(&mut ray, hair, |k, r| {
            let (item, mut end) = (&self.items[k as usize], r.tmax);
            item.meet(r, k, |hit| {
                end = first.meets(hit, item.shape.mesh.slot_of(hit.tri as usize));
                end
            });
            r.tmax = end;
        });
        first
    }

    /// The same for rays that run side by side.
    fn first_together(&self, mut rays: Rays) -> [First; LANES] {
        let mut first = [First::NOTHING; LANES];
        let hair = astray_together(rays.o);
        let lanes = rays.meet(&larger(self.tree.bounds, hair));
        // Most of them pass by the whole of it.
        if !lanes.any() {
            return first;
        }
        rays = rays.only(lanes);
        let each = rays.each();
        // Distances are the same in the space of a shape.
        let waist = rays.waist();
        let mut meet = |item: u32, lanes: Mx8, rays: &mut Rays| {
            let Item { shape, inv, .. } = &self.items[item as usize];
            let inv = Xf8::splat(inv);
            let mut local = Rays { o: inv.point(rays.o), d: inv.vector(rays.d), ..rays.only(lanes) };
            shape.plain().meet_together(&shape.mesh, &mut local, waist, |l, t, u, v, tri| {
                first[l].meets(Hit { t, u, v, tri, item, steps: 0.0 }, shape.mesh.slot_of(tri as usize))
            });
            rays.tmax = lanes.select(local.tmax, rays.tmax);
        };
        // Most things are of one piece.
        if self.items.len() == 1 {
            meet(0, lanes, &mut rays);
        } else if self.tree.walk_together_wide(&mut rays, waist, hair, meet).is_none() {
            lanes.each().for_each(|l| first[l] = self.first(each[l]));
        }
        first
    }

    /// Lanes in which a `World` surely comes by what the ray meets first, and by nothing else
    /// before.
    fn sure(&self, rays: &Rays, first: &[First; LANES]) -> Mx8 {
        let mut open = (0..LANES).filter(|&l| first[l].hit.item != Hit::NONE && first[l].hit.t < first[l].next).fold(0u32, |all, l| all | 1 << l);
        let mut sure = Mx8::splat(false);
        // Mostly it is one thing that they all meet.
        while open != 0 {
            let (item, mut these, mut tri) = (first[open.trailing_zeros() as usize].hit.item, 0, [0; LANES]);
            for l in Mx8::from_bits(open).each().filter(|&l| first[l].hit.item == item) {
                these |= 1 << l;
                tri[l] = first[l].hit.tri;
            }
            let ends = Fx8::from_array(first.map(|f| f.next.min(f.hit.t * CLOSE)));
            let rays = Rays { tmax: rays.tmax.min(ends), ..*rays }.only(Mx8::from_bits(these));
            let item = &self.items[item as usize];
            let own = item.corners(tri);
            sure = sure | item.leads_to(&rays, &own) & item.is_met(&rays, &own);
            open &= !these;
        }
        sure
    }

    /// What rays that run side by side meet first: the same thing as in a `World`, and the
    /// same material. Where several triangles of that meet it may be any of them.
    pub fn hit_together(&self, rays: Rays) -> [Hit; LANES] {
        if self.left.get() == 0 {
            return rays.each().map(|r| self.same(r));
        }
        let first = self.first_together(rays);
        let sure = self.sure(&rays, &first);
        from_fn(|l| if first[l].hit.item == Hit::NONE || sure.has(l) { first[l].hit } else { self.same(rays.each()[l]) })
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

    /// A board with a leg that comes through to the top of it, one that does so at the edge,
    /// and a block that stands on it: all have sides in the very same place. Each is of two
    /// materials.
    fn flush() -> Vec<(Arc<Shape>, Xf)> {
        let block = |size: V3, at: V3| {
            let mut m = shapes::rounded_box(size, 0.0, 1);
            m.slot = (0..m.tri.len()).map(|t| (t / 2 % 2) as u8).collect();
            (Arc::new(Shape::new(m)), Xf::translate(at))
        };
        vec![
            block(v3(8.0, 0.5, 8.0), v3(0.0, 1.5, 0.0)),
            block(v3(2.0, 2.0, 2.0), v3(-1.0, 0.0, 1.0)),
            block(v3(2.0, 2.0, 2.0), v3(4.0, 0.0, -1.0)),
            block(v3(2.0, 3.0, 2.0), v3(1.0, 2.0, 2.0)),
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

    /// One that never sends a ray into a `World` only because there were many before.
    fn patient(things: &[(Arc<Shape>, Xf)]) -> PlainWorld {
        let plain = PlainWorld::new(things.iter().cloned());
        // Where none are left from the start it stays at that.
        plain.left.set(plain.left.get().saturating_mul(usize::MAX));
        plain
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
        let (plain, world) = (patient(&things), worldly(&things));
        let same = |r: &Ray| {
            let hit = world.hit(*r, 0.0);
            assert_eq!((bits(&plain.same(*r)), plain.far(*r).to_bits()), (bits(&hit), hit.t.to_bits()), "{r:?}");
            hit
        };
        assert!(some(3000).iter().filter(|r| same(r).item != Hit::NONE).count() > 1500);
        let awkward = awkward(&things);
        let other = awkward.iter().filter(|r| bits(&same(r)) != bits(&plain.first(**r).hit)).count();
        assert!(other > 20, "these are the rays for which it takes care: {other} of {}", awkward.len());
    }

    /// Rays side by side tell one thing and one material from another as a `World` does, also
    /// where several have a side in the very same place and where a ray runs right along the
    /// edge of one, which a `World` passes by.
    #[test]
    fn a_bundle_names_the_same_thing_as_a_world() {
        for others in [0, 7] {
            let things: Vec<_> = flush().into_iter().chain(things().into_iter().map(|(s, xf)| (s, Xf::translate(V3::Z * -30.0) * xf)).take(others)).collect();
            let (plain, world) = (patient(&things), worldly(&things));
            let name = |h: &Hit| (h.item != Hit::NONE).then(|| (h.item, things[h.item as usize].0.mesh.slot_of(h.tri as usize)));
            // From above, and from as high as the board.
            for high in [9.0, 2.0] {
                let (eye, mut doubts) = (v3(3.1, high, 14.0), 0);
                for k in (0..20 * 96).step_by(LANES) {
                    let rays: [Ray; LANES] = from_fn(|l| ray(eye, v3(((k + l) % 96) as f32 * 0.11 - 5.0, (k / 96) as f32 * 0.25, 0.0)));
                    let together = Rays { d: V3x8::from_lanes(|l| rays[l].d), ..Rays::all(&rays[0]) };
                    for (r, hit) in rays.iter().zip(plain.hit_together(together)) {
                        let want = name(&world.hit(*r, 0.0));
                        assert_eq!(name(&hit), want, "{r:?}");
                        doubts += (name(&plain.first(*r).hit) != want) as u32;
                    }
                }
                assert!(doubts > 20, "these are the rays for which it takes care: {doubts} from {high}");
            }
        }
    }

    /// Rays that come from far away are off by more than there is room for in the boxes around
    /// things and triangles. They might pass by the side of a box, and yet meet what is in it.
    #[test]
    fn rays_from_far_away_find_no_gap() {
        let (ball, mut rng, mut met) = (Arc::new(Shape::new(shapes::sphere(1.0, 16))), Rng::new(11), [0; 2]);
        for k in 0..200 {
            let mut any = |by: f32| v3(rng.range(-by, by), rng.range(-by, by), rng.range(-by, by));
            let (far, size) = [(1e3, 1.0), (1e5, 0.01)][k % 2];
            let xf = Xf::translate(any(5.0)) * Xf::rotate(any(1.0).norm(), any(3.0).x) * Xf::scale(V3::splat(size));
            let things = [(ball.clone(), xf), (ball.clone(), Xf::translate(V3::splat(-9.0 * size)) * xf)];
            let (plain, world, eye) = (patient(&things), worldly(&things), any(1.0).norm() * far);
            for _ in 0..8 {
                let rays: [Ray; LANES] = from_fn(|_| ray(eye, xf.point(ball.mesh.p[rng.u32() as usize % ball.mesh.p.len()])));
                let together = plain.hit_together(Rays { d: V3x8::from_lanes(|l| rays[l].d), ..Rays::all(&rays[0]) });
                for (r, hit) in rays.iter().zip(together) {
                    let want = world.hit(*r, 0.0);
                    assert_eq!((hit.item, plain.far(*r).to_bits()), (want.item, want.t.to_bits()), "{r:?}");
                    met[(want.item == 0) as usize] += 1;
                }
            }
        }
        assert!(met[0] > 50 && met[1] > 5000, "{met:?}");
    }

    /// The farther something is from the middle of the world, the more is rounded there, though
    /// not in its own space. A ray may meet its very corner and yet pass by the box around it.
    #[test]
    fn a_world_passes_by_the_corner_of_what_is_far_out() {
        let block = Arc::new(Shape::new(shapes::rounded_box(V3::splat(2.0), 0.0, 1)));
        let corner = block.bounds().hi;
        let leaning = Xf { x: v3(1.0, 0.5, 0.3), y: v3(0.2, 1.0, 0.4), z: v3(0.3, 0.2, 1.0), o: v3(700.0, -300.0, 500.0) };
        let things = [(block, leaning)];
        let (plain, world, mut rng, mut lost) = (patient(&things), worldly(&things), Rng::new(6), 0);
        for _ in 0..4000 {
            let mut any = |lo: f32, hi: f32| v3(rng.range(lo, hi), rng.range(lo, hi), rng.range(lo, hi));
            let to = leaning.point(corner - any(0.0, 1e-6));
            let r = ray(to + any(-1.0, 1.0).norm() * 30.0, to);
            let hit = world.hit(r, 0.0);
            assert_eq!(bits(&plain.same(r)), bits(&hit), "{r:?}");
            assert_eq!(plain.hit_together(Rays::all(&r)).map(|h| h.item), [hit.item; LANES], "{r:?}");
            lost += (plain.first(r).hit.t < hit.t) as u32;
        }
        assert!(lost > 20, "these are the rays for which it takes care: {lost}");
    }

    /// Straight down through something of the size of a planet a ray drifts from one box into
    /// the next.
    #[test]
    fn rays_find_no_gap_in_what_is_far_too_large() {
        let large = 1e7;
        let things = [(Arc::new(Shape::new(shapes::sphere(1.0, 24))), Xf::scale(V3::splat(large)))];
        let (plain, world) = (patient(&things), worldly(&things));
        let mut hits = 0;
        for p in &things[0].0.mesh.p {
            for off in [-3.0, -1.0, 1.0, 3.0] {
                let r = Ray { o: v3(p.x * large + off, 1.5 * large, p.z * large), d: -V3::Y, tmin: 0.0, tmax: f32::INFINITY };
                let hit = world.hit(r, 0.0);
                assert_eq!((bits(&plain.same(r)), plain.far(r).to_bits()), (bits(&hit), hit.t.to_bits()), "{r:?}");
                hits += (hit.item != Hit::NONE) as u32;
            }
        }
        assert!(hits > 1000, "{hits}");
    }

    /// In the very plane of a triangle a ray may be said to meet it anywhere, even before it
    /// gets to the box around it. Whether a `World` comes by that hangs on what else there is.
    #[test]
    fn a_ray_along_a_side_is_led_astray_as_in_a_world() {
        let can = Arc::new(Shape::new(shapes::lathe(&[(0.0, 0.0), (1.0, 0.0), (1.0, 2.0), (0.0, 2.0)], 20)));
        let lid = Arc::new(Shape::new(shapes::rounded_box(v3(3.0, 0.1, 3.0), 0.0, 1)));
        let things = [(can, Xf::ID), (lid, Xf::translate(V3::Y * 9.0))];
        let [plain, can] = [2, 1].map(|n| patient(&things[..n]));
        let (world, mut astray) = (worldly(&things), 0);
        for p in &things[0].0.mesh.p {
            for high in (0..20).map(|h| 10.0 + h as f32 * 1.5) {
                let r = Ray { o: v3(p.x, high, p.z), d: v3(-0.0, -1.0, -0.0), tmin: 0.0, tmax: f32::INFINITY };
                let hit = world.hit(r, 0.0);
                assert_eq!((bits(&plain.same(r)), plain.far(r).to_bits()), (bits(&hit), hit.t.to_bits()), "{r:?}");
                astray += (can.far(r) < hit.t) as u32;
            }
        }
        // Where a processor rounds every product by itself the two that cancel out here do so
        // exactly.
        let third = Fx8::splat(1.0 / 3.0);
        let at_once = third.mul_sub(third, third * third).lane(0) != 0.0;
        assert!(astray > 20 || !at_once, "these are the rays for which it takes care: {astray}");
    }

    /// Where there is no doubt no other tree is made.
    #[test]
    fn makes_a_world_only_where_there_is_a_doubt() {
        let worlds = |w: &PlainWorld| (w.items.iter().filter(|i| i.world.get().is_some()).count(), w.world.get().is_some());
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
        // At the pole of a ball many triangles meet.
        all.same(down(0.0, 0.0));
        assert_eq!(worlds(&all), (1, false));
        // Where a block stands on a board both are as far away for a ray through the block. It
        // comes by the block before, unless there are so many things that not all of them hang
        // side by side.
        let through = |x: f32, z: f32| Ray { tmin: 6.0, ..down(x, z) };
        let [few, many] = [0, 7].map(|n| PlainWorld::new(flush().into_iter().chain(things().into_iter().take(n))));
        for w in [&few, &many] {
            assert_eq!(w.far(through(1.3, 2.1)), 7.0);
            assert_eq!(worlds(w), (0, false));
            w.same(through(1.3, 2.1));
        }
        assert_eq!([&few, &many].map(worlds), [(2, false), (2, true)]);
    }

    /// In the end they all go into a `World`, after so many that it would have been ready by
    /// then, and nobody can tell when.
    #[test]
    fn many_rays_are_worth_a_world() {
        let things = things();
        let (plain, patient) = (PlainWorld::new(things.iter().cloned()), patient(&things));
        let mut before = 0;
        for r in some(2000) {
            before += plain.world.get().is_none() as u32;
            assert_eq!((bits(&plain.same(r)), plain.far(r).to_bits()), (bits(&patient.same(r)), patient.far(r).to_bits()), "{r:?}");
        }
        assert!((20..1000).contains(&before), "{before}");
        assert!(patient.world.get().is_none());
        // However often a shape is in it, its tree has to be made only once.
        let [one, hundred] = [1, 100].map(|n| PlainWorld::new(vec![things[2].clone(); n].into_iter()).left.get());
        assert!(hundred < 2 * one, "{hundred} {one}");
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
                    assert_eq!([&plain.same(*r), one].map(bits), [bits(&hit); 2], "{at:?}: {r:?}");
                    assert_eq!(plain.far(*r).to_bits(), hit.t.to_bits(), "{at:?}: {r:?}");
                    lost += (hit.t > few.far(*r)) as u32;
                }
            }
        }
        assert!(lost > 0, "it takes these to upset it");
    }

    /// Side by side rays get as far as in a world.
    #[test]
    fn everything_is_as_far_away_as_in_a_world() {
        let things = things();
        let (plain, world) = (patient(&things), worldly(&things));
        // A bundle from one place, and bundles from everywhere.
        let mut rays: Vec<Ray> = (0..64).map(|k| ray(v3(0.1, 3.0, 14.0), v3((k % 8) as f32 - 4.1, (k / 8) as f32 * 0.43, 0.0))).collect();
        rays.extend(some(800));
        for eight in rays.chunks_exact(LANES) {
            let of = |f: &dyn Fn(&Ray) -> V3| V3x8::from_lanes(|l| f(&eight[l]));
            let there = Mx8::from_bits(0b1101_1111);
            let together = plain.hit_together(Rays { o: of(&|r| r.o), d: of(&|r| r.d), tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) }.only(there));
            for (l, r) in eight.iter().enumerate() {
                let far = world.hit(*r, 0.0).t;
                assert_eq!(together[l].t, if there.has(l) { far } else { f32::INFINITY }, "{r:?}");
                assert_eq!(together[l].item == Hit::NONE, together[l].t == f32::INFINITY);
            }
        }
        // Where several triangles meet it is as far but for rounding.
        for r in awkward(&things) {
            let (one, far) = (plain.hit_together(Rays::all(&r))[0].t, world.hit(r, 0.0).t);
            assert!(one == far || (one - far).abs() < 1e-6 * reach(r.o), "{one} {far} {r:?}");
        }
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
        let [a, b] = [tidy, strewn].map(|m| patient(&[(Arc::new(Shape::new(m)), Xf::ID)]));
        let mut hits = 0;
        for r in some(400) {
            let (a, b) = (a.far(r), b.far(r));
            assert_eq!(a, b);
            hits += a.is_finite() as u32;
        }
        assert!(hits > 20, "{hits}");
    }
}
