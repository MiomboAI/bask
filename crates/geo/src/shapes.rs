//! Mesh generators. All sizes are centimetres; objects stand on y = 0 and are
//! centred in x and z unless stated otherwise.

pub use crate::lathe::{lathe, turned};

use crate::fill::fill;
use crate::mesh::Mesh;
use crate::profile::{area, joined, pieces, thinned, triangulate, CLOSEST, P2};
use em_base::{v3, Xf, V3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Default crease angle: edges sharper than this stay sharp.
pub const CREASE: f32 = 0.7;

/// Sine and cosine after `i` of `seg` steps around; the last step ends
/// exactly where the first began.
pub(crate) fn turn(i: usize, seg: usize) -> (f32, f32) {
    (TAU * (i % seg) as f32 / seg as f32).sin_cos()
}

/// Where a surface looks along the edge between two strips of it that look to
/// `a` and `b` and are `wide`: one way where it only bends, and None where it
/// breaks. A strip much wider than its neighbour is a wall that a rounding
/// begins at, and flat up to there.
pub(crate) fn shared(a: P2, b: P2, wide: [f32; 2]) -> Option<P2> {
    const WALL: f32 = 4.0;
    if a.0 * b.0 + a.1 * b.1 < CREASE.cos() {
        return None;
    }
    let (x, z) = (a.0 + b.0, a.1 + b.1);
    Some(match wide {
        [first, second] if first > WALL * second => a,
        [first, second] if second > WALL * first => b,
        _ => (x / x.hypot(z), z / x.hypot(z)),
    })
}

/// Unit-topology sphere centred on the origin.
pub fn sphere(r: f32, seg: usize) -> Mesh {
    let rings = seg.max(4) / 2;
    let seg = seg.max(8);
    let mut m = Mesh::default();
    for j in 0..=rings {
        let th = PI * j as f32 / rings as f32;
        for i in 0..=seg {
            let (s, c) = turn(i, seg);
            let n = v3(th.sin() * c, th.cos(), th.sin() * s);
            m.push(n * r, n, [TAU * i as f32 / seg as f32 * r, (PI - th) * r]);
        }
    }
    let w = seg as u32 + 1;
    for j in 0..rings as u32 {
        for i in 0..seg as u32 {
            let a = j * w + i;
            if j > 0 {
                m.tri.push([a, a + 1, a + w + 1]);
            }
            if j + 1 < rings as u32 {
                m.tri.push([a, a + w + 1, a + w]);
            }
        }
    }
    m
}

/// Box of `size` standing on y = 0 with every edge rounded by `r`.
pub fn rounded_box(size: V3, r: f32, seg: usize) -> Mesh {
    let half = size * 0.5;
    let r = r.min(half.x.min(half.y).min(half.z)).max(0.0);
    let seg = if r > 0.0 { seg.max(1) } else { 0 };
    let inner = half - V3::splat(r);
    // Per axis: rounded strip, flat span, rounded strip.
    let steps: Vec<(f32, f32)> = {
        let arc = |i: usize| (FRAC_PI_2 * 0.5) * i as f32 / seg.max(1) as f32;
        let mut v: Vec<(f32, f32)> = (0..=seg).rev().map(|i| (-1.0, arc(i).tan())).collect();
        v.extend((0..=seg).map(|i| (1.0, arc(i).tan())));
        v
    };
    let mut m = Mesh::default();
    // Surface coordinates run along x (or z, on the ends) and up the walls.
    for (axis, ua, va) in [(0, 2, 1), (1, 0, 2), (2, 0, 1)] {
        let mirrored = axis < 2;
        for sign in [-1.0f32, 1.0] {
            let base = m.p.len() as u32;
            let w = steps.len() as u32;
            for &(sv, tv) in &steps {
                for &(su, tu) in &steps {
                    let mut dir = V3::ZERO;
                    dir[axis] = sign;
                    dir[ua] = su * tu;
                    dir[va] = sv * tv;
                    let dir = dir.norm();
                    let mut p = V3::ZERO;
                    p[axis] = sign * inner[axis];
                    p[ua] = su * inner[ua];
                    p[va] = sv * inner[va];
                    let p = p + dir * r;
                    m.push(p + v3(0.0, half.y, 0.0), dir, [p[ua] + half[ua], p[va] + half[va]]);
                }
            }
            for j in 0..w - 1 {
                for i in 0..w - 1 {
                    let a = base + j * w + i;
                    if (sign > 0.0) != mirrored {
                        m.quad(a, a + 1, a + w + 1, a + w);
                    } else {
                        m.quad(a, a + w, a + w + 1, a + 1);
                    }
                }
            }
        }
    }
    m
}

/// Flat rectangle in the xz plane, facing +y.
pub fn plane(w: f32, d: f32) -> Mesh {
    let mut m = Mesh::default();
    for (x, z) in [(-0.5, -0.5), (-0.5, 0.5), (0.5, 0.5), (0.5, -0.5)] {
        m.push(v3(x * w, 0.0, z * d), V3::Y, [(x + 0.5) * w, (z + 0.5) * d]);
    }
    m.quad(0, 1, 2, 3);
    m
}

/// Regular grid over `w` x `d`, facing +y. `h[j][i]` is the height at column
/// `i` of `nx + 1` (along x) and row `j` of `nz + 1` (along z).
pub fn height_grid(w: f32, d: f32, nx: usize, nz: usize, h: &[Vec<f32>]) -> Mesh {
    let mut m = Mesh::with_room((nx + 1) * (nz + 1), 2 * nx * nz);
    let (dx, dz) = (w / nx as f32, d / nz as f32);
    for j in 0..=nz {
        for i in 0..=nx {
            let g = |i: usize, j: usize| h[j.min(nz)][i.min(nx)];
            let sx = (g(i + 1, j) - g(i.saturating_sub(1), j)) / (dx * if i == 0 || i == nx { 1.0 } else { 2.0 });
            let sz = (g(i, j + 1) - g(i, j.saturating_sub(1))) / (dz * if j == 0 || j == nz { 1.0 } else { 2.0 });
            let (x, z) = ((i as f32 / nx as f32 - 0.5) * w, (j as f32 / nz as f32 - 0.5) * d);
            m.push(v3(x, h[j][i], z), v3(-sx, 1.0, -sz).norm(), [x, z]);
        }
    }
    let row = nx as u32 + 1;
    for j in 0..nz as u32 {
        for i in 0..nx as u32 {
            let a = j * row + i;
            m.quad(a, a + row, a + row + 1, a + 1);
        }
    }
    m
}

/// Tube of varying radius along a polyline, with rounded ends. `flat` is the
/// thickness of its section over the width; the wide side lies across the
/// plane the path bends in, as in the handle of a cup. Points of the path that
/// a straight line can stand for so that nothing lies farther than `off` from
/// where it should are left out.
pub fn tube(path: &[(V3, f32)], flat: f32, seg: usize, off: f32) -> Mesh {
    let mut m = Mesh::default();
    if path.len() < 2 {
        return m;
    }
    let seg = seg.max(5);
    let dir = |i: usize| (path[(i + 1).min(path.len() - 1)].0 - path[i.saturating_sub(1)].0).norm();
    let bend = (1..path.len()).fold(V3::ZERO, |s, i| s + dir(i - 1).cross(dir(i)));
    let across = [bend, dir(0).cross(V3::Y), V3::X].into_iter().find(|v| v.len2() > 1e-6);
    let mut side = across.expect("X is not zero");
    let mut along = 0.0;
    let all: Vec<Ring> = (0..path.len())
        .map(|i| {
            let way = dir(i);
            side = (side - way * side.dot(way)).norm(); // parallel transport
            along += (path[i].0 - path[i.saturating_sub(1)].0).len();
            Ring { at: path[i].0, r: path[i].1, way, side, along, lean: 0.0 }
        })
        .collect();
    let kept = if off > 0.0 { few(all.iter().map(|r| (r.at, r.r, r.way)), off) } else { (0..all.len()).collect() };
    // Half a ball at either end, as fine along the tube as around it.
    let caps = (seg / 4).clamp(2, 6);
    let cap = |end: &Ring, k: usize, on: f32| {
        let (s, c) = if k == caps { (1.0, 0.0) } else { (FRAC_PI_2 * k as f32 / caps as f32).sin_cos() };
        let reach = end.r * flat.min(1.0) * s * on;
        Ring { at: end.at + end.way * reach, r: end.r * c, along: end.along + reach, lean: s * on, ..*end }
    };
    let (first, last) = (all[0], all[all.len() - 1]);
    let mut rings: Vec<Ring> = (1..=caps).rev().map(|k| cap(&first, k, -1.0)).collect();
    rings.extend(kept.iter().map(|&i| all[i]));
    rings.extend((1..=caps).map(|k| cap(&last, k, 1.0)));
    let start = rings[0].along;
    for ring in &rings {
        let b = ring.way.cross(ring.side);
        for i in 0..=seg {
            let (sn, cs) = turn(i, seg);
            let out = (ring.side * (cs * flat) + b * sn).norm();
            let n = (out * (1.0 - ring.lean * ring.lean).max(0.0).sqrt() + ring.way * ring.lean).norm();
            m.push(ring.at + (ring.side * cs + b * (sn * flat)) * ring.r, n, [TAU * i as f32 / seg as f32 * ring.r, ring.along - start]);
        }
    }
    let w = seg as u32 + 1;
    for (k, pair) in (0..).zip(rings.windows(2)) {
        for a in (0..seg as u32).map(|i| k * w + i) {
            // At its tips a ring is a point.
            if pair[0].r > 0.0 {
                m.tri.push([a, a + 1, a + w + 1]);
            }
            if pair[1].r > 0.0 {
                m.tri.push([a, a + w + 1, a + w]);
            }
        }
    }
    m
}

/// A section of a tube: its middle and radius, where the tube goes there and
/// where its wide side lies, how far along it is, and how far the surface leans
/// ahead.
#[derive(Copy, Clone)]
struct Ring {
    at: V3,
    r: f32,
    way: V3,
    side: V3,
    along: f32,
    lean: f32,
}

/// Which sections can stand for all of them along a course, each given by its
/// middle, how far it reaches from there and where the course goes.
pub(crate) fn few(all: impl Iterator<Item = (V3, f32, V3)>, off: f32) -> Vec<usize> {
    // A place, a reach and how far the course has turned there: all have to fit,
    // the last one to a hundredth of a right angle.
    let (k, mut turned, mut last) = (off / 0.015, 0.0, None);
    let places: Vec<[f32; 5]> = all
        .map(|(at, r, way)| {
            let before: V3 = last.replace(way).unwrap_or(way);
            turned += before.cross(way).len().atan2(before.dot(way));
            [at.x, at.y, at.z, r, turned * k]
        })
        .collect();
    thinned(&places, off, |a, b| places[b][4] - places[a][4] < 0.8 * k)
}

/// Prism over a closed outline in the xz plane with holes in it, from y = 0
/// to `h`, all edges rounded by `r`, or by less where the outline is too narrow
/// for that. It is nowhere wider than its outline, and no hole is narrower.
/// One that is lower than nothing is flat.
pub fn extrude(outline: &[P2], holes: &[Vec<P2>], h: f32, r: f32) -> Mesh {
    pierced(outline, holes, h, r).mesh
}

/// Such a prism, and what became of what was asked for.
pub struct Prism {
    pub mesh: Mesh,
    /// Which of its holes is none, if there is one, counted from 1: it crosses the
    /// outline or another hole, or lies outside. 0 is an outline that crosses or
    /// touches itself.
    pub fault: Option<usize>,
    /// By how much its edges are rounded.
    pub round: f32,
}

/// The same with all that is known of it.
pub fn pierced(outline: &[P2], holes: &[Vec<P2>], h: f32, r: f32) -> Prism {
    sunk(outline, holes, &[], h, r)
}

/// Room for the head of a screw at the upper end of a hole.
#[derive(Copy, Clone, Debug)]
pub struct Seat {
    /// By how much it is wider than the hole, all round.
    pub by: f32,
    /// How far down it goes.
    pub deep: f32,
    /// It narrows to the hole on its way there. The rim of such a funnel is sharp.
    pub funnel: bool,
}

/// By how much the edges of such a body can be rounded, `r` at the most.
pub fn rounding(outline: &[P2], holes: &[Vec<P2>], seats: &[Option<Seat>], h: f32, r: f32) -> f32 {
    let loops = wound(outline, holes);
    if loops[0].len() < 3 { r } else { above(&loops, seats, h.max(0.0), r).1 }
}

/// These outlines at the upper end, where some are as wide as their seats, and by
/// how much the edges at both ends can be rounded.
fn above(loops: &[Vec<P2>], seats: &[Option<Seat>], h: f32, r: f32) -> (Vec<Vec<P2>>, f32) {
    let seat = |k: usize| k.checked_sub(1).and_then(|k| *seats.get(k)?);
    let upper: Vec<Vec<P2>> = loops.iter().enumerate().map(|(k, o)| seat(k).map_or_else(|| o.clone(), |s| within(o, s.by))).collect();
    let high = seats.iter().flatten().fold(h * 0.5, |high, s| high.min(h - s.deep).min(if s.funnel { h } else { s.deep }));
    let r = room(loops, r.min(high).max(0.0));
    let r = if seats.is_empty() { r } else { room(&upper, r) };
    (upper, r)
}

/// The same with a seat in those of the holes that are given one.
pub fn sunk(outline: &[P2], holes: &[Vec<P2>], seats: &[Option<Seat>], h: f32, r: f32) -> Prism {
    let mut m = Mesh::default();
    let h = h.max(0.0);
    let loops = wound(outline, holes);
    if loops[0].len() < 3 {
        return Prism { mesh: m, fault: Some(0), round: r };
    }
    let seat = |k: usize| k.checked_sub(1).and_then(|k| *seats.get(k)?);
    let (upper, r) = above(&loops, seats, h, r);
    for (k, (o, wide)) in loops.iter().zip(&upper).enumerate() {
        let Some(s) = seat(k) else {
            wall(&mut m, o, (0.0, r), (h, r));
            continue;
        };
        let foot = h - s.deep;
        wall(&mut m, o, (0.0, r), (foot, 0.0));
        rest(&mut m, o, wide, &s, foot);
        if !s.funnel {
            wall(&mut m, wide, (foot, 0.0), (h, r));
        }
    }
    let below = face(loops.iter().map(|o| within(o, r)).collect());
    let above = (!seats.is_empty()).then(|| {
        let rim = |(k, o): (usize, &Vec<P2>)| within(o, if seat(k).is_some_and(|s| s.funnel) { 0.0 } else { r });
        face(upper.iter().enumerate().map(rim).collect())
    });
    let above = above.as_ref().unwrap_or(&below);
    for (y, up, (face, tris, _)) in [(0.0, false, &below), (h, true, above)] {
        let first = m.p.len() as u32;
        for p in face {
            m.push(v3(p.0, y, p.1), if up { V3::Y } else { -V3::Y }, [p.0, p.1]);
        }
        m.tri.extend(tris.iter().map(|t| t.map(|i| i + first)).map(|[a, b, c]| if up { [a, c, b] } else { [a, b, c] }));
    }
    Prism { mesh: m, fault: below.2.or(above.2), round: r }
}

/// What lies within the first of these outlines and in none of the others: its
/// corners, its triangles, and which outline is at fault, if one is. What crosses
/// itself has no inside to speak of, but it can be cut up corner by corner.
pub(crate) fn face(mut loops: Vec<Vec<P2>>) -> (Vec<P2>, Vec<[u32; 3]>, Option<usize>) {
    match fill(&loops) {
        Ok(tris) => (loops.concat(), tris, None),
        Err(fault) => {
            loops.iter_mut().for_each(|o| o.dedup());
            let all = joined(&loops);
            let tris = triangulate(&all).into_iter().map(|[a, b, c]| [a, c, b]).collect();
            (all, tris, Some(fault))
        }
    }
}

/// An outline and the holes in it, counter-clockwise seen from above (+y towards
/// the eye, z down the page) and the holes the other way round, so that every edge
/// has the solid on its left.
pub(crate) fn wound(outline: &[P2], holes: &[Vec<P2>]) -> Vec<Vec<P2>> {
    let one = |o: &[P2], solid: bool| -> Vec<P2> {
        let mut o = distinct(o);
        if (area(&o) > 0.0) == solid {
            o.reverse();
        }
        o
    };
    let holes = holes.iter().map(|o| one(o, false)).filter(|o| o.len() > 2);
    [one(outline, true)].into_iter().chain(holes).collect()
}

/// An outline without the corners that stand where the next one does.
pub(crate) fn distinct(o: &[P2]) -> Vec<P2> {
    let apart = |i: &usize| {
        let (a, b) = (o[*i], o[(*i + 1) % o.len()]);
        (a.0 - b.0).hypot(a.1 - b.1) > 1e-7
    };
    (0..o.len()).filter(apart).map(|i| o[i]).collect()
}

/// The outline moved into the solid by `d`. Its sides stay parallel to what
/// they were; those that are too short for that vanish into the corner between
/// their neighbours. Point by point as before, and None if nothing is left.
fn inset(o: &[P2], d: f32) -> Option<Vec<P2>> {
    let n = o.len();
    let side = |i: usize| {
        let (a, b) = (o[i], o[(i + 1) % n]);
        let (x, z) = (b.0 - a.0, b.1 - a.1);
        let l = x.hypot(z);
        (l > 1e-7).then(|| Side { at: (a.0 + z / l * d, a.1 - x / l * d), way: (x / l, z / l) })
    };
    let sides: Vec<Option<Side>> = (0..n).map(side).collect();
    let mut left: Vec<usize> = (0..n).filter(|i| sides[*i].is_some()).collect();
    let line = |i: usize| sides[i].as_ref().expect("has a length");
    loop {
        let k = left.len();
        if k < 3 {
            return None;
        }
        let long = |j: &usize| {
            let (before, this, after) = (line(left[(*j + k - 1) % k]), line(left[*j]), line(left[(*j + 1) % k]));
            let (a, b) = (before.meets(this, d), this.meets(after, d));
            (b.0 - a.0) * this.way.0 + (b.1 - a.1) * this.way.1 > 0.0
        };
        let stay: Vec<usize> = (0..k).filter(long).map(|j| left[j]).collect();
        if stay.len() == k {
            break;
        }
        left = stay;
    }
    let corner = |i: usize| {
        // The sides next to it that are left.
        let next = left.partition_point(|&s| s < i);
        line(left[(next + left.len() - 1) % left.len()]).meets(line(left[next % left.len()]), d)
    };
    Some((0..n).map(corner).collect())
}

/// A side of an outline that has been moved: a point of it and its direction.
struct Side {
    at: P2,
    way: P2,
}

impl Side {
    /// The corner between it and the `next` one. One that points into the solid
    /// goes no farther ahead than twice the `d` that both have moved.
    fn meets(&self, next: &Side, d: f32) -> P2 {
        let (a, b) = (self.way, next.way);
        let turn = a.0 * b.1 - a.1 * b.0;
        let gap = (next.at.0 - self.at.0, next.at.1 - self.at.1);
        if turn.abs() < 1e-4 {
            // As good as one line.
            return next.at;
        }
        let k = (gap.0 * b.1 - gap.1 * b.0) / turn;
        let p = (self.at.0 + a.0 * k, self.at.1 + a.1 * k);
        // Where both sides began before they were moved.
        let from = (next.at.0 - b.1 * d, next.at.1 + b.0 * d);
        let (x, z) = (p.0 - from.0, p.1 - from.1);
        let far = x.hypot(z);
        let limit = if turn > 0.0 { 2.0 * d } else { f32::INFINITY };
        if far > limit { (from.0 + x * limit / far, from.1 + z * limit / far) } else { p }
    }
}

/// How far the outlines of a face can move into the solid, `r` at the most,
/// before they meet each other or themselves.
fn room(loops: &[Vec<P2>], r: f32) -> f32 {
    let fits = |d: f32| {
        let moved: Option<Vec<Vec<P2>>> = loops.iter().map(|o| inset(o, d)).collect();
        moved.is_some_and(|all| all.iter().zip(loops).all(|(m, o)| area(m) * area(o) > 0.0) && fill(&all).is_ok())
    };
    if r <= 0.0 || fits(r) {
        return r;
    }
    let (mut free, mut full) = (0.0, r);
    for _ in 0..10 {
        let d = (free + full) * 0.5;
        *(if fits(d) { &mut free } else { &mut full }) = d;
    }
    free * 0.95
}

/// The same where there is `room` for it.
fn within(o: &[P2], d: f32) -> Vec<P2> {
    if d > 0.0 { inset(o, d).unwrap_or_else(|| o.to_vec()) } else { o.to_vec() }
}

/// The columns of a wall over an outline: every side of it stands between two,
/// which are a corner of the outline and where the surface looks there. For each
/// side the first of its two comes back as well.
pub(crate) fn columns(o: &[P2]) -> (Vec<(usize, P2)>, Vec<u32>) {
    let n = o.len();
    let sides: Vec<(P2, f32)> = (0..n)
        .map(|i| {
            let (a, b) = (o[i], o[(i + 1) % n]);
            let l = (b.0 - a.0).hypot(b.1 - a.1);
            (((a.1 - b.1) / l, (b.0 - a.0) / l), l)
        })
        .collect();
    let common = |i: usize, k: usize| shared(sides[i].0, sides[k].0, [sides[i].1, sides[k].1]);
    let (mut columns, mut first) = (Vec::with_capacity(n + 1), Vec::with_capacity(n));
    for i in 0..n {
        let before = common((i + n - 1) % n, i);
        if i == 0 || before.is_none() {
            columns.push((i, before.unwrap_or(sides[i].0)));
        }
        first.push(columns.len() as u32 - 1);
        columns.push((i + 1, common(i, (i + 1) % n).unwrap_or(sides[i].0)));
    }
    (columns, first)
}

/// The side of a prism from one height to another, with its edge at each rounded
/// by as much as stands beside that.
fn wall(m: &mut Mesh, o: &[P2], from: (f32, f32), to: (f32, f32)) {
    let n = o.len();
    let (columns, first) = columns(o);
    // An edge, from the inset face out to the full outline. A tiny one needs fewer
    // steps, for no lens comes so close.
    let edge = |r: f32| -> Vec<(f32, Vec<P2>, f32, f32)> {
        let steps = if r > 0.0 { pieces(r, FRAC_PI_2, CLOSEST).clamp(2, 4) } else { 0 };
        let turns = (0..=steps).map(|k| if k == steps { (1.0, 0.0) } else { (FRAC_PI_2 * k as f32 / steps as f32).sin_cos() });
        turns.map(|(s, c)| (r * (1.0 - c), within(o, r * (1.0 - s)), s, c)).collect()
    };
    let low = edge(from.1);
    let high = if to.1 == from.1 { low.clone() } else { edge(to.1) };
    let mut rings: Vec<(f32, Vec<P2>, f32, f32)> = low.into_iter().map(|(y, o, side, up)| (from.0 + y, o, side, -up)).collect();
    rings.extend(high.into_iter().rev().map(|(y, o, side, up)| (to.0 - y, o, side, up)));
    let (base, row) = (m.p.len() as u32, columns.len() as u32);
    for (y, o, side, up) in &rings {
        let (mut arc, mut last) = (0.0, 0);
        for &(i, look) in &columns {
            let p = o[i % n];
            if i > last {
                arc += (p.0 - o[last].0).hypot(p.1 - o[last].1);
                last = i;
            }
            m.push(v3(p.0, *y, p.1), v3(look.0 * side, *up, look.1 * side), [arc, *y]);
        }
    }
    for (k, _) in rings.windows(2).enumerate().filter(|(_, w)| w[0].0 < w[1].0) {
        for i in &first {
            let a = base + k as u32 * row + i;
            m.quad(a, a + 1, a + row + 1, a + row);
        }
    }
}

/// What the head of a screw rests on: from the line of a hole at the height `foot` out
/// to the wider one of its seat.
fn rest(m: &mut Mesh, o: &[P2], wide: &[P2], s: &Seat, foot: f32) {
    let (columns, first) = columns(o);
    let rise = if s.funnel { s.deep } else { 0.0 };
    let l = rise.hypot(s.by);
    let (base, row) = (m.p.len() as u32, columns.len() as u32);
    for (o, y) in [(o, foot), (wide, foot + rise)] {
        for &(i, look) in &columns {
            let p = o[i % o.len()];
            m.push(v3(p.0, y, p.1), v3(look.0 * rise, s.by, look.1 * rise) * (1.0 / l), [p.0, p.1]);
        }
    }
    for i in &first {
        let a = base + i;
        m.quad(a, a + 1, a + row + 1, a + row);
    }
}

/// A strip `t` thick and `width` wide: `path` is its course in the xy plane,
/// its width lies along z. Ends and edges are rounded. Surface coordinates run
/// along the course and across it, 0 on the middle line.
pub fn band(path: &[P2], width: f32, t: f32) -> Mesh {
    let n = path.len();
    if n < 2 {
        return Mesh::default();
    }
    let across = |i: usize| {
        let (a, b) = (path[i], path[i + 1]);
        let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
        ((a.1 - b.1) / l, (b.0 - a.0) / l)
    };
    // At a corner both strips keep their thickness.
    let left = |i: usize| {
        let (u, v) = (across(i.max(1) - 1), across(i.min(n - 2)));
        let k = 1.0 / (1.0 + u.0 * v.0 + u.1 * v.1).max(0.3);
        ((u.0 + v.0) * k, (u.1 + v.1) * k)
    };
    let side = |i: usize, s: f32| {
        let m = left(i);
        (path[i].0 + m.0 * s * t * 0.5, path[i].1 + m.1 * s * t * 0.5)
    };
    // Along one side, around the end, back along the other.
    let end = |i: usize, s: f32| {
        let m = left(i);
        (1..6).map(move |k| {
            let (sn, cs) = (PI * k as f32 / 6.0).sin_cos();
            let (a, b) = (cs * s * t * 0.5, sn * s * t * 0.5);
            (path[i].0 + m.0 * a + m.1 * b, path[i].1 + m.1 * a - m.0 * b)
        })
    };
    let mut outline: Vec<(f32, f32)> = (0..n).map(|i| side(i, 1.0)).collect();
    outline.extend(end(n - 1, 1.0));
    outline.extend((0..n).rev().map(|i| side(i, -1.0)));
    outline.extend(end(0, -1.0));
    let mut m = extrude(&outline, &[], width, t * 0.3);
    // The prism's outline lies in xz and its height along y: swap the two.
    m.transform(&Xf { x: V3::X, y: V3::Z, z: V3::Y, o: v3(0.0, 0.0, -width * 0.5) });
    for (uv, p) in m.uv.iter_mut().zip(&m.p) {
        uv[1] = p.z;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};

    fn normals_face_out(m: &Mesh) {
        for t in 0..m.tri.len() {
            let f = m.face_normal(t, 0.0);
            if f.len() > 1e-6 {
                for i in m.tri[t] {
                    assert!(f.norm().dot(m.n[i as usize]) > 0.0, "triangle {t}");
                }
            }
        }
    }

    #[test]
    fn closed_shapes_have_the_right_volume_and_orientation() {
        let cases = [
            ("sphere", sphere(2.0, 96), 4.0 / 3.0 * PI * 8.0),
            ("box", rounded_box(v3(2.0, 3.0, 4.0), 0.0, 1), 24.0),
            ("cylinder", lathe(&[(0.0, 0.0), (1.0, 0.0), (1.0, 2.0), (0.0, 2.0)], 96), 2.0 * PI),
            ("prism", extrude(&[(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)], &[], 2.0, 0.0), 10.0),
            ("rounded prism", extrude(&[(0.0, 0.0), (0.0, 4.0), (4.0, 4.0), (4.0, 0.0)], &[], 2.0, 0.1), 32.0),
            (
                "plate with two holes",
                extrude(
                    &[(-3.0, -2.0), (3.0, -2.0), (3.0, 2.0), (-3.0, 2.0)],
                    &[vec![(-2.0, -1.0), (-1.0, -1.0), (-1.0, 1.0), (-2.0, 1.0)], vec![(1.0, -1.0), (1.0, 1.0), (2.0, 1.0), (2.0, -1.0)]],
                    0.5,
                    0.0,
                ),
                10.0,
            ),
            ("band", band(&[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)], 3.0, 0.1), 15.0 * 3.0 * 0.1),
            ("strap", tube(&[(V3::ZERO, 0.5), (v3(0.0, 40.0, 0.0), 0.5)], 0.3, 64, 0.0), PI * 0.25 * 0.3 * 40.2),
            ("tube", tube(&[(V3::ZERO, 0.5), (v3(0.0, 4.0, 0.0), 0.5)], 1.0, 64, 0.0), PI * 0.25 * 4.0 + 4.0 / 3.0 * PI * 0.125),
        ];
        for (name, m, want) in cases {
            let v = volume(&m);
            assert!((v - want).abs() < want * 0.02, "{name}: {v} vs {want}");
            normals_face_out(&m);
        }
        let b = rounded_box(v3(2.0, 3.0, 4.0), 0.3, 4);
        normals_face_out(&b);
        assert!((b.bounds().size() - v3(2.0, 3.0, 4.0)).len() < 1e-4);
    }

    /// The library may come to such sizes on its way.
    #[test]
    fn sizes_that_nothing_has_end_no_program() {
        let square = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        for odd in [-8.0, 0.0, f32::NAN, f32::INFINITY, -f32::INFINITY] {
            for (a, b) in [(odd, 1.0), (1.0, odd), (odd, odd)] {
                extrude(&square, &[round(b, 8)], a, b);
                rounded_box(v3(a, 1.0, b), b, 2);
                lathe(&[(0.0, 0.0), (a, 0.0), (a, b), (0.0, b)], 8);
                tube(&[(V3::ZERO, a), (v3(0.0, b, 0.0), 1.0)], b, 8, 0.0);
                band(&[(0.0, 0.0), (a, b)], a, b);
                sphere(a, 8);
            }
        }
        assert!(extrude(&square, &[], -8.0, 0.1).bounds().size().y == 0.0);
        assert!(band(&[(0.0, 0.0)], 1.0, 0.1).tri.is_empty());
    }

    /// Points of a circle.
    fn round(r: f32, n: usize) -> Vec<P2> {
        (0..n).map(|i| turn(i, n)).map(|(s, c)| (r * c, r * s)).collect()
    }

    #[test]
    fn a_rounded_edge_takes_off_and_adds_nothing() {
        let square = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)];
        for o in [square.to_vec(), square.iter().rev().copied().collect()] {
            let m = extrude(&o, &[round(2.0, 48)], 20.0, 3.0);
            assert!((m.bounds().size() - v3(20.0, 20.0, 20.0)).len() < 1e-3, "{:?}", m.bounds());
            // The faces are smaller by the rounding, the hole is wider there.
            let top = || m.p.iter().filter(|p| p.y > 19.999);
            assert!(top().all(|p| p.x.abs().max(p.z.abs()) < 7.001), "the rim goes outwards");
            assert!(m.p.iter().all(|p| p.x.hypot(p.z) > 1.99), "the hole is narrower than asked");
            assert!(top().all(|p| p.x.hypot(p.z) > 4.98), "its edge is not rounded");
            normals_face_out(&m);
        }
    }

    #[test]
    fn a_plate_has_as_many_holes_as_it_is_given() {
        let (plate, hole) = ([(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)], round(0.3, 24));
        let at = |k: usize, d: f32| hole.iter().map(|p| (p.0 + d * ((k % 20) as f32 + 0.5), p.1 + d * ((k / 20) as f32 + 0.5))).collect::<Vec<P2>>();
        let holes: Vec<Vec<P2>> = (0..400).map(|k| at(k, 1.0)).collect();
        let less = area(&hole).abs() * 0.5;
        for r in [0.0, 0.04] {
            let Prism { mesh: m, fault, .. } = pierced(&plate, &holes, 2.0, r);
            assert!(fault.is_none() && closed(&m));
            let want = 2.0 * (400.0 - 400.0 * less) - r * r * (1.0 - PI / 4.0) * 2.0 * (80.0 + 400.0 * TAU * 0.3);
            assert!((volume(&m) / want - 1.0).abs() < 1e-3, "{} of {want}", volume(&m));
            // Flat is flat up to the edge, and the walls stand upright.
            assert!(m.p.iter().zip(&m.n).filter(|(p, _)| p.y == 2.0).all(|(_, n)| n.y == 1.0 || r == 0.0 && n.y.abs() < 1e-6));
            normals_face_out(&m);
        }
        // The one that lies over its neighbour is told.
        let near = |k: usize| if k == 7 { hole.iter().map(|p| (p.0 + 7.0, p.1 + 0.5)).collect() } else { at(k, 1.0) };
        assert!(matches!(pierced(&plate, &(0..400).map(near).collect::<Vec<_>>(), 2.0, 0.0).fault, Some(7 | 8)));
    }

    #[test]
    fn a_hole_has_room_for_the_head_of_a_screw() {
        let plate = [(-3.0, -2.0), (3.0, -2.0), (3.0, 2.0), (-3.0, 2.0)];
        let at = |x: f32| round(0.5, 64).iter().map(|p| (p.0 + x, p.1)).collect::<Vec<P2>>();
        let (deep, flat) = (Seat { by: 0.4, deep: 0.3, funnel: false }, Seat { by: 0.4, deep: 0.4, funnel: true });
        for (seats, less) in [
            (vec![Some(deep), None], 0.25 * 0.7 + 0.81 * 0.3 + 0.25),
            (vec![None, Some(flat)], 0.25 + 0.25 * 0.6 + (0.81 + 0.45 + 0.25) / 3.0 * 0.4),
            (vec![Some(flat), Some(deep)], 0.25 * 0.6 + (0.81 + 0.45 + 0.25) / 3.0 * 0.4 + 0.25 * 0.7 + 0.81 * 0.3),
        ] {
            for r in [0.0, 0.05] {
                let Prism { mesh: m, fault, .. } = sunk(&plate, &[at(-1.5), at(1.5)], &seats, 1.0, r);
                assert!(fault.is_none() && closed(&m), "{seats:?} {r}");
                assert!((volume(&m) / (24.0 - PI * less) - 1.0).abs() < 4e-3, "{seats:?} {r}: {} of {}", volume(&m), 24.0 - PI * less);
                normals_face_out(&m);
            }
        }
        // Two seats that run into each other are told as holes are that do.
        assert!(matches!(sunk(&plate, &[at(-0.6), at(0.6)], &[Some(deep); 2], 1.0, 0.0).fault, Some(1 | 2)));
    }

    /// What is rounded by more than it has room for keeps its outline and does
    /// not turn inside out.
    #[test]
    fn a_narrow_shape_is_rounded_by_as_much_as_it_can_bear() {
        let stroke = [(0.0, 0.0), (10.0, 0.0), (10.0, 1.0), (1.0, 1.0), (1.0, 8.0), (0.0, 8.0)];
        let star: Vec<P2> = (0..10).map(|i| (turn(i, 10), if i % 2 == 0 { 5.0 } else { 2.0 })).map(|((s, c), r)| (r * c, r * s)).collect();
        // A corner in many short sides, as a curve has.
        let mut plate = vec![(0.0, 0.0), (8.0, 0.0), (8.0, 6.0)];
        plate.extend((0..=12).map(|i| turn(i, 48)).map(|(s, c)| (0.3 - 0.3 * s, 5.7 + 0.3 * c)));
        for (name, o) in [("stroke", stroke.to_vec()), ("star", star), ("plate", plate), ("disc", round(2.0, 64))] {
            let sharp = extrude(&o, &[], 4.0, 0.0);
            let m = extrude(&o, &[], 4.0, 2.0);
            let (b, s) = (m.bounds().size(), sharp.bounds().size());
            assert!((b - s).len() < 0.02 * s.len(), "{name}: {b:?} for {s:?}");
            let share = volume(&m) / volume(&sharp);
            assert!((0.5..0.995).contains(&share), "{name} keeps {share} of itself");
        }
    }
}
