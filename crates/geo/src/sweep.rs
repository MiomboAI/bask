//! An outline carried along a path: rails, gutters, picture frames, cables that
//! are not round.

use crate::mesh::Mesh;
use crate::profile::P2;
use crate::shapes::{columns, face, few, wound, CREASE};
use em_base::V3;
use std::f32::consts::PI;

/// A corner of the way sharper than one with this cosine of half its turn has no
/// mitre: that would be five times as long as the outline is wide.
const LEAST: f32 = 0.2;

/// Why an outline cannot go that way as it is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Fault {
    /// Hole so and so, counted from 1, runs into the outline or another one; 0 is
    /// an outline that crosses itself.
    Hole(usize),
    /// The path turns here so tightly that one side of the outline would go back.
    Bend(V3),
}

/// A straight piece of the way, and how the outline stands on it.
#[derive(Copy, Clone)]
struct Leg {
    way: V3,
    right: V3,
    up: V3,
}

impl Leg {
    /// The same, turned no more than it takes to go the way `to`.
    fn towards(&self, to: V3) -> Leg {
        let mean = self.way + to;
        let turned = |v: V3| v - mean * (to.dot(v) / (1.0 + self.way.dot(to)).max(1e-4));
        Leg { way: to, right: turned(self.right), up: turned(self.up) }
    }

    /// The same, turned about its way.
    fn rolled(&self, by: f32) -> Leg {
        let (s, c) = by.sin_cos();
        Leg { way: self.way, right: self.right * c + self.up * s, up: self.up * c - self.right * s }
    }

    fn at(&self, p: P2) -> V3 {
        self.right * p.0 + self.up * p.1
    }
}

/// What an outline with these holes in it goes through on its way along `path`,
/// whose numbers say how large it is there. It stands across the path, its y up
/// and its x to the right for one who goes along; where the path goes straight up
/// it lies as on the ground. It is not turned about the path. Corners are mitred,
/// and a path that ends where it begins has no ends. Points that a straight line
/// can stand for so that nothing lies farther than `off` from its place are left
/// out.
pub fn sweep(outline: &[P2], holes: &[Vec<P2>], path: &[(V3, f32)], off: f32) -> (Mesh, Option<Fault>) {
    let (mut m, loops) = (Mesh::default(), wound(outline, holes));
    let mut path: Vec<(V3, f32)> = path.to_vec();
    path.dedup_by(|b, a| (a.0 - b.0).len() < 1e-5);
    if loops[0].len() < 3 || path.len() < 2 {
        return (m, Some(Fault::Hole(0)));
    }
    let reach = outline.iter().map(|p| p.0.hypot(p.1)).fold(0.0, f32::max);
    if off > 0.0 {
        let way = |i: usize| (path[(i + 1).min(path.len() - 1)].0 - path[i.max(1) - 1].0).norm();
        let kept = few((0..path.len()).map(|i| (path[i].0, path[i].1 * reach, way(i))), off);
        path = kept.iter().map(|&i| path[i]).collect();
    }
    let n = path.len() - 1;
    // A formula comes back to where it began but for its last digits.
    let near = path.iter().fold(1e-4, |most: f32, p| most.max((p.0 - path[0].0).len() * 1e-6));
    let round = n > 2 && (path[0].0 - path[n].0).len() < near && (path[0].1 - path[n].1).abs() < 1e-4;
    if round {
        path[n] = path[0];
    }
    let legs = legs(&path, round);
    let long = |k: usize| (path[k + 1].0 - path[k].0).len();
    let growth = |k: usize| (path[k + 1].1 - path[k].1) / long(k);
    // The pieces of the way on both sides of a point.
    let beside = |i: usize| {
        let before = if i > 0 { Some(i - 1) } else { round.then_some(n - 1) };
        let after = if i < n { Some(i) } else { round.then_some(0) };
        before.into_iter().chain(after)
    };
    // How the surface goes on there, and how it grows: once where the way only
    // bends, else for either side.
    let sections = |i: usize| -> Vec<(Leg, f32)> {
        let own: Vec<(Leg, f32)> = beside(i).map(|k| (legs[k], growth(k))).collect();
        match own[..] {
            [(a, g), (b, h)] if a.way.dot(b.way) > CREASE.cos() => vec![(a.towards((a.way + b.way).norm()), 0.5 * (g + h))],
            _ => own,
        }
    };
    // The piece that goes on from a point, the direction half way between the two
    // there, and how much of the one is in the other: next to nothing where the way
    // turns back on itself.
    let half = |i: usize| {
        let leg = beside(i).last().map(|k| legs[k]).expect("every point has a piece beside it");
        let mean = beside(i).fold(V3::ZERO, |sum, k| sum + legs[k].way).norm();
        (leg, mean, leg.way.dot(mean))
    };
    // Where a point of the outline comes to lie: on the plane across that direction.
    let place = |i: usize, p: P2| {
        let (leg, mean, share) = half(i);
        let out = leg.at((p.0 * path[i].1, p.1 * path[i].1));
        path[i].0 + out - leg.way * (out.dot(mean) / share.max(LEAST))
    };
    let back = |i: usize| half(i).2 < LEAST || loops[0].iter().any(|&p| (place(i + 1, p) - place(i, p)).dot(legs[i].way) <= 0.0);
    let mut fault = (0..n).find(|&i| back(i)).map(|i| Fault::Bend(path[i].0));
    for o in &loops {
        let (columns, first) = columns(o);
        let (mut along, mut begin) = (0.0, 0);
        for i in 0..=n {
            let places: Vec<V3> = o.iter().map(|&p| place(i, p)).collect();
            for (side, (leg, growth)) in sections(i).into_iter().enumerate() {
                let end = m.p.len() as u32;
                let (mut arc, mut last) = (0.0, 0);
                for &(c, look) in &columns {
                    let p = o[c % o.len()];
                    if c > last {
                        arc += (p.0 - o[last].0).hypot(p.1 - o[last].1);
                        last = c;
                    }
                    // What grows leans back.
                    let n = leg.at(look) - leg.way * (growth * (p.0 * look.0 + p.1 * look.1));
                    m.push(places[c % o.len()], n.norm(), [arc, along]);
                }
                if side == 0 && i > 0 {
                    first.iter().for_each(|f| m.quad(begin + f, begin + f + 1, end + f + 1, end + f));
                }
                begin = end;
            }
            along += if i < n { long(i) } else { 0.0 };
        }
    }
    let (corners, lid, crossed) = face(loops);
    fault = crossed.map(Fault::Hole).or(fault);
    for (i, leg) in [(0, legs[0]), (n, legs[n - 1])].into_iter().filter(|_| !round) {
        let base = m.p.len() as u32;
        for p in &corners {
            m.push(place(i, *p), if i == 0 { -leg.way } else { leg.way }, [p.0, p.1]);
        }
        m.tri.extend(lid.iter().map(|t| t.map(|c| c + base)).map(|[a, b, c]| if i == 0 { [a, b, c] } else { [a, c, b] }));
    }
    (m, fault)
}

