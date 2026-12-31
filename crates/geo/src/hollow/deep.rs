//! What lies deeper under a surface than a wall is thick, as a body by itself.
//!
//! It is given by distances, and `nets` puts a surface around it. It has an edge
//! wherever the surface breaks outwards, so each part of the net is the distance to
//! those pieces of the surface between which there is no such break.

use super::pieces::{Facet, Near, Pieces, Room as Space, Span};
use super::skin::{borders, joined, Skin, NONE, ROUND};
use super::{Fault, Room};
use crate::fill::fill_turned;
use crate::mesh::Mesh;
use crate::nets::{self, Asked, Body, GROUPS};
use crate::profile::P2;
use em_base::{v3, Aabb, Fx8, V3x8, LANES, V3};

/// Parts of the net besides the one that tells within from outside.
const MOST: usize = 63;
/// With more pieces than this a surface has a pattern on it.
const MANY: usize = 1000;
/// The slot of the top of what is left out.
const TOP: u8 = 1;

/// What a wall leaves out of a body, which is `open` at some height where its `lid` is.
pub(super) fn room(skin: &Skin, lid: &[bool], wall: f32, open: Option<f32>) -> Result<Room, Fault> {
    let (b, size) = (skin.m.bounds(), skin.m.bounds().size());
    let body = Hollow::new(skin, lid, wall, size.len(), open);
    // Within a body nobody comes close.
    let all = nets::surface(b, (size.max_comp() / 70.0).min(wall), &body);
    let mut m = all.part(|t| all.slot_of(t) != TOP);
    if m.tri.is_empty() {
        return Err(Fault::Full);
    }
    if Skin::new(&all, 0.01 * skin.slack).is_none() {
        return Err(Fault::Knot);
    }
    m.smooth(ROUND);
    let under = under(skin, &m, size.len());
    let rim = if open.is_some() { rim(skin, lid, &all.part(|t| all.slot_of(t) == TOP)).ok_or(Fault::Knot)? } else { Mesh::default() };
    Ok(Room { m, under, rim })
}

/// The triangle of the skin that is over each one of a room.
fn under(skin: &Skin, m: &Mesh, size: f32) -> Vec<u32> {
    let slot = &skin.m.slot;
    if slot.iter().all(|s| *s == slot[0]) {
        // It does not matter: all of it is made of one thing.
        return vec![0; m.tri.len()];
    }
    let all = Pieces::new(skin.facets(&vec![0; skin.tri.len()]), skin.slack);
    let middle = |t| m.corners(t, 0.0).into_iter().fold(V3::ZERO, |all, p| all + p * (1.0 / 3.0));
    (0..m.tri.len()).map(|t| all.nearest(middle(t), size).map_or(0, |n| n.of)).collect()
}

/// The level face that is left of a lid around the `cap` of what is within.
fn rim(skin: &Skin, lid: &[bool], cap: &Mesh) -> Option<Mesh> {
    let own: Vec<[u32; 3]> = skin.tri.iter().zip(lid).filter(|(_, lid)| **lid).map(|(t, _)| *t).collect();
    // Corners of the net may be close to each other, and each of them counts.
    let (at, whose) = joined(&cap.p, 0.01 * skin.slack);
    let less: Vec<[u32; 3]> = cap.tri.iter().map(|t| [t[0], t[2], t[1]].map(|i| whose[i as usize])).collect();
    let places = |tri: &[[u32; 3]], of: &[V3]| -> Vec<Vec<V3>> { borders(tri).iter().map(|o| o.iter().map(|&i| of[i as usize]).collect()).collect() };
    let rings = [places(&own, &skin.corners), places(&less, &at)].concat();
    let mut m = Mesh::default();
    rings.iter().flatten().for_each(|&p| {
        m.push(p, V3::Y, [p.x, p.z]);
    });
    m.tri = fill_turned(&rings.iter().map(|o| o.iter().map(|p| (p.z, p.x)).collect()).collect::<Vec<Vec<P2>>>()).ok()?;
    let first = lid.iter().position(|l| *l)?;
    m.slot = vec![skin.m.slot_of(skin.of[first] as usize); m.tri.len()];
    Some(m)
}

