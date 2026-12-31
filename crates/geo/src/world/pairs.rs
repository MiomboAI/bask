//! What the tree over a mesh sorts: its triangles, two by two if it can be.
//!
//! Most triangles were one half of a face before it was cut across. With the
//! other half they go through the tree as one, which takes half the time to
//! build, and a leaf holds four such pairs as well as eight triangles.

use super::{around, batched, VACANT};
use crate::mesh::Mesh;
use em_base::{par, Aabb, LANES};
use std::ops::Range;

/// Fewer triangles are sorted in no time, and one by one into a better tree. Of
/// more as many show whether it is worth looking at all.
const MANY: usize = 1024;

/// How many places back the other half of a face may be.
const BACK: usize = 8;

/// A box, and the triangles in it.
type Pair = (Aabb, [u32; 2]);

/// Boxes, the triangles in each of them, and how many boxes fill a leaf.
pub(super) fn sorted(mesh: &Mesh) -> (Vec<Aabb>, Vec<[u32; 2]>, usize) {
    const BATCH: usize = 4096;
    let n = mesh.tri.len();
    // One that is left alone takes the room of two.
    let pays = |found: &[Pair], n: usize| found.len() * 20 <= n * 11;
    let some = || (0..4).flat_map(|k| pairs(mesh, n / 4 * k..n / 4 * k + MANY / 4)).collect::<Vec<_>>();
    if n >= MANY && pays(&some(), MANY) {
        let all = par::map(n.div_ceil(BATCH), |k| pairs(mesh, k * BATCH..n.min((k + 1) * BATCH))).concat();
        if pays(&all, n) {
            let (boxes, inside) = all.into_iter().unzip();
            return (boxes, inside, LANES / 2);
        }
    }
    (batched(n, Aabb::EMPTY, |t| around(mesh, t)), (0..n as u32).map(|t| [t, VACANT]).collect(), LANES)
}

/// Those of `these` triangles that share a side, if one box around both is no
/// larger than the two boxes are together, and those that are left alone.
fn pairs(mesh: &Mesh, these: Range<usize>) -> Vec<Pair> {
    let share = |a: u32, b: usize| mesh.tri[b].iter().filter(|&v| mesh.tri[a as usize].contains(v)).count() > 1;
    let mut found: Vec<Pair> = Vec::with_capacity(these.len());
    for t in these {
        let b = around(mesh, t);
        let fits = |(a, [i, other]): &&mut Pair| *other == VACANT && share(*i, t) && a.union(&b).half_area() <= a.half_area() + b.half_area();
        match found.iter_mut().rev().take(BACK).find(fits) {
            Some((a, two)) => (*a, two[1]) = (a.union(&b), t as u32),
            None => found.push((b, [t as u32, VACANT])),
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    #[test]
    fn halves_of_a_face_are_sorted_as_one() {
        let ball = shapes::sphere(1.0, 40);
        let n = ball.tri.len();
        let apart = Mesh { tri: (0..n).map(|k| ball.tri[k * 1237 % n]).collect(), ..ball.clone() };
        for (mesh, leaf) in [(&ball, LANES / 2), (&apart, LANES), (&shapes::sphere(1.0, 12), LANES)] {
            let (boxes, inside, fill) = sorted(mesh);
            assert_eq!((fill, boxes.len() * 20 <= mesh.tri.len() * 11), (leaf, leaf < LANES));
            let mut all: Vec<u32> = inside.concat().into_iter().filter(|&t| t != VACANT).collect();
            all.sort_unstable();
            assert!(all.into_iter().eq(0..mesh.tri.len() as u32), "every triangle is there once");
            for (b, two) in boxes.iter().zip(inside) {
                let mut corners = two.into_iter().filter(|&t| t != VACANT).flat_map(|t| mesh.corners(t as usize, 0.0));
                assert!(corners.all(|p| p.max(b.lo).min(b.hi) == p));
            }
        }
    }
}
