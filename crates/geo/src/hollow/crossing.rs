//! Whether a surface runs through itself.

use crate::bvh::Bvh8;
use em_base::{Aabb, Fx8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;

/// Up to eight triangles; the last one is there again for those that are missing.
struct Pack {
    ids: [u32; LANES],
    p: [V3x8; 3],
    n: V3x8,
}

/// Whether a side of one of these triangles goes through another one, or ends on it, up
/// to `slack`. Those that share a corner are left out.
pub(super) fn crosses(p: &[V3], tri: &[[u32; 3]], slack: f32) -> bool {
    let corners = |t: u32| tri[t as usize].map(|i| p[i as usize]);
    let boxes: Vec<Aabb> = (0..tri.len() as u32).map(corners).map(|[a, b, c]| Aabb::new(a.min(b).min(c), a.max(b).max(c))).collect();
    let mut packs = vec![];
    let tree = Bvh8::build(&boxes, LANES, |ids| {
        let ids: [u32; LANES] = from_fn(|l| ids[l.min(ids.len() - 1)]);
        let p: [V3x8; 3] = from_fn(|k| V3x8::from_lanes(|l| corners(ids[l])[k]));
        packs.push(Pack { ids, p, n: (p[1] - p[0]).cross(p[2] - p[0]).norm() });
        packs.len() as u32 - 1
    });
    (0..tri.len()).any(|t| {
        let mut found = false;
        tree.touching(&boxes[t], |k| found = found || packs[k as usize].is_cut(tri, t, corners(t as u32).map(V3x8::splat), slack));
        found
    })
}

impl Pack {
    /// Whether a side of triangle `t` with corners `q` goes through one of these.
    fn is_cut(&self, tri: &[[u32; 3]], t: usize, q: [V3x8; 3], slack: f32) -> bool {
        let (over, slack) = (q.map(|q| self.n.dot(q - self.p[0])), Fx8::splat(slack));
        let mut cut = Mx8::splat(false);
        for k in 0..3 {
            let (a, b) = (over[k], over[(k + 1) % 3]);
            let through = ((a.ge(-slack) & b.le(slack)) | (a.le(slack) & b.ge(-slack))) & (a - b).abs().gt(slack * 2.0);
            let at = q[k] + (q[(k + 1) % 3] - q[k]) * (a / (a - b));
            cut = cut | (0..3).fold(through, |on, j| {
                let side = self.p[(j + 1) % 3] - self.p[j];
                on & self.n.cross(side).dot(at - self.p[j]).gt(slack * side.len())
            });
        }
        let apart = |l: usize| !tri[self.ids[l] as usize].iter().any(|i| tri[t].contains(i));
        cut.each().any(apart)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{rounded_box, sphere};
    use crate::Mesh;
    use em_base::v3;

    #[test]
    fn what_runs_through_itself_is_found() {
        let through = |m: &Mesh| {
            let (at, whose) = super::super::skin::joined(&m.p, 1e-5);
            crosses(&at, &m.tri.iter().map(|t| t.map(|i| whose[i as usize])).collect::<Vec<_>>(), 1e-5)
        };
        let two = |by: V3| {
            let (mut m, mut o) = (rounded_box(v3(4.0, 4.0, 4.0), 0.0, 1), sphere(1.0, 24));
            o.p.iter_mut().for_each(|p| *p += by);
            m.append(&o);
            m
        };
        assert!(!through(&rounded_box(v3(6.0, 4.0, 5.0), 0.5, 4)));
        // One in the other and one beside it, then two that are half in it: at a face far
        // from all of its sides, and where all that meets the face are corners.
        assert!(!through(&two(v3(0.0, 2.0, 0.0))) && !through(&two(v3(3.1, 2.0, 0.0))));
        assert!(through(&two(v3(0.4, 4.2, -0.3))) && through(&two(v3(2.0, 2.0, 0.0))));
        // A stick through the middle of a face, with its ends far from that.
        let mut m = rounded_box(v3(4.0, 1.0, 4.0), 0.0, 1);
        m.append(&rounded_box(v3(0.1, 9.0, 0.1), 0.0, 1));
        assert!(through(&m));
    }
}