/// The nearest place of all pieces, and whether one is outside of the body.
struct Nearest {
    far: f32,
    way: V3,
    outside: bool,
}

/// All that lies farther than a wall from a surface, inside of it. Its parts are the
/// planes, the pieces and, if there are any of these, the surface of all of them.
struct Hollow {
    wall: f32,
    /// To what is farther than this it is as far as this.
    far: f32,
    /// How far numbers may be off.
    slack: f32,
    /// Faces with all of the body under them, moved in by the wall: which way they look
    /// and how high they lie.
    planes: Vec<(V3, f32)>,
    /// Where it is open, which is the last of these. Over that it goes on as it is there.
    top: Option<f32>,
    pieces: Vec<Pieces>,
    /// All of the body lies under each of its faces: a piece goes on over the surface
    /// as it does under it, for nothing there belongs to the body.
    convex: bool,
    /// The pieces have a pattern on them.
    rough: bool,
}

impl Hollow {
    fn new(skin: &Skin, lid: &[bool], wall: f32, size: f32, top: Option<f32>) -> Hollow {
        let (mut piece, count) = skin.pieces(wall);
        // The lid itself is not there, but what is round about it is.
        piece.iter_mut().zip(lid).filter(|(_, lid)| **lid).for_each(|(p, _)| *p = NONE);
        let facets = skin.facets(&piece);
        let mut all: Vec<Vec<usize>> = vec![vec![]; count];
        (0..facets.len()).filter(|&t| piece[t] != NONE).for_each(|t| all[piece[t] as usize].push(t));
        let (mut planes, mut round) = (vec![], vec![]);
        for these in all.iter().filter(|p| !p.is_empty()) {
            match skin.plane(these).filter(|_| planes.len() < MOST / 2) {
                Some((n, high)) => planes.push((n, high - wall)),
                None => round.push(these.iter().map(|&t| facets[t]).collect::<Vec<Facet>>()),
            }
        }
        planes.extend(top.map(|y| (V3::Y, y)));
        let rough = round.len() > MANY;
        let of = if rough { vec![0; round.len()] } else { parted(&round, wall, MOST - planes.len()) };
        let mut parts: Vec<Vec<Facet>> = vec![vec![]; of.iter().max().map_or(0, |k| k + 1)];
        round.iter().zip(of).for_each(|(p, k)| parts[k].extend(p));
        let slack = size * 1e-6;
        let pieces = parts.into_iter().map(|all| Pieces::new(all, slack)).collect();
        Hollow { wall, far: 2.0 * wall, slack, planes, top, pieces, convex: skin.is_convex(0.02 * wall), rough }
    }

    /// The nearest place of each piece no farther than `far`, and of all of them,
    /// however far that is.
    fn nearest(&self, p: V3, far: f32, each: &mut Vec<Option<Near>>) -> Nearest {
        each.clear();
        each.extend(self.pieces.iter().map(|piece| piece.nearest(p, far)));
        let nearer = |a: Option<(usize, Near)>, k: usize, b: Option<Near>| match (a, b) {
            (Some(a), Some(b)) if !a.1.yields(&b, self.slack) => Some(a),
            (a, b) => b.map(|b| (k, b)).or(a),
        };
        let near = each.iter().enumerate().fold(None, |a, (k, b)| nearer(a, k, *b));
        let deep = || (0..self.pieces.len()).fold(None, |a, k| nearer(a, k, self.pieces[k].nearest(p, a.map_or(f32::MAX.sqrt(), |a| a.1.far + self.slack))));
        // Some lines ask for a place that is no number, and that is nowhere.
        near.or_else(deep).map_or(Nearest { far: f32::MAX, way: V3::ZERO, outside: true }, |(k, n)| {
            let outside = self.over_faces(p, V3::ZERO) == Some(true) || self.pieces[k].is_outside(p, &n);
            Nearest { far: n.far, way: n.way, outside }
        })
    }

