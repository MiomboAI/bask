//! The faces of a net: one around every crossing, but flat ones in one piece.

use super::corners::{Corners, NONE};
use super::lines::Crossing;
use super::Body;
use crate::fill::fill_turned;
use crate::mesh::Mesh;
use crate::profile::P2;
use em_base::V3;
use std::collections::HashMap;

/// A border of a flat piece: corners in turn, with the piece on the left, and the
/// part whose surface it is.
struct Border {
    part: usize,
    corners: Vec<u32>,
}

/// Which way a flat piece faces and how far out it lies.
struct Plane {
    part: usize,
    way: V3,
    far: f32,
}

/// The mesh of a net whose corners have been put in place. `first` and `ways`
/// come from there. Or else the parts of which some flat piece has a border that
/// crosses itself.
pub(super) fn mesh(body: &impl Body, crossings: &[Crossing], corners: &Corners, first: &[u32], ways: &[V3]) -> Result<Mesh, u64> {
    let mut m = Mesh::default();
    // A corner is there once for every surface that meets in it.
    for (c, &f) in corners.all.iter().zip(first) {
        if f != NONE {
            debug_assert_eq!(f as usize, m.p.len());
            (0..c.parts.count_ones() as usize).for_each(|k| {
                m.push(c.p, ways[f as usize + k], [c.p.x, c.p.z]);
            });
        }
    }
    let vertex = |corner: u32, part: usize| {
        let before = corners.all[corner as usize].parts & ((1 << part) - 1);
        first[corner as usize] + before.count_ones()
    };
    // The slope of a function tells nothing of a face where it jumps. Such faces
    // have corners of their own, which face as they do.
    let mut own: HashMap<(u32, usize), u32> = HashMap::new();
    let mut face = |x: &Crossing, around: [u32; 4], m: &mut Mesh| {
        // A box in which the surface was not expected has no corner for it: what the body
        // has said of that box was wrong. Then there is a hole here.
        if around.contains(&NONE) {
            return;
        }
        // A box that is there twice has one corner.
        let mut v = [0; 4];
        let mut n = 0;
        for k in (0..4).filter(|&k| around[k] != around[(k + 1) % 4]) {
            v[n] = if x.jump {
                let p = corners.all[around[k] as usize].p;
                *own.entry((around[k], x.part)).or_insert_with(|| m.push(p, V3::ZERO, [p.x, p.z]))
            } else {
                vertex(around[k], x.part)
            };
            n += 1;
        }
        let long = |a: usize, b: usize| (m.p[v[a] as usize] - m.p[v[b] as usize]).len2();
        let tris: &[[usize; 3]] = match n {
            4 if long(0, 2) <= long(1, 3) => &[[0, 1, 2], [0, 2, 3]],
            4 => &[[0, 1, 3], [1, 2, 3]],
            3 => &[[0, 1, 2]],
            _ => &[],
        };
        let slot = body.slot(x.part);
        for t in tris.iter().map(|t| t.map(|k| v[k])) {
            if x.jump {
                let [a, b, c] = t.map(|k| m.p[k as usize]);
                t.iter().for_each(|&k| m.n[k as usize] += (b - a).cross(c - a));
            }
            m.tri.push(t);
            m.slot.push(slot);
        }
    };
    for (x, &[a, b, c, d]) in crossings.iter().zip(&corners.of).filter(|(x, _)| !x.flat) {
        face(x, if x.leaves { [a, b, c, d] } else { [d, c, b, a] }, &mut m);
    }
    // Gaps within boxes, from one corner to another. Where a ring was cut in two the sides
    // of that are the same, where it was cut in more a face is left between them.
    let mut within: Vec<(&Crossing, u32, u32)> = vec![];
    for &[a, b] in &corners.gaps {
        let corner = |(x, q): (u32, usize)| corners.of[x as usize][q];
        let beside = |(x, q): (u32, usize), on: bool| (x, crossings[x as usize].beside(q, on).0);
        let (x, over, back) = (&crossings[a.0 as usize], beside(a, true), beside(b, false));
        if x.flat {
            continue;
        }
        // The same gap may be there as seen from the other box.
        if corner(over) == corner(back) || x.cells[a.1] < x.cells[over.1] {
            face(x, [corner(a), corner(b), corner(back), corner(over)], &mut m);
        }
        match within.iter().position(|&(_, from, to)| (from, to) == (corner(a), corner(b))) {
            Some(same) => {
                within.swap_remove(same);
            }
            None => within.push((x, corner(b), corner(a))),
        }
    }
    while let Some((x, first, mut to)) = within.pop() {
        while let Some(k) = within.iter().position(|side| side.1 == to && to != first) {
            let next = within.swap_remove(k).2;
            face(x, [first, to, next, next], &mut m);
            to = next;
        }
    }
    own.values().for_each(|&v| m.n[v as usize] = m.n[v as usize].norm());
    flat(body, crossings, corners, first, &vertex, &mut m)?;
    // The corners of two boxes may have come to one place: between them there is no face.
    let apart = |t: &[u32; 3]| (0..3).all(|k| m.p[t[k] as usize] != m.p[t[(k + 1) % 3] as usize]);
    (m.tri, m.slot) = m.tri.iter().zip(&m.slot).filter(|(t, _)| apart(t)).unzip();
    if m.slot.iter().all(|&s| s == 0) {
        m.slot.clear();
    }
    Ok(m)
}

