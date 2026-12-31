//! A surface moved in by the wall, corner by corner: what is left out has its corners
//! where the body has them.
//!
//! A corner goes to the nearest place that lies as deep as the wall under each of its
//! own faces and no closer to any other, so an edge that is rounder than the wall is
//! thick becomes a sharp one. Where faces would have to part for that, or would turn
//! over or run through each other, there is no answer.

use super::crossing::crosses;
use super::pieces::{Facet, Pieces};
use super::skin::{borders, joined, whole, Skin, ROUND};
use super::Room;
use crate::fill::fill_turned;
use crate::mesh::Mesh;
use crate::profile::P2;
use em_base::V3;
use std::collections::HashMap;

/// Which way a plane looks, and how high it lies.
type Plane = (V3, f32);

/// How much thinner than asked a wall may be, and how much thicker, as shares of it.
const LESS: f32 = 1e-4;
const MORE: f32 = 0.05;
/// Along an edge that breaks inwards it is thicker: at most so many times.
const EDGE: f32 = 2.0;
/// No corner lies under more planes than so many.
const MOST: usize = 9;

/// What a wall leaves out of a body that is open where its `lid` is.
pub(super) fn room(skin: &Skin, lid: &[bool], wall: f32) -> Option<Room> {
    let bare = bare(skin, lid, wall);
    let (at, whose) = joined(&corners(skin, lid, &bare, wall)?, skin.slack);
    let moved = Moved { skin, wall, at, whose };
    let mut sides = moved.sides(lid, &bare)?;
    let tri: Vec<[u32; 3]> = sides.iter().map(|(t, _)| t.map(|i| moved.id(i))).collect();
    if tri.is_empty() || !skin.is_convex(MORE * wall) && crosses(&moved.at, &tri, 4.0 * skin.slack) {
        return None;
    }
    let mesh = skin.m;
    let mut m = Mesh { p: (0..mesh.p.len() as u32).map(|i| moved.at[moved.id(i) as usize]).collect(), n: mesh.n.clone(), uv: mesh.uv.clone(), ..Mesh::default() };
    let under = sides.iter().map(|s| s.1).collect();
    m.tri = sides.drain(..).map(|s| s.0).collect();
    if bare != lid {
        m.smooth(ROUND);
    }
    Some(Room { m, under, rim: moved.rim(lid)? })
}

/// The lid, and what is round about it more tightly than the wall is thick: there the
/// wall ends, and it says nothing about how thick that is.
fn bare(skin: &Skin, lid: &[bool], wall: f32) -> Vec<bool> {
    let mut bare = lid.to_vec();
    let mut open: Vec<usize> = (0..lid.len()).filter(|&t| lid[t]).collect();
    while let Some(t) = open.pop() {
        for (o, breaks) in skin.beside(t) {
            if breaks >= 0.0 && !bare[o] && !skin.reaches(o, wall, 1e-4) {
                bare[o] = true;
                open.push(o);
            }
        }
    }
    bare
}

/// Where each corner of the skin goes.
fn corners(skin: &Skin, lid: &[bool], bare: &[bool], wall: f32) -> Option<Vec<V3>> {
    let there: Vec<usize> = (0..bare.len()).filter(|&t| !bare[t]).collect();
    let facet = |&t: &usize| {
        // What cuts across something round is as far as its corners say.
        let low = (0..3).map(|k| skin.n[t].dot(skin.facing(t, k))).fold(1.0, f32::min);
        Facet { low: 1.0 / low, ..Facet::new(skin.places(t), skin.n[t]) }
    };
    let near = Pieces::new(there.iter().map(facet).collect(), skin.slack);
    let around = skin.around();
    let mut planes: Vec<Plane> = vec![];
    let mut to = Vec::with_capacity(skin.corners.len());
    for (i, &v) in skin.corners.iter().enumerate() {
        // By the wall under corner `k` of a face, seen from here.
        let below = |t: usize, k: usize| {
            let n = skin.facing(t, k);
            (n, if lid[t] { 0.0 } else { n.dot(skin.places(t)[k] - v) - wall })
        };
        let own = |&t: &u32| below(t as usize, skin.tri[t as usize].iter().position(|c| *c as usize == i).expect("it is around this corner"));
        planes.clear();
        let (mut d, mut others) = (V3::ZERO, false);
        // Where the wall ends it goes on as straight as it came there.
        let end = around[i].iter().all(|t| bare[*t as usize]);
        loop {
            let over = |p: &Plane| p.0.dot(d) - p.1;
            // The one of its own faces that it is least far under, or another one that
            // is still too close: the nearest of its corners tells how it lies there.
            let least = around[i].iter().filter(|t| lid[**t as usize] || !bare[**t as usize]).map(own).max_by(|a, b| over(a).total_cmp(&over(b)));
            let next = least.filter(|p| over(p) > skin.slack).or_else(|| {
                let found = near.nearest(v + d, if end { EDGE * wall } else { wall * (1.0 - LESS) - skin.slack })?;
                others = true;
                let (t, at) = (there[found.of as usize], v + d - found.way);
                let k = (0..3).min_by(|a, b| (skin.places(t)[*a] - at).len2().total_cmp(&(skin.places(t)[*b] - at).len2()))?;
                let flat = Some((skin.n[t], skin.n[t].dot(skin.places(t)[0] - v) - wall));
                Some(below(t, k)).filter(|p| over(p) > LESS * wall).or(flat.filter(|_| !end))
            });
            let Some(plane) = next else { break };
            planes.push(plane);
            d = under(&planes, skin.slack).filter(|_| planes.len() <= MOST)?;
        }
        if d.len() > wall * (1.0 + MORE) {
            near.nearest(v + d, wall * if others && !end { 1.0 + MORE } else { EDGE })?;
        }
        to.push(v + d);
    }
    Some(to)
}