/// The straight pieces of a path. The outline stands upright on the first of them
/// and is carried on from there; where the path closes, what it has turned by on
/// the way is taken back bit by bit.
fn legs(path: &[(V3, f32)], round: bool) -> Vec<Leg> {
    let ways: Vec<V3> = path.windows(2).map(|w| (w[1].0 - w[0].0).norm()).collect();
    let way = ways[0];
    let right = if way.y.abs() < 0.999 { way.cross(V3::Y).norm() } else { (V3::X - way * way.x).norm() };
    let mut all = vec![Leg { way, right, up: right.cross(way) }];
    for &way in &ways[1..] {
        all.push(all[all.len() - 1].towards(way));
    }
    if round {
        let end = all[all.len() - 1].towards(way);
        let by = end.right.dot(all[0].up).atan2(end.right.dot(all[0].right));
        let by = if by.abs() > PI - 1e-3 { by.abs() } else { by };
        let whole: f32 = path.windows(2).map(|w| (w[1].0 - w[0].0).len()).sum();
        let mut gone = 0.0;
        for (leg, w) in all.iter_mut().zip(path.windows(2)) {
            *leg = leg.rolled(-by * gone / whole);
            gone += (w[1].0 - w[0].0).len();
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use em_base::v3;
    use std::f32::consts::TAU;

    fn block(w: f32, h: f32) -> Vec<P2> {
        vec![(-w, -h), (w, -h), (w, h), (-w, h)]
    }
    fn at(all: &[(f32, f32, f32)]) -> Vec<(V3, f32)> {
        all.iter().map(|&(x, y, z)| (v3(x, y, z), 1.0)).collect()
    }
    fn faces_out(m: &Mesh) -> bool {
        (0..m.tri.len()).all(|t| m.tri[t].iter().all(|&i| m.n[i as usize].dot(m.face_normal(t, 0.0).norm()) > 0.7))
    }

    #[test]
    fn it_fills_its_outline_times_the_way() {
        let hole = vec![(-0.2, -0.2), (0.2, -0.2), (0.2, 0.2), (-0.2, 0.2)];
        let coil: Vec<(V3, f32)> = (0..=200).map(|k| TAU * k as f32 / 50.0).map(|a| (v3(5.0 * a.cos(), 0.3 * a, 5.0 * a.sin()), 1.0)).collect();
        let long = 4.0 * TAU * (25.0f32 + 0.09).sqrt();
        for (name, holes, path, want) in [
            ("a rod", vec![], at(&[(0.0, 0.0, 0.0), (0.0, 9.0, 0.0)]), 4.0 * 9.0),
            // Corners are cut across, so nothing is there twice.
            ("a bent rail", vec![], at(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0), (10.0, 8.0, 0.0), (10.0, 8.0, 12.0)]), 4.0 * 30.0),
            ("a frame", vec![], at(&[(0.0, 0.0, 0.0), (20.0, 0.0, 0.0), (20.0, 0.0, 10.0), (0.0, 0.0, 10.0), (0.0, 0.0, 0.0)]), 4.0 * 60.0),
            ("a square pipe", vec![hole], at(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0), (10.0, 8.0, 0.0)]), (4.0 - 0.16) * 18.0),
            ("a coil", vec![], coil, 4.0 * long),
        ] {
            let (m, fault) = sweep(&block(1.0, 1.0), &holes, &path, 0.001);
            assert!(fault.is_none() && closed(&m) && faces_out(&m), "{name}: {fault:?}, closed: {}", closed(&m));
            assert!((volume(&m) / want - 1.0).abs() < 2e-3, "{name}: {} instead of {want}", volume(&m));
        }
        // What grows on the way is a piece of a pyramid.
        let (m, _) = sweep(&block(1.0, 1.0), &[], &[(V3::ZERO, 1.0), (v3(0.0, 0.0, -6.0), 2.0)], 0.0);
        assert!(closed(&m) && faces_out(&m) && (volume(&m) / (6.0 / 3.0 * (4.0 + 16.0 + 8.0)) - 1.0).abs() < 1e-4, "{}", volume(&m));
    }

    #[test]
    fn it_stands_upright_and_does_not_turn_about_its_way() {
        // Along x: y is up and x to the right, towards the eye.
        let step = [(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (0.0, 1.0)];
        let b = sweep(&step, &[], &at(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0)]), 0.0).0.bounds();
        assert!((b.lo - V3::ZERO).len() < 1e-5 && (b.hi - v3(10.0, 1.0, 3.0)).len() < 1e-5, "{b:?}");
        // Up, over and down again on the other side: it comes back as it went.
        let arch = at(&[(0.0, 0.0, 0.0), (0.0, 20.0, 0.0), (9.0, 20.0, 0.0), (9.0, 0.0, 0.0)]);
        let m = sweep(&block(1.0, 0.1), &[], &arch, 0.0).0;
        let foot = |x: f32| m.p.iter().filter(|p| p.y == 0.0 && (p.x - x).abs() < 2.0).fold((0.0, 0.0), |b: (f32, f32), p| (b.0.max((p.x - x).abs()), b.1.max(p.z.abs())));
        assert_eq!((foot(0.0), foot(9.0)), ((1.0, 0.1), (1.0, 0.1)));
        // A loop that leans over has no seam where it closes.
        let ring: Vec<(V3, f32)> = (0..=60).map(|k| TAU * (k % 60) as f32 / 60.0).map(|a| (v3(9.0 * a.cos(), 3.0 * (2.0 * a).sin(), 9.0 * a.sin()), 1.0)).collect();
        let (m, fault) = sweep(&block(1.0, 0.2), &[], &ring, 0.0);
        assert!(closed(&m) && fault.is_none());
        // Nor has one that comes back only nearly, as by a formula. One that comes back
        // narrower has two ends there.
        let ending = |off: f32, size: f32| sweep(&block(1.0, 0.2), &[], &[&ring[..60], &[(ring[0].0 + V3::splat(off), size)]].concat(), 0.0).0;
        assert_eq!(ending(5e-5, 1.0).p, m.p);
        assert!(closed(&ending(0.0, 0.5)));
    }

    #[test]
    fn a_way_too_narrow_for_it_is_told() {
        let sharp = at(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0), (10.5, 0.0, 0.5), (0.0, 0.0, 1.0)]);
        assert!(matches!(sweep(&block(2.0, 1.0), &[], &sharp, 0.0).1, Some(Fault::Bend(_))));
        let back = at(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0), (0.0, 0.0, 0.0)]);
        assert_eq!(sweep(&block(0.1, 0.1), &[], &back, 0.0).1, Some(Fault::Bend(v3(10.0, 0.0, 0.0))));
        let outside = vec![(3.0, 0.0), (4.0, 0.0), (4.0, 0.5)];
        assert_eq!(sweep(&block(1.0, 1.0), &[outside], &at(&[(0.0, 0.0, 0.0), (0.0, 0.0, 9.0)]), 0.0).1, Some(Fault::Hole(1)));
    }
}
