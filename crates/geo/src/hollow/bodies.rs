//! The bodies that a surface goes around. They may run into each other.

use super::skin::{Skin, NONE};
use em_base::V3;
use std::collections::HashMap;
use std::f32::consts::TAU;

/// The body that each triangle of a surface belongs to, and how many there are. What
/// hangs together by its sides is one. If it is inside out it is a hole in the least of
/// the bodies around it, or if there is none, no body at all.
pub(super) fn bodies(skin: &Skin) -> (Vec<u32>, usize) {
    let (mut of, count) = shells(skin);
    let mut volume = vec![0.0f64; count];
    (0..of.len()).for_each(|t| {
        let [a, b, c] = skin.places(t);
        volume[of[t] as usize] += a.dot(b.cross(c)) as f64;
    });
    let first: Vec<V3> = (0..count as u32).map(|k| skin.places(of.iter().position(|o| *o == k).expect("no shell is empty"))[0]).collect();
    // Seen from within a body it is all around.
    let is_in = |p: V3, k: usize| (0..of.len()).filter(|&t| of[t] as usize == k).map(|t| wide(p, skin.places(t))).sum::<f32>() > TAU;
    let hull = |k: usize| (0..count).filter(|&o| volume[o] > 0.0 && is_in(first[k], o)).min_by(|a, b| volume[*a].total_cmp(&volume[*b]));
    let mut to = vec![NONE; count];
    let mut bodies = 0;
    for k in (0..count).filter(|&k| volume[k] > 0.0) {
        to[k] = bodies;
        bodies += 1;
    }
    for k in (0..count).filter(|&k| volume[k] <= 0.0) {
        to[k] = hull(k).map_or(NONE, |h| to[h]);
    }
    of.iter_mut().for_each(|o| *o = to[*o as usize]);
    (of, bodies as usize)
}

/// How wide a triangle is as seen from a place: a whole ball around it is four times pi,
/// and it is less than nothing for one who sees it from behind [Van Oosterom and
/// Strackee 1983].
fn wide(from: V3, p: [V3; 3]) -> f32 {
    let [a, b, c] = p.map(|p| p - from);
    let [x, y, z] = [a, b, c].map(V3::len);
    2.0 * a.dot(b.cross(c)).atan2(x * y * z + a.dot(b) * z + b.dot(c) * x + c.dot(a) * y)
}

/// The shell that each triangle belongs to, and how many there are.
fn shells(skin: &Skin) -> (Vec<u32>, usize) {
    // One after the other, over sides that two triangles share.
    let (mut of, mut to) = (vec![NONE; skin.tri.len()], vec![]);
    let mut many: HashMap<[u32; 2], u32> = HashMap::new();
    for start in 0..of.len() {
        if of[start] != NONE {
            continue;
        }
        let own = to.len() as u32;
        to.push(own);
        let mut open = vec![start];
        of[start] = own;
        while let Some(t) = open.pop() {
            for k in 0..3 {
                match skin.over(t, k) {
                    Some(o) if of[o] == NONE => {
                        of[o] = own;
                        open.push(o);
                    }
                    Some(_) => (),
                    // All that share a side belong together, however many these are.
                    None => {
                        let ends = [skin.tri[t][(k + 1) % 3], skin.tri[t][(k + 2) % 3]];
                        let other = *many.entry([ends[0].min(ends[1]), ends[0].max(ends[1])]).or_insert(own);
                        let (a, b) = (to[other as usize], to[own as usize]);
                        to.iter_mut().filter(|to| **to == b).for_each(|to| *to = a);
                    }
                }
            }
        }
    }
    let mut names: Vec<u32> = to.clone();
    names.sort_unstable();
    names.dedup();
    let name = |k: u32| names.binary_search(&to[k as usize]).expect("each has a name") as u32;
    of.iter_mut().for_each(|o| *o = name(*o));
    (of, names.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::rounded_box;
    use crate::Mesh;
    use em_base::v3;

    #[test]
    fn bodies_are_told_from_their_holes() {
        let cube = |size: f32, at: V3, hole: bool| {
            let mut m = rounded_box(V3::splat(size), 0.0, 1);
            m.p.iter_mut().for_each(|p| *p += at);
            if hole {
                m.tri.iter_mut().for_each(|t| t.swap(1, 2));
            }
            m
        };
        let of = |all: &[Mesh]| {
            let mut m = Mesh::default();
            all.iter().for_each(|o| m.append(o));
            let (of, count) = bodies(&Skin::new(&m, 1e-5).unwrap());
            (of.chunks(12).map(|c| c.iter().fold(c[0], |a, b| if a == *b { a } else { 99 })).collect::<Vec<_>>(), count)
        };
        let up = |y: f32| v3(0.0, y, 0.0);
        // Two that run into each other.
        assert_eq!(of(&[cube(4.0, up(0.0), false), cube(4.0, v3(3.0, 1.0, 1.0), false)]), (vec![0, 1], 2));
        // Two that have a side in common count as one.
        assert_eq!(of(&[cube(4.0, up(0.0), false), cube(4.0, v3(4.0, 4.0, 0.0), false)]), (vec![0, 0], 1));
        // A hole, one more body in that, and one beside; the hole is said first.
        let all = [cube(8.0, up(1.0), true), cube(10.0, up(0.0), false), cube(2.0, up(2.0), false), cube(4.0, v3(20.0, 0.0, 0.0), false)];
        assert_eq!(of(&all), (vec![0, 0, 1, 2], 3));
        assert_eq!(of(&[cube(4.0, up(0.0), true), cube(4.0, v3(9.0, 0.0, 0.0), false)]), (vec![NONE, 0], 1));
    }
}