/// The place nearest to here that lies under all of these planes, if there is one.
fn under(planes: &[Plane], slack: f32) -> Option<V3> {
    let mut best: Option<V3> = None;
    // It is here, or on one of them, or where two or three meet.
    let mut take = |p: V3| {
        if best.is_none_or(|b| p.len2() < b.len2()) && planes.iter().all(|(n, high)| n.dot(p) <= high + slack) {
            best = Some(p);
        }
    };
    take(V3::ZERO);
    for (i, &(a, high)) in planes.iter().enumerate() {
        take(a * high);
        for (j, &(b, high_b)) in planes[..i].iter().enumerate() {
            let (cos, along) = (a.dot(b), a.cross(b));
            let sin = along.len2();
            if sin < 1e-6 {
                continue;
            }
            take(a * ((high - cos * high_b) / sin) + b * ((high_b - cos * high) / sin));
            for &(c, high_c) in &planes[..j] {
                let det = along.dot(c);
                if det.abs() > 1e-4 {
                    take((b.cross(c) * high + c.cross(a) * high_b + along * high_c) / det);
                }
            }
        }
    }
    best
}

/// A skin whose corners have gone in.
struct Moved<'a> {
    skin: &'a Skin<'a>,
    wall: f32,
    /// The places where they are, and which of these each corner of the skin is at.
    at: Vec<V3>,
    whose: Vec<u32>,
}

