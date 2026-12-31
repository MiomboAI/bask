//! The first surface on a line, for whoever has only a few lines to ask about. Even the tree of a `PlainWorld` takes as long as
//! dozens of rays do without one. But triangles that follow one another mostly lie side by side, so boxes around runs of them
//! keep nearly all of them out of the way of a ray, and cost next to nothing. Distances are those that a `World` tells but for
//! the last digit, which is enough for a picture of shapes.

use crate::bvh::{Ray, Slabs};
use crate::mesh::Mesh;
use crate::world::{meet, Shape};
use em_base::{Aabb, Fx8, LANES, Xf, V3, V3x8};
use std::array::from_fn;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

/// Triangles in a run.
const RUN: usize = 64;

/// So many boxes, eight side by side: the least and the most of each along x, y and z.
struct Boxes(Vec<[Fx8; 6]>, usize);

impl Boxes {
    fn new(all: &[Aabb]) -> Boxes {
        let beside = |eight: &[Aabb]| {
            let at = |l: usize| eight.get(l).unwrap_or(&Aabb::EMPTY);
            from_fn(|k| Fx8::from_array(from_fn(|l| if k % 2 == 0 { at(l).lo[k / 2] } else { at(l).hi[k / 2] })))
        };
        Boxes(all.chunks(LANES).map(beside).collect(), all.len())
    }

    /// Go through the numbers of those that a ray crosses. `look` shortens it where it meets something. A ray that is no number
    /// somewhere may cross even boxes that are none.
    #[inline(always)]
    fn visit(&self, ray: &mut Ray, mut look: impl FnMut(usize, &mut Ray)) {
        let slabs = Slabs::new(ray);
        for (k, eight) in self.0.iter().enumerate() {
            let mut crossed = slabs.cross(|p| eight[p], Fx8::splat(ray.tmax)).0;
            while crossed != 0 {
                let one = k * LANES + crossed.trailing_zeros() as usize;
                if one < self.1 {
                    look(one, ray);
                }
                crossed &= crossed - 1;
            }
        }
    }
}

/// Boxes around the runs of a mesh, and how often they have been asked.
pub(crate) struct Runs(Boxes, AtomicU32);

/// Corner `k` of up to eight triangles; the last one stands in for those that are missing.
#[inline(always)]
fn corner(mesh: &Mesh, eight: &[[u32; 3]], k: usize) -> V3x8 {
    V3x8::load_at(&mesh.p, &from_fn(|l| eight[l.min(eight.len() - 1)][k]))
}

impl Runs {
    pub fn new(mesh: &Mesh) -> Runs {
        let around = |run: &[[u32; 3]]| {
            let (mut lo, mut hi) = (V3x8::splat(V3::splat(f32::INFINITY)), V3x8::splat(V3::splat(f32::NEG_INFINITY)));
            for eight in run.chunks(LANES) {
                for k in 0..3 {
                    let p = corner(mesh, eight, k);
                    (lo, hi) = (lo.min(p), hi.max(p));
                }
            }
            let both = |a: Aabb, (lo, hi): (V3, V3)| Aabb { lo: a.lo.min(lo), hi: a.hi.max(hi) };
            lo.to_lanes().into_iter().zip(hi.to_lanes()).fold(Aabb::EMPTY, both)
        };
        Runs(Boxes::new(&mesh.tri.chunks(RUN).map(around).collect::<Vec<_>>()), AtomicU32::new(0))
    }

    /// Whether a tree would have paid off by now: about as many rays as the square root of the number of `triangles` take the time
    /// that it takes to make one.
    pub fn is_enough(&self, triangles: usize) -> bool {
        (self.1.fetch_add(1, Relaxed) as usize).pow(2) >= triangles
    }

    /// Shorten a ray to where `mesh` begins, if it is there at all.
    pub fn first(&self, mesh: &Mesh, ray: &mut Ray) {
        self.0.visit(ray, |run, ray| {
            for eight in mesh.tri[run * RUN..].chunks(LANES).take(RUN / LANES) {
                let [a, b, c] = from_fn(|k| corner(mesh, eight, k));
                let (hit, t, ..) = meet([a, b - a, c - a], ray);
                ray.tmax = hit.each().fold(ray.tmax, |near, l| near.min(t.lane(l)));
            }
        });
    }
}