    /// Whether all of a box is over one of the faces that have the body under them, which
    /// are not among the pieces. Nothing if one of these runs through it.
    fn over_faces(&self, c: V3, half: V3) -> Option<bool> {
        let faces = &self.planes[..self.planes.len() - self.top.is_some() as usize];
        let high = |(n, high): &(V3, f32)| (n.dot(c) - high - self.wall, n.map(f32::abs).dot(half) + self.slack);
        let over = faces.iter().map(high).any(|(v, by)| v > by);
        (over || faces.iter().map(high).all(|(v, by)| v < -by)).then_some(over)
    }

    /// A place, or the one under it where the body ends.
    fn under(&self, p: V3) -> V3 {
        v3(p.x, self.top.map_or(p.y, |y| p.y.min(y - 4.0 * self.slack)), p.z)
    }

    /// How many times the way to a piece grows for one who goes away from it, within the
    /// body and outside.
    fn times(&self) -> [f32; 2] {
        [-1.0, if self.convex { 1.0 } else { -1.0 }]
    }
}

/// A part of the net for each piece: those whose hollows may meet have different ones,
/// as long as there are enough.
fn parted(pieces: &[Vec<Facet>], wall: f32, most: usize) -> Vec<usize> {
    let room = |p: &Vec<Facet>| {
        let mut b = Aabb::EMPTY;
        p.iter().flat_map(|f| f.p).for_each(|c| b.grow(c));
        b
    };
    let rooms: Vec<Aabb> = pieces.iter().map(room).collect();
    let meet = |a: &Aabb, b: &Aabb| (0..3).all(|k| a.lo[k] - 2.0 * wall < b.hi[k] && b.lo[k] - 2.0 * wall < a.hi[k]);
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&a, &b| rooms[b].size().len2().total_cmp(&rooms[a].size().len2()));
    let mut of = vec![0; pieces.len()];
    for (k, &p) in order.iter().enumerate() {
        let taken = order[..k].iter().filter(|&&o| meet(&rooms[p], &rooms[o])).fold(0u64, |all, &o| all | 1 << of[o]);
        of[p] = (0..most).find(|c| taken >> c & 1 == 0).unwrap_or(most - 1);
    }
    of
}

/// What one thread has at hand.
#[derive(Default)]
struct Memory {
    /// The nearest place of each piece.
    each: Vec<Option<Near>>,
    /// Least and most of each number for eight places side by side.
    lanes: Vec<[[f32; LANES]; 2]>,
}

impl Body for Hollow {
    type Memory = Memory;

    fn parts(&self) -> usize {
        self.planes.len() + self.pieces.len() + !self.pieces.is_empty() as usize
    }

    fn rough(&self) -> u64 {
        (self.rough as u64) << self.planes.len()
    }

    fn slot(&self, part: usize) -> u8 {
        if self.top.is_some() && part + 1 == self.planes.len() { TOP } else { 0 }
    }

    fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
        let hangs = ((1 << self.parts()) - 1) & !inside;
        if hangs & !maybe != 0 { (false, 0) } else { (hangs == 0, hangs) }
    }

    fn at(&self, memory: &mut Memory, asked: Asked, p: &[V3x8], out: &mut [Fx8]) {
        let numbers = if asked == Asked::Values { 1 } else { 4 };
        let Memory { each, lanes } = memory;
        lanes.resize(self.parts() * numbers, [[0.0; LANES]; 2]);
        for (g, p) in p.iter().enumerate() {
            for l in 0..LANES {
                let p = p.lane(l);
                let under = self.under(p);
                let all = self.nearest(under, self.far, each);
                let mut put = |k: usize, v: f32, s: V3| lanes[k * numbers..][..numbers].iter_mut().zip([v, s.x, s.y, s.z]).for_each(|(o, v)| o[0][l] = v);
                self.planes.iter().enumerate().for_each(|(k, (n, high))| put(k, n.dot(p) - high, *n));
                let level = if under == p { V3::ONE } else { v3(1.0, 0.0, 1.0) };
                let way = |way: V3, far: f32| way * level * (1.0 / far.max(1e-9));
                for (k, n) in each.iter().enumerate() {
                    let (times, far, way) = n.as_ref().map_or((-1.0, self.far, V3::ZERO), |n| (self.times()[(n.over > 0.0) as usize], n.far, way(n.way, n.far)));
                    put(self.planes.len() + k, self.wall + times * far, way * times);
                }
                if !each.is_empty() {
                    let side = if all.outside { 1.0 } else { -1.0 };
                    put(self.parts() - 1, all.far * side, way(all.way, all.far) * side);
                }
            }
            lanes.iter().enumerate().for_each(|(k, v)| out[k * GROUPS + g] = Fx8::from_array(v[0]));
        }
    }

    fn within(&self, memory: &mut Memory, asked: Asked, _: usize, b: &[[V3x8; 2]], out: &mut [[Fx8; 2]]) -> usize {
        let numbers = if asked == Asked::Values { 1 } else { 4 };
        let Memory { each, lanes } = memory;
        lanes.resize(self.parts() * numbers, [[0.0; LANES]; 2]);
        for (g, b) in b.iter().enumerate() {
            for l in 0..LANES {
                let [lo, hi] = b.map(|p| p.lane(l));
                let [low, high] = [self.under(lo), self.under(hi)];
                let room = Space { c: (low + high) * 0.5, half: (high - low) * 0.5 };
                let h = room.half.len() * 1.00001 + self.slack;
                let all = self.nearest(room.c, self.wall + h, each);
                let known = self.over_faces(room.c, room.half);
                let mut put = |k: usize, lo: f32, hi: f32| (lanes[k][0][l], lanes[k][1][l]) = (lo, hi);
                if asked == Asked::Values {
                    for (k, (n, high)) in self.planes.iter().enumerate() {
                        let (v, by) = (n.dot(lo + hi) * 0.5 - high, n.map(f32::abs).dot(hi - lo) * 0.5 + self.slack);
                        put(k, v - by, v + by);
                    }
                    for (k, n) in each.iter().enumerate() {
                        let (near, far) = n.map_or((self.wall + self.slack, self.far), |n| ((n.far - h).max(0.0), (n.far + h).min(self.far)));
                        // Over a face that has all of the body under it, it grows.
                        let over = self.convex && n.is_some_and(|n| n.over > -h);
                        put(self.planes.len() + k, self.wall - far, self.wall + if over { far } else { -near });
                    }
                    if !each.is_empty() {
                        // At those faces it changes sides without having been near.
                        let (lo, hi) = (all.far - h, all.far + h);
                        let (lo, hi) = if known.is_none() { (-hi, hi) } else if all.outside { (lo, hi) } else { (-hi, -lo) };
                        put(self.parts() - 1, lo, hi);
                    }
                    continue;
                }
                let mut span = |k: usize, s: Span| (0..3).for_each(|a| put(k * 4 + 1 + a, s.0[a], s.1[a]));
                // Over the top nothing changes with height.
                let level = |s: Span| if high == hi { s } else { s.or(Span(v3(s.0.x, 0.0, s.0.z), v3(s.1.x, 0.0, s.1.z))) };
                self.planes.iter().enumerate().for_each(|(k, (n, _))| span(k, Span(*n, *n)));
                // Only those that the box hangs on are looked at.
                for (k, n) in each.iter().enumerate() {
                    let own = n.map_or(Span::ALL, |n| self.pieces[k].slopes(room, n.far, self.times()));
                    let flat = n.is_some_and(|n| n.far + h > self.far);
                    span(self.planes.len() + k, level(if flat { own.or(Span(V3::ZERO, V3::ZERO)) } else { own }));
                }
                if !each.is_empty() {
                    // Any piece may be the nearest one somewhere in the box.
                    let these = || self.pieces.iter().fold(Span::NONE, |s, p| s.or(p.slopes(room, all.far, [-1.0, 1.0])));
                    span(self.parts() - 1, level(if all.far > h || known.is_none() { Span::ALL } else { these() }));
                }
            }
            lanes.iter().enumerate().for_each(|(k, v)| out[k * GROUPS + g] = v.map(Fx8::from_array));
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{extrude, lathe};
    use em_base::hash::{combine, unit};

    /// The net is closed only if what is said of a box is true of all places in it.
    #[test]
    fn what_is_said_of_a_box_is_true_within_it() {
        let hole = |x: f32| (0..24).map(|k| (std::f32::consts::TAU * k as f32 / 24.0).sin_cos()).map(|(s, c)| (x + c, s)).collect::<Vec<_>>();
        let plate = extrude(&[(-5.0, -3.0), (5.0, -3.0), (5.0, 3.0), (-5.0, 3.0)], &[hole(-1.2), hole(1.2)], 3.0, 0.0);
        let knob = lathe(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.6, 2.5), (0.6, 4.0), (2.0, 4.5), (2.0, 6.5), (0.0, 6.5)], 24);
        let mut count = 0;
        let mut rnd = || {
            count += 1;
            unit(combine(5, count))
        };
        for (m, top) in [(&plate, None), (&plate, Some(3.0)), (&knob, None), (&knob, Some(6.5))] {
            let b = m.bounds();
            let skin = Skin::new(m, 1e-4).unwrap();
            let lid: Vec<bool> = (0..skin.tri.len()).map(|t| top.is_some_and(|y| skin.places(t).iter().all(|p| p.y > y - 1e-4))).collect();
            let body = Hollow::new(&skin, &lid, 0.3, b.size().len(), top);
            let (mut memory, parts) = (Memory::default(), body.parts());
            let mut ask = |asked: Asked, lo: V3, hi: V3| {
                let mut out = vec![[Fx8::zero(); 2]; parts * 4 * GROUPS];
                body.within(&mut memory, asked, 0, &[[V3x8::splat(lo), V3x8::splat(hi)]], &mut out);
                move |k: usize| out[k * GROUPS].map(|v| v.lane(0))
            };
            for _ in 0..1500 {
                let half = V3::splat(3.0 * (-7.0 * rnd()).exp2()) * v3(0.3 + rnd(), 0.3 + rnd(), 0.3 + rnd());
                let c = b.lo + b.size() * v3(rnd(), rnd(), rnd());
                let (values, slopes) = (ask(Asked::Values, c - half, c + half), ask(Asked::Slopes, c - half, c + half));
                let some: [V3; LANES] = std::array::from_fn(|_| c + half * (v3(rnd(), rnd(), rnd()) * 2.0 - V3::ONE));
                let places = V3x8::from_lanes(|l| some[l]);
                let mut is = vec![Fx8::zero(); parts * 4 * GROUPS];
                body.at(&mut Memory::default(), Asked::Slopes, &[places], &mut is);
                for (part, l) in (0..parts).flat_map(|part| (0..LANES).map(move |l| (part, l))) {
                    let number = |k: usize| is[(part * 4 + k) * GROUPS].lane(l);
                    let [lo, hi] = values(part);
                    assert!(number(0) > lo - 1e-4 && number(0) < hi + 1e-4, "part {part} is {} at {:?}, not within {lo}..{hi}", number(0), places.lane(l));
                    // Only where it may end in the box, and not close to the surface: of two
                    // ways that are as long up to what numbers are off either one may be told.
                    let far = if part + 1 == parts { number(0).abs() } else { 0.3 - number(0) };
                    for k in (1..4).filter(|_| lo < 0.0 && hi >= 0.0 && far > 0.05) {
                        let [lo, hi] = slopes(part * 4 + k);
                        assert!(number(k) > lo - 0.02 && number(k) < hi + 0.02, "slope {k} of part {part} is {} at {:?}, not within {lo}..{hi}", number(k), places.lane(l));
                    }
                }
            }
        }
    }
}
