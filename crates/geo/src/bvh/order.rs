//! A tree that is ready at once.
//!
//! Things are sorted by where they stand along a curve that goes through all of
//! space and mostly stays near where it is (Morton 1966). Eight in a row hang under
//! one node, and eight such nodes in a row under the next. Rays take longer in it than
//! in the best of trees, but sorting is all that it takes to make it.

use super::{Bvh8, Node, Ray, Rays, Slabs, LEAF, WIDE};
use em_base::{Aabb, Fx8, Mx8, V3};

/// Steps of the curve along each axis, in bits: a sea that goes on to the horizon has
/// waves as small as a hand before the camera.
const FINE: u32 = 21;

/// Leaves room for two more bits before each of those in `x`.
fn spread(x: u64) -> u64 {
    let x = (x | x << 32) & 0x001f_0000_0000_ffff;
    let x = (x | x << 16) & 0x001f_0000_ff00_00ff;
    let x = (x | x << 8) & 0x100f_00f0_0f00_f00f;
    let x = (x | x << 4) & 0x10c3_0c30_c30c_30c3;
    (x | x << 2) & 0x1249_2492_4924_9249
}

/// The numbers of the boxes as the curve comes by their middles. What has no
/// box is left out.
fn along_curve(boxes: &[Aabb]) -> Vec<u32> {
    let there = || boxes.iter().enumerate().filter(|(_, b)| !b.is_empty());
    let mut all = Aabb::EMPTY;
    there().for_each(|(_, b)| all.grow(b.lo + b.hi));
    let most = V3::splat(((1u32 << FINE) - 1) as f32) / all.size().max(V3::splat(f32::MIN_POSITIVE));
    let place = |b: &Aabb| {
        let at = (b.lo + b.hi - all.lo) * most;
        spread(at.x as u64) << 2 | spread(at.y as u64) << 1 | spread(at.z as u64)
    };
    let mut order: Vec<(u64, u32)> = there().map(|(k, b)| (place(b), k as u32)).collect();
    order.sort_unstable();
    order.into_iter().map(|k| k.1).collect()
}

impl Bvh8 {
    /// Over boxes by their numbers, which are what the leaves carry.
    pub fn by_place(boxes: &[Aabb]) -> Bvh8 {
        let mut below: Vec<(u32, Aabb)> = along_curve(boxes).into_iter().map(|k| (LEAF | k, boxes[k as usize])).collect();
        // How many nodes there are on each level, the lowest first.
        let mut levels = vec![below.len().div_ceil(WIDE)];
        while levels[levels.len() - 1] > 1 {
            levels.push(levels[levels.len() - 1].div_ceil(WIDE));
        }
        let mut nodes = vec![Node::EMPTY; levels.iter().sum()];
        // The root stands first, and each level before the one below it.
        let mut start = nodes.len();
        for count in levels {
            start -= count;
            for k in 0..count {
                let (node, mut all) = (&mut nodes[start + k], Aabb::EMPTY);
                for (i, (child, b)) in below[k * WIDE..].iter().take(WIDE).enumerate() {
                    node.set(i, b);
                    node.child[i] = *child;
                    all = all.union(b);
                }
                below[k] = ((start + k) as u32, all);
            }
            below.truncate(count);
        }
        Bvh8 { nodes, bounds: below.first().map_or(Aabb::EMPTY, |b| b.1) }
    }

    /// Visit the leaves that a ray would cross if all boxes were larger by `hair` on
    /// every side. Tells how many nodes and leaves there were on the way.
    #[inline(always)]
    pub fn walk_wide(&self, ray: &mut Ray, hair: f32, leaf: impl FnMut(u32, &mut Ray)) -> u32 {
        if self.nodes.is_empty() {
            return 0;
        }
        let slabs = Slabs::new(ray);
        let side = outwards(hair);
        self.visit(&slabs, ray, |n, k| side(k, Fx8::load(&self.nodes[n].b[k])), |_| (), leaf)
    }