/// Shapes in their places, for a few rays.
pub struct Few {
    boxes: Boxes,
    /// With the way back into the space of each.
    shapes: Vec<(Arc<Shape>, Xf)>,
}

impl Few {
    pub fn new(placed: impl Iterator<Item = (Arc<Shape>, Xf)>) -> Few {
        let (boxes, shapes): (Vec<Aabb>, Vec<_>) = placed.map(|(s, xf)| (s.bounds().transformed(&xf), (s, xf.inverse()))).unzip();
        Few { boxes: Boxes::new(&boxes), shapes }
    }

    /// How far along `d` from `o` the first surface is.
    pub fn first(&self, o: V3, d: V3) -> Option<f32> {
        let mut ray = Ray { o, d, tmin: 0.0, tmax: f32::INFINITY };
        self.boxes.visit(&mut ray, |k, ray| {
            // Distances are the same in the space of a shape.
            let (shape, back) = &self.shapes[k];
            ray.tmax = shape.first(Ray { o: back.point(o), d: back.vector(d), ..*ray }).unwrap_or(ray.tmax);
        });
        (ray.tmax < f32::INFINITY).then_some(ray.tmax)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Hit, Placed, World};
    use crate::shapes;
    use em_base::hash::Rng;
    use em_base::v3;

    /// A formula may put a corner nowhere, and a ray may begin there.
    #[test]
    fn a_ray_from_nowhere_meets_nothing() {
        let few = Few::new((0..3).map(|k| (Arc::new(Shape::new(shapes::sphere(3.0, 8)).roughly(true)), Xf::translate(V3::X * k as f32))));
        for none in [f32::NAN, f32::INFINITY] {
            assert_eq!(few.first(V3::splat(none), V3::Y), None);
            assert_eq!(few.first(V3::ZERO, V3::splat(none)), None);
        }
    }

    /// The first surface is as far away without an index, but for the last digit where faces meet.
    #[test]
    fn a_few_rays_need_no_tree() {
        let mut mesh = shapes::sphere(3.0, 40);
        mesh.append(&shapes::rounded_box(v3(9.0, 1.0, 4.0), 0.1, 2));
        mesh.tri.truncate(mesh.tri.len() - 5);
        let place = |k: usize| Xf::translate(v3(k as f32 * 2.0 - 11.0, (k % 3) as f32 * 4.0 - 4.0, 0.0)) * Xf::rotate(V3::X, k as f32);
        let (rough, fine) = (Arc::new(Shape::new(mesh.clone()).roughly(true)), Arc::new(Shape::new(mesh)));
        let few = Few::new((0..12).map(|k| (rough.clone(), place(k))));
        let world = World::new((0..12).map(|k| Placed::new(fine.clone(), place(k), place(k))).collect());
        let mut rng = Rng::new(5);
        let mut spot = |by: f32| v3(rng.range(-by, by), rng.range(-by, by), rng.range(-by, by));
        let (mut met, mut trees) = (0, vec![]);
        for k in 0..200 {
            // Some of them run straight up or down.
            let (o, d) = (spot(12.0), if k % 3 == 1 { V3::Y * spot(1.0).x.signum() } else { spot(1.0) });
            let far = world.hit(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
            match few.first(o, d) {
                Some(t) => assert!(far.item != Hit::NONE && (t / far.t - 1.0).abs() < 1e-5, "{t} {}", far.t),
                None => assert_eq!(far.item, Hit::NONE),
            }
            met += (far.item != Hit::NONE) as usize;
            trees.push(rough.has_tree());
        }
        // Whoever keeps asking gets one.
        assert!((20..180).contains(&met) && !trees[4] && trees[199], "{met}");
        assert_eq!(Few::new([Arc::new(Shape::new(Mesh::default()))].into_iter().map(|s| (s, Xf::ID))).first(V3::ZERO, V3::X), None);
    }
}
