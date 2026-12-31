//! Faces of a net that stand across an edge.
//!
//! Where all corners of a face lie on an edge it looks another way than the surface on either
//! side of that. Together with a face beside it it is divided the other way then, so that
//! the middle one of the three has a side of its own.

use crate::mesh::Mesh;
use em_base::V3;
use std::collections::HashMap;

/// Faces of a round surface look nearer than this to where their corners do.
const NEAR: f32 = 0.85;

/// How often all faces are gone over: of several in a row one can only be divided when the
/// next has been.
const ROUNDS: usize = 4;

/// Divide the faces that stand across an edge the other way, wherever that is better.
pub(super) fn divide(m: &mut Mesh) {
    let mut across: Vec<usize> = (0..m.tri.len()).filter(|&t| facing(m, m.tri[t]) < NEAR).collect();
    if across.is_empty() {
        return;
    }
    let mut near = vec![false; m.p.len()];
    across.iter().for_each(|&t| m.tri[t].iter().for_each(|&i| near[i as usize] = true));
    // The face on the left of every side around these.
    let mut left: HashMap<(u32, u32), usize> = HashMap::new();
    for (k, t) in m.tri.iter().enumerate().filter(|(_, t)| t.iter().any(|&i| near[i as usize])) {
        sides(*t).for_each(|side| _ = left.insert(side, k));
    }
    for _ in 0..ROUNDS {
        let before = across.len();
        across.retain(|&t| {
            let better = |(a, b): (u32, u32)| {
                let other = *left.get(&(b, a))?;
                let apex = |t: usize| m.tri[t].into_iter().find(|&i| i != a && i != b);
                let (c, d) = (apex(t)?, apex(other)?);
                // No side may be there twice.
                if c == d || left.contains_key(&(c, d)) || left.contains_key(&(d, c)) {
                    return None;
                }
                let least = |two: [[u32; 3]; 2]| facing(m, two[0]).min(facing(m, two[1]));
                let then = [[a, d, c], [d, b, c]];
                (least(then) > least([m.tri[t], m.tri[other]])).then_some((least(then), other, then, (a, b)))
            };
            let Some((_, other, then, (a, b))) = sides(m.tri[t]).filter_map(better).max_by(|a, b| a.0.total_cmp(&b.0)) else { return true };
            left.remove(&(a, b));
            left.remove(&(b, a));
            for (k, new) in [t, other].into_iter().zip(then) {
                sides(new).for_each(|side| _ = left.insert(side, k));
                m.tri[k] = new;
            }
            then.iter().any(|&t| facing(m, t) < NEAR)
        });
        if across.len() == before {
            break;
        }
    }
}

/// How far a face looks where its corners do: 1 if it does, -1 if it is turned over. Three
/// corners in a row look no way at all.
fn facing(m: &Mesh, t: [u32; 3]) -> f32 {
    let [a, b, c] = t.map(|i| m.p[i as usize]);
    let (face, longest) = ((b - a).cross(c - a), (b - a).len2().max((c - b).len2()).max((a - c).len2()));
    let way = t.iter().fold(V3::ZERO, |sum, &i| sum + m.n[i as usize]);
    if face.len2() > 1e-6 * longest * longest { face.norm().dot(way) / 3.0 } else { 0.0 }
}

fn sides(t: [u32; 3]) -> impl Iterator<Item = (u32, u32)> {
    (0..3).map(move |k| (t[k], t[(k + 1) % 3]))
}