impl Moved<'_> {
    /// The place of a corner of the mesh.
    fn id(&self, corner: u32) -> u32 {
        self.whose[self.skin.at[corner as usize] as usize]
    }

    fn mesh_corners(&self, t: usize) -> [u32; 3] {
        self.skin.m.tri[self.skin.of[t] as usize]
    }

    /// All triangles that are left, by corners of the mesh, each with the one of the
    /// skin that it lies under.
    fn sides(&self, lid: &[bool], bare: &[bool]) -> Option<Vec<([u32; 3], u32)>> {
        let mut all = vec![];
        let mut done = lid.to_vec();
        for t in 0..lid.len() {
            let ids = self.mesh_corners(t).map(|i| self.id(i));
            if done[t] || !whole(&ids) {
                continue;
            }
            let (to, n) = (ids.map(|i| self.at[i as usize]), self.skin.n[t]);
            let sides = [to[1] - to[0], to[2] - to[1], to[0] - to[2]];
            let high = sides[0].cross(-sides[2]) / sides.iter().map(|s| s.len()).fold(0.0, f32::max);
            if n.dot(high) < -2.0 * LESS * self.wall - 4.0 * self.skin.slack {
                self.filled(t, bare, &mut done, &mut all)?;
            } else if !bare[t] && high.len() > MORE * self.wall && self.deep(t) > MORE * self.wall {
                return None;
            }
        }
        all.extend((0..lid.len()).filter(|&t| !done[t]).map(|t| (self.mesh_corners(t), t as u32)));
        all.retain(|(t, _)| whole(&t.map(|i| self.id(i))));
        Some(all)
    }

    /// How much deeper than the wall a corner of a triangle went.
    fn deep(&self, t: usize) -> f32 {
        let (from, to) = (self.skin.places(t), self.mesh_corners(t).map(|i| self.at[self.id(i) as usize]));
        (0..3).map(|k| self.skin.n[t].dot(from[k] - to[k]) - self.wall).fold(0.0, f32::max)
    }

    /// The flat face that triangle `t` is a part of, filled anew: in one with holes
    /// that have grown not each triangle finds room.
    fn filled(&self, t: usize, bare: &[bool], done: &mut [bool], all: &mut Vec<([u32; 3], u32)>) -> Option<()> {
        let (skin, n) = (self.skin, self.skin.n[t]);
        let slot = |t: usize| skin.m.slot_of(skin.of[t] as usize);
        let (mut open, mut corner) = (vec![t], HashMap::new());
        let mut tri = vec![];
        done[t] = true;
        while let Some(o) = open.pop() {
            if bare[o] || self.deep(o) > 4.0 * skin.slack {
                return None;
            }
            let own = self.mesh_corners(o);
            own.iter().for_each(|&i| {
                corner.insert(self.id(i), i);
            });
            tri.push(own.map(|i| self.id(i)));
            for (o, _) in skin.beside(o).filter(|(o, breaks)| *breaks == 0.0 && slot(*o) == slot(t)) {
                if !std::mem::replace(&mut done[o], true) {
                    open.push(o);
                }
            }
        }
        let x = n.cross(if n.x.abs() < 0.7 { V3::X } else { V3::Y }).norm();
        let y = n.cross(x);
        let rings = borders(&tri);
        let flat: Vec<Vec<P2>> = rings.iter().map(|o| o.iter().map(|&i| self.at[i as usize]).map(|p| (p.dot(x), p.dot(y))).collect()).collect();
        let ids: Vec<u32> = rings.concat();
        all.extend(fill_turned(&flat).ok()?.iter().map(|f| (f.map(|i| corner[&ids[i as usize]]), t as u32)));
        Some(())
    }

    /// What is left of the lid: from its outline to where that went.
    fn rim(&self, lid: &[bool]) -> Option<Mesh> {
        let skin = self.skin;
        let mut m = Mesh::default();
        for t in (0..lid.len()).filter(|&t| lid[t]) {
            for k in (0..3).filter(|&k| skin.over(t, k).is_none_or(|o| !lid[o])) {
                let ends = [skin.tri[t][(k + 1) % 3], skin.tri[t][(k + 2) % 3]].map(|i| i as usize);
                let ([a, b], [c, d]) = (ends.map(|i| skin.corners[i]), ends.map(|i| self.at[self.whose[i] as usize]));
                let corners = [a, b, d, c].map(|p| m.push(p, V3::Y, [p.x, p.z]));
                for f in [[0, 1, 2], [0, 2, 3]] {
                    let [p, q, r] = f.map(|i| [a, b, d, c][i]);
                    let same = |p: V3, q: V3| (p - q).len2() < skin.slack * skin.slack;
                    if same(p, q) || same(q, r) || same(r, p) {
                        continue;
                    }
                    if (q - p).cross(r - p).y < -skin.slack * self.wall {
                        return None;
                    }
                    m.tri.push(f.map(|i| corners[i]));
                    m.slot.push(skin.m.slot_of(skin.of[t] as usize));
                }
            }
        }
        m.smooth(ROUND);
        Some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    #[test]
    fn a_place_under_planes_is_the_nearest_one() {
        let near = |planes: &[Plane], p: V3| assert!((under(planes, 1e-6).unwrap() - p).len() < 1e-5, "{:?}", under(planes, 1e-6));
        near(&[(V3::X, 1.0)], V3::ZERO);
        near(&[(V3::X, -1.0)], v3(-1.0, 0.0, 0.0));
        near(&[(V3::X, -1.0), (V3::Y, -2.0), (V3::X, -0.5)], v3(-1.0, -2.0, 0.0));
        near(&[(V3::X, -1.0), (V3::Y, -2.0), (V3::Z, -3.0)], v3(-1.0, -2.0, -3.0));
        // The third one is met by the corner of the others.
        near(&[(v3(1.0, 1.0, 0.0).norm(), -1.0), (V3::X, -1.0), (V3::Y, -1.0)], v3(-1.0, -1.0, 0.0));
        assert!(under(&[(V3::X, -1.0), (-V3::X, -1.0)], 1e-6).is_none());
    }
}