    /// The same for a bundle, as in `walk_together`.
    #[inline(always)]
    pub fn walk_together_wide(&self, rays: &mut Rays, waist: f32, hair: f32, leaf: impl FnMut(u32, Mx8, &mut Rays)) -> Option<u32> {
        self.visit_together(rays, waist, outwards(hair), |_| (), leaf)
    }
}

/// Where side `k` of a box is if the box is larger by `hair` on every side.
#[inline(always)]
fn outwards(hair: f32) -> impl Fn(usize, Fx8) -> Fx8 {
    // Lower and upper sides take turns.
    let out = [Fx8::splat(-hair), Fx8::splat(hair)];
    move |k, b| b + out[k % 2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3};

    /// Boxes of many sizes all over the place, and now and then one that is not there.
    fn strewn(count: usize) -> Vec<Aabb> {
        let mut rng = Rng::new(count as u32);
        let mut any = |by: f32| v3(rng.range(-by, by), rng.range(-by, by), rng.range(-by, by));
        let one = |k: usize| if k % 11 == 5 { Aabb::EMPTY } else { let at = any(100.0); Aabb::new(at, at + any(3.0).map(f32::abs)) };
        (0..count).map(one).collect()
    }

    #[test]
    fn every_box_hangs_in_the_tree_once() {
        for count in [0, 1, 5, 6, 8, 9, 10, 64, 72, 73, 700] {
            let boxes = strewn(count);
            let tree = Bvh8::by_place(&boxes);
            let mut found = vec![0; count];
            for (k, n) in tree.nodes.iter().enumerate() {
                for i in 0..WIDE {
                    let (b, c) = (n.child_box(i), n.child[i]);
                    if b.is_empty() {
                        continue;
                    }
                    let own = if c & LEAF != 0 {
                        found[(c & !LEAF) as usize] += 1;
                        boxes[(c & !LEAF) as usize]
                    } else {
                        assert!(c as usize > k, "nodes come before what hangs under them");
                        let below = &tree.nodes[c as usize];
                        (0..WIDE).map(|i| below.child_box(i)).filter(|b| !b.is_empty()).fold(Aabb::EMPTY, |a, b| a.union(&b))
                    };
                    assert_eq!((b.lo, b.hi), (own.lo, own.hi), "{count}");
                }
            }
            let there: Vec<i32> = boxes.iter().map(|b| !b.is_empty() as i32).collect();
            assert_eq!(found, there, "{count}");
            let all = boxes.iter().filter(|b| !b.is_empty()).fold(Aabb::EMPTY, |a, b| a.union(b));
            assert_eq!((tree.bounds.lo, tree.bounds.hi), (all.lo, all.hi), "{count}");
        }
    }

    /// What is near in space is near in the tree, or it would be of no use: a ray comes by
    /// few of the leaves, however the boxes were numbered.
    #[test]
    fn neighbours_hang_together() {
        let boxes = strewn(2000);
        let tree = Bvh8::by_place(&boxes);
        let mut rng = Rng::new(1);
        let mut steps = 0;
        for _ in 0..200 {
            let mut any = || v3(rng.range(-100.0, 100.0), rng.range(-100.0, 100.0), rng.range(-100.0, 100.0));
            let (o, to) = (any(), any());
            steps += tree.walk(&mut Ray { o, d: (to - o).norm(), tmin: 0.0, tmax: f32::INFINITY }, |_| (), |_, _| ());
        }
        assert!(steps < 200 * 40, "{steps}");
    }

    #[test]
    fn a_ray_beside_a_box_by_less_than_a_hair_comes_by_it() {
        let tree = Bvh8::by_place(&[Aabb::new(V3::ZERO, V3::splat(1.0))]);
        let comes = |x: f32, hair: f32| {
            let mut found = false;
            tree.walk_wide(&mut Ray { o: v3(x, 0.5, 5.0), d: -V3::Z, tmin: 0.0, tmax: f32::INFINITY }, hair, |_, _| found = true);
            found
        };
        assert_eq!([comes(0.5, 0.0), comes(1.01, 0.0), comes(1.01, 0.02), comes(-0.01, 0.02), comes(1.03, 0.02)], [true, false, true, true, false]);
    }
}