/// Fill the flat pieces between their borders.
fn flat(body: &impl Body, crossings: &[Crossing], corners: &Corners, first: &[u32], vertex: &impl Fn(u32, usize) -> u32, m: &mut Mesh) -> Result<(), u64> {
    // Borders in the same plane belong together: some lie within others.
    let mut planes: Vec<(Plane, Vec<Border>)> = vec![];
    let size = m.bounds().size().len();
    for b in borders(crossings, corners, first)? {
        let v = vertex(b.corners[0], b.part) as usize;
        let (way, far) = (m.n[v], m.n[v].dot(m.p[v]));
        let same = |p: &Plane| p.part == b.part && p.way.dot(way) > 0.99999 && (p.far - far).abs() < 1e-4 * size;
        match planes.iter_mut().find(|p| same(&p.0)) {
            Some(p) => p.1.push(b),
            None => planes.push((Plane { part: b.part, way, far }, vec![b])),
        }
    }
    let mut faults = 0;
    for (plane, borders) in planes {
        let up = (0..3).fold(0, |a, b| if plane.way[b].abs() > plane.way[a].abs() { b } else { a });
        let (u, v) = if plane.way[up] > 0.0 { ((up + 1) % 3, (up + 2) % 3) } else { ((up + 2) % 3, (up + 1) % 3) };
        let corner: Vec<u32> = borders.iter().flat_map(|b| b.corners.iter().map(|&c| vertex(c, b.part))).collect();
        let mut at = corner.iter().map(|&i| (m.p[i as usize][u], m.p[i as usize][v]));
        let loops: Vec<Vec<P2>> = borders.iter().map(|b| at.by_ref().take(b.corners.len()).collect()).collect();
        let Ok(tris) = fill_turned(&loops) else {
            faults |= 1 << plane.part;
            continue;
        };
        let slot = body.slot(plane.part);
        m.slot.extend(tris.iter().map(|_| slot));
        m.tri.extend(tris.into_iter().map(|t| t.map(|i| corner[i as usize])));
    }
    if faults == 0 { Ok(()) } else { Err(faults) }
}

/// The borders of all flat pieces. Corners that have no place, because they lie
/// on a straight edge, are left out.
fn borders(crossings: &[Crossing], corners: &Corners, first: &[u32]) -> Result<Vec<Border>, u64> {
    // Where in the list of all crossings around corners a flat piece ends.
    let mut ends: Vec<bool> = corners.edge.iter().zip(&corners.order).map(|(edge, &x)| *edge && crossings[x as usize].flat).collect();
    let mut out = vec![];
    for (k, c) in corners.all.iter().enumerate() {
        for start in c.around.clone() {
            if !ends[start] {
                continue;
            }
            let (mut corner, mut at, mut list) = (k as u32, start, vec![]);
            let part = crossings[corners.order[start] as usize].part;
            while std::mem::replace(&mut ends[at], false) {
                if first[corner as usize] != NONE {
                    list.push(corner);
                }
                // Along the edge to the next corner, and there on to the end.
                let x = corners.order[at];
                corner = corners.of[x as usize][crossings[x as usize].beside(corners.place_of(x, corner), true).0];
                if corner == NONE {
                    return Err(1 << part);
                }
                let around = corners.all[corner as usize].around.clone();
                let from = around.clone().position(|i| corners.order[i] == x).expect("a crossing is around the corners of its boxes");
                let mut on = around.clone().cycle().skip(from).take(around.len());
                at = on.find(|&i| ends[i] || i == start).ok_or(1u64 << part)?;
            }
            if list.len() > 2 {
                out.push(Border { part, corners: list });
            }
        }
    }
    Ok(out)
}
