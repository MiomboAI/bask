//! Meshes of bodies that are given by formulas.
//!
//! A body is put together from parts, each inside where its function is
//! negative. Space is cut in two again and again until every box holds one edge
//! or corner of the body at most and nothing in it bends more than one would see
//! (`boxes`). Lines at which boxes meet run through the surface here and there
//! (`lines`). Around each of these crossings goes a face [Ju and others 2002],
//! whose corners lie in the boxes (`corners`): one for every sheet of the surface
//! that a box holds, so that both sides of a thin wall are there however large
//! the box. They sit where surfaces meet, so edges are sharp. Flat faces come out
//! in one piece (`faces`).

mod across;
mod boxes;
mod corners;
mod faces;
mod lines;

use crate::mesh::Mesh;
use corners::Corners;
use em_base::{Aabb, Fx8, V3x8, V3};

/// Most groups of eight points or boxes that a body is asked about at once.
pub const GROUPS: usize = 8;

/// What a body is asked about its parts.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Asked {
    /// One number for each part: its value.
    Values,
    /// Four for each: its value, and its slopes along the axes.
    Slopes,
}

/// A body made of up to 64 parts. The surface of a part has no edges, or none
/// that show.
pub trait Body: Sync {
    /// Working memory of one thread.
    type Memory: Default;
    fn parts(&self) -> usize;
    /// Parts with a pattern on them, which may be finer than any net; a bit for
    /// each.
    fn rough(&self) -> u64;
    /// Nanoseconds that it takes at one point.
    fn time(&self) -> f32 {
        0.0
    }
    /// The slot of the faces that a part makes.
    fn slot(&self, part: usize) -> u8;
    /// What is known of a place that is inside of some parts and may be inside
    /// of others: whether it belongs to the body even if it is in none of these,
    /// and on which of them that still hangs.
    fn known(&self, inside: u64, maybe: u64) -> (bool, u64);
    /// From here on this memory is only asked for these parts, if it is asked for this. What
    /// comes out for others may be anything.
    fn only(&self, _: &mut Self::Memory, _: Asked, _parts: u64) {}
    /// Number `k` of what is asked at the points `p[g]` goes to
    /// `out[k * GROUPS + g]`.
    fn at(&self, m: &mut Self::Memory, asked: Asked, p: &[V3x8], out: &mut [Fx8]);
    /// The least and the most that number `k` can be anywhere in the boxes
    /// between the points `b[g]` goes to `out[k * GROUPS + g]`. No value at a
    /// point of the box may lie outside of that. Where a function jumps within a
    /// box there may be several cases, one for either side; `case` is the one
    /// that is meant, and how many there are comes back.
    fn within(&self, m: &mut Self::Memory, asked: Asked, case: usize, b: &[[V3x8; 2]], out: &mut [[Fx8; 2]]) -> usize;
}

/// The numbers of the parts in a set.
fn bits(set: u64) -> impl Iterator<Item = usize> + Clone {
    let next = |s: u64| (s != 0).then_some(s);
    std::iter::successors(next(set), move |s| next(s & (s - 1))).map(|s| s.trailing_zeros() as usize)
}

/// How far a face may lie off the surface if boxes of size 1 will do, and how far the
/// surface may turn from one of its corners to the next: hardly, or as far as that of
/// something round with twelve sides, which has them for all to see.
const OFF: f32 = 0.08;
const TURN: f32 = 0.12;
const ANY: f32 = 0.5;

/// How closely a net follows a body.
#[derive(Copy, Clone)]
struct Detail {
    /// Diagonal of all that is looked at.
    room: f32,
    /// Boxes as small as this will do where nothing is known of a surface.
    res: f32,
    /// None are smaller than this.
    least: f32,
    /// With more than this at once that are smaller than `res` no more will come of it:
    /// what the body says of itself is too loose. From then on `res` will do.
    many: usize,
    /// Most boxes at once: with more there is no room for the mesh either.
    most: usize,
    /// Most that a face may lie off the surface.
    off: f32,
    /// Most that the surface may turn from one corner to the next.
    turn: f32,
}

/// The mesh of a body that lies in `b`. What is finer than `res` need not be
/// seen, unless it is a wall: walls are found down to a sixteenth of that.
/// It is closed if what the body says of boxes and of the points in them agrees.
/// One that would come to more than a mesh may have is not finished first.
pub fn surface(b: Aabb, res: f32, body: &impl Body) -> Mesh {
    net(b, res, OFF * res, TURN, body)
}

/// The same for a single look, for which a face may lie `leeway` off the surface, and
/// the surface may turn much. Nothing smaller than `res` need be seen.
pub fn glanced(b: Aabb, res: f32, leeway: f32, body: &impl Body) -> Mesh {
    // Faces reach from box to box, and so up to twice as far off as one box tells.
    net(b, res, 0.5 * leeway, ANY, body)
}

fn net(b: Aabb, res: f32, off: f32, turn: f32, body: &impl Body) -> Mesh {
    let size = b.size();
    // The sides of the body must not lie on those of the first box.
    let half = size * 0.5 + V3::splat(0.02 * size.max_comp());
    // A pattern gets boxes of one size: half of half of the first one, and so on,
    // is what has been asked for.
    let half = if body.rough() == 0 { half } else { half.map(|h| res * 0.5 * (2.0 * h / res).log2().ceil().exp2()) };
    let root = Aabb::new(b.center() - half, b.center() + half);
    let detail = Detail { room: root.size().len(), res, least: res / 16.0, many: 1 << 18, most: 1 << 23, off, turn };
    let Some((nodes, mut cells)) = boxes::cut(body, root, &detail) else { return Mesh::full() };
    loop {
        // Parts that are flat wherever there is something of them.
        let plain = cells.iter().fold(u64::MAX, |all, c| all & !(c.parts & !c.flat));
        let crossings = lines::crossings(body, root, &nodes, &cells, plain);
        let mut corners = Corners::new(body, &crossings, &cells, plain);
        let (first, ways) = corners.place(body, &crossings, &cells);
        match faces::mesh(body, &crossings, &corners, &first, &ways) {
            Ok(mut m) => {
                // What is rough looks many ways between one corner and the next.
                if body.rough() == 0 {
                    across::divide(&mut m);
                }
                return m;
            }
            // A flat piece that cannot be had in one is put together like any other.
            Err(parts) => cells.iter_mut().for_each(|c| (c.flat, c.quiet) = (c.flat & !parts, c.quiet && c.parts & parts == 0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use em_base::{hash::Rng, v3, LANES};
    use std::f32::consts::PI;

    /// Inside where its function is negative.
    #[derive(Clone, Debug)]
    pub(super) enum Part {
        /// Closer than this to a place, going only by the axes that are picked: a
        /// ball, or a rod.
        Round(V3, V3, f32),
        /// The same turned inside out.
        Hole(V3, V3, f32),
        /// Not as far this way.
        Below(V3, f32),
        /// Both of two that meet at a right angle, with an arc of this radius from the
        /// surface of one to that of the other.
        Arc(Box<[Part; 2]>, f32),
        /// One that can say nothing of its slopes in a box.
        Vague(Box<Part>),
    }

    pub(super) struct Mix {
        pub parts: Vec<Part>,
        /// Whether what is inside of these parts belongs to the body.
        pub is: Box<dyn Fn(u64) -> bool + Sync>,
    }

    type Span = [Fx8; 2];

    impl Part {
        /// Its value and its slopes in a box, or at a point.
        fn within(&self, [lo, hi]: [V3x8; 2]) -> [Span; 4] {
            let one = |v: f32| [Fx8::splat(v); 2];
            match self {
                Part::Below(way, far) => {
                    let ends = |a: usize| if way[a] < 0.0 { [axis(hi, a), axis(lo, a)] } else { [axis(lo, a), axis(hi, a)] };
                    let value = [0, 1].map(|end| (0..3).fold(Fx8::splat(-far), |s, a| s + ends(a)[end] * way[a]));
                    [value, one(way.x), one(way.y), one(way.z)]
                }
                Part::Round(at, by, r) | Part::Hole(at, by, r) => {
                    let to: [Span; 3] = [0, 1, 2].map(|a| [(axis(lo, a) - at[a]) * by[a], (axis(hi, a) - at[a]) * by[a]]);
                    let least = |s: Span| s[0].max(-s[1]).max(Fx8::zero());
                    let most = |s: Span| s[1].max(-s[0]);
                    let far = |by: &dyn Fn(Span) -> Fx8| to.iter().fold(Fx8::zero(), |sum, s| sum + by(*s) * by(*s)).sqrt();
                    let (near, off) = (far(&least), far(&most));
                    let slope = |s: Span| {
                        let all = [s[0] / near, s[0] / off, s[1] / near, s[1] / off];
                        let known = near.gt(Fx8::splat(1e-6));
                        let end = |f: fn(Fx8, Fx8) -> Fx8, or: f32| known.select(all[1..].iter().fold(all[0], |a, b| f(a, *b)), Fx8::splat(or));
                        [end(Fx8::min, -1.0), end(Fx8::max, 1.0)]
                    };
                    let all = [[near - *r, off - *r], slope(to[0]), slope(to[1]), slope(to[2])];
                    if matches!(self, Part::Hole(..)) { all.map(|[lo, hi]| [-hi, -lo]) } else { all }
                }
                Part::Arc(two, r) => {
                    let two = [0, 1].map(|k| two[k].within([lo, hi]));
                    let [a, b] = [0, 1].map(|k| two[k][0].map(|v| (v + *r).max(Fx8::zero())));
                    let far = |a: Fx8, b: Fx8| (a * a + b * b).sqrt();
                    // The share of a slope rises with its own side and falls with the other.
                    let share = |a: Fx8, b: Fx8| a / far(a, b).max(Fx8::splat(1e-9));
                    let shares = [[share(a[0], b[1]), share(a[1], b[0])], [share(b[0], a[1]), share(b[1], a[0])]];
                    let along = |axis: usize| {
                        let one = |k: usize| {
                            let ([s, t], [m, n]) = (shares[k], two[k][axis]);
                            [(s * m).min(t * m), (s * n).max(t * n)]
                        };
                        [one(0)[0] + one(1)[0], one(0)[1] + one(1)[1]]
                    };
                    [[far(a[0], b[0]) - *r, far(a[1], b[1]) - *r], along(1), along(2), along(3)]
                }
                Part::Vague(part) => {
                    let ([value, x, y, z], point) = (part.within([lo, hi]), !hi.x.gt(lo.x));
                    let any = |[a, b]: Span| [point.select(a, Fx8::splat(-1e3)), point.select(b, Fx8::splat(1e3))];
                    [value, any(x), any(y), any(z)]
                }
            }
        }
    }

    fn axis(v: V3x8, a: usize) -> Fx8 {
        [v.x, v.y, v.z][a]
    }

    impl Body for Mix {
        type Memory = ();
        fn parts(&self) -> usize {
            self.parts.len()
        }
        fn rough(&self) -> u64 {
            0
        }
        fn slot(&self, part: usize) -> u8 {
            matches!(self.parts[part], Part::Below(..)) as u8
        }
        fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
            let (mut hangs, mut some) = (0, maybe);
            loop {
                let now = (self.is)(inside | some);
                bits(maybe & !hangs).filter(|&k| (self.is)((inside | some) ^ 1 << k) != now).for_each(|k| hangs |= 1 << k);
                if some == 0 || hangs == maybe {
                    return ((self.is)(inside), hangs);
                }
                some = (some - 1) & maybe;
            }
        }
        fn at(&self, _: &mut (), asked: Asked, p: &[V3x8], out: &mut [Fx8]) {
            let mut all = vec![[Fx8::zero(); 2]; out.len()];
            self.within(&mut (), asked, 0, &p.iter().map(|p| [*p, *p]).collect::<Vec<_>>(), &mut all);
            out.iter_mut().zip(all).for_each(|(o, a)| *o = a[0]);
        }
        fn within(&self, _: &mut (), asked: Asked, _: usize, b: &[[V3x8; 2]], out: &mut [Span]) -> usize {
            let each = if asked == Asked::Values { 1 } else { 4 };
            for (k, part) in self.parts.iter().enumerate() {
                for (g, b) in b.iter().enumerate() {
                    part.within(*b)[..each].iter().enumerate().for_each(|(c, v)| out[(k * each + c) * GROUPS + g] = *v);
                }
            }
            1
        }
    }

    /// What lies in all of these.
    fn all(parts: Vec<Part>) -> Mix {
        let every = (1 << parts.len()) - 1;
        Mix { parts, is: Box::new(move |s| s == every) }
    }

    /// The six sides of a block.
    fn block(lo: V3, hi: V3) -> Vec<Part> {
        let ways = [v3(1.0, 0.0, 0.0), V3::Y, v3(0.0, 0.0, 1.0)];
        ways.into_iter().zip(0..).flat_map(|(w, a)| [Part::Below(w, hi[a]), Part::Below(-w, -lo[a])]).collect()
    }

    const ALL: V3 = V3::ONE;
    const UPRIGHT: V3 = V3 { x: 1.0, y: 0.0, z: 1.0 };

    fn around(size: f32) -> Aabb {
        Aabb::new(V3::splat(-size), V3::splat(size))
    }

    #[test]
    fn a_ball_is_round_and_faces_out() {
        let m = surface(around(1.0), 0.05, &all(vec![Part::Round(V3::ZERO, ALL, 1.0)]));
        assert!((1000..4000).contains(&m.tri.len()), "{}", m.tri.len());
        for (p, n) in m.p.iter().zip(&m.n) {
            assert!((p.len() - 1.0).abs() < 1e-5 && n.dot(p.norm()) > 0.99999);
        }
        assert!((0..m.tri.len()).all(|t| m.face_normal(t, 0.0).dot(m.p[m.tri[t][0] as usize]) > 0.0));
        assert!(closed(&m) && m.slot.is_empty());
        assert!((volume(&m) / (4.0 / 3.0 * PI) - 1.0).abs() < 0.01, "{}", volume(&m));
    }

    #[test]
    fn a_cut_is_flat_with_a_sharp_edge_and_its_own_slot() {
        let m = surface(around(1.0), 0.05, &all(vec![Part::Round(V3::ZERO, ALL, 1.0), Part::Below(v3(0.0, 0.6, 0.8), 0.3)]));
        let high = |p: V3| p.dot(v3(0.0, 0.6, 0.8)) - 0.3;
        for (t, tri) in m.tri.iter().enumerate() {
            for p in tri.map(|i| m.p[i as usize]) {
                let off = if m.slot_of(t) == 0 { [p.len() - 1.0, high(p).max(0.0)] } else { [high(p), (p.len() - 1.0).max(0.0)] };
                assert!(off.iter().all(|v| v.abs() < 1e-5), "{p:?}: {off:?}");
            }
        }
        let cap = PI * 0.49 * (3.0 - 0.7) / 3.0;
        assert!(closed(&m) && (volume(&m) / (4.0 / 3.0 * PI - cap) - 1.0).abs() < 0.01, "{}", volume(&m));
    }

    #[test]
    fn a_flat_face_comes_in_one_piece() {
        let (lo, hi) = (v3(-3.0, 0.0, -2.0), v3(3.0, 0.7, 2.0));
        let body = |more: &[Part]| all([block(lo, hi), more.to_vec()].concat());
        // Nothing but its twelve triangles.
        let m = surface(around(3.0), 0.04, &body(&[]));
        assert!(m.tri.len() == 12 && closed(&m) && (volume(&m) - 16.8).abs() < 1e-3, "{} {}", m.tri.len(), volume(&m));
        // Every corner around a hole has two on its wall and two on the faces.
        let m = surface(around(3.0), 0.04, &body(&[Part::Hole(v3(1.0, 0.0, 0.3), UPRIGHT, 0.6), Part::Hole(v3(-1.0, 0.0, 0.0), UPRIGHT, 0.9)]));
        assert!(m.tri.len() < 12 + 2 * 4 * 64, "{}", m.tri.len());
        let want = 16.8 - 0.7 * PI * (0.36 + 0.81);
        assert!(closed(&m) && (volume(&m) / want - 1.0).abs() < 0.002, "{} of {want}", volume(&m));
    }

    /// Whichever is there is there on both sides, however large the boxes are.
    #[test]
    fn a_wall_of_any_thinness_is_there() {
        for wall in [0.04, 0.004] {
            // A tray, open at the top.
            let sides = [block(v3(-3.0, 0.0, -2.0), v3(3.0, 2.0, 2.0)), block(v3(wall - 3.0, wall, wall - 2.0), v3(3.0 - wall, 9.0, 2.0 - wall))].concat();
            let tray = Mix { parts: sides, is: Box::new(|s| s & 63 == 63 && s >> 6 & 63 != 63) };
            let m = surface(around(3.0), 6.0 / 140.0, &tray);
            let want = 48.0 - (6.0 - 2.0 * wall) * (2.0 - wall) * (4.0 - 2.0 * wall);
            assert!(closed(&m) && (volume(&m) / want - 1.0).abs() < 0.002, "{wall}: {} of {want}", volume(&m));
            // A bubble.
            let m = surface(around(1.0), 0.05, &all(vec![Part::Round(V3::ZERO, ALL, 1.0), Part::Hole(V3::ZERO, ALL, 1.0 - wall)]));
            assert!(closed(&m) && m.p.iter().all(|p| (p.len() - 1.0).abs() < 1e-5 || (p.len() - 1.0 + wall).abs() < 1e-5));
            assert!((volume(&m) / (4.0 * PI * wall) - 1.0).abs() < 0.3, "{wall}: {}", volume(&m));
        }
    }

    /// Smaller and smaller boxes around all of a surface would never come to an end.
    #[test]
    fn a_body_that_knows_little_of_itself_gets_boxes_of_one_size() {
        let ball = all(vec![Part::Vague(Box::new(Part::Round(V3::ZERO, ALL, 1.0)))]);
        let d = Detail { room: 4.0, res: 0.1, least: 0.1 / 16.0, many: 1000, most: 50_000, off: 0.008, turn: 0.12 };
        let (_, cells) = boxes::cut(&ball, around(1.1), &d).unwrap();
        assert!((1000..20000).contains(&cells.len()), "{}", cells.len());
        assert!(cells.iter().all(|c| c.b.size().max_comp() > 0.02));
        // Or it is given up, if that is too many.
        assert!(boxes::cut(&ball, around(1.1), &Detail { most: 1000, ..d }).is_none());
    }

    /// Two that lie side by side have one top, and nothing between them.
    #[test]
    fn faces_in_one_plane_are_one() {
        let two = [block(v3(-2.0, 0.0, -1.0), v3(0.5, 1.0, 1.0)), block(v3(-0.5, 0.0, -1.0), v3(2.0, 1.0, 1.0))].concat();
        let m = surface(around(2.0), 0.03, &Mix { parts: two, is: Box::new(|s| s & 63 == 63 || s >> 6 & 63 == 63) });
        assert!(closed(&m) && (volume(&m) - 8.0).abs() < 1e-3, "{}", volume(&m));
        assert!(m.tri.len() < 60, "{}", m.tri.len());
        // One that only touches the other's side is a body of its own.
        let two = [block(v3(-2.0, 0.0, -1.0), v3(0.0, 1.0, 1.0)), block(v3(0.0, 0.5, -0.5), v3(2.0, 1.5, 0.5))].concat();
        let m = surface(around(2.0), 0.03, &Mix { parts: two, is: Box::new(|s| s & 63 == 63 || s >> 6 & 63 == 63) });
        assert!(closed(&m) && (volume(&m) - 6.0).abs() < 1e-3, "{}", volume(&m));
    }

    /// A round edge between two that meet at a right angle.
    fn arc(a: &Part, b: &Part, r: f32) -> Part {
        Part::Arc(Box::new([a.clone(), b.clone()]), r)
    }

    /// Arcs along the four edges of the top of a block: all of them run on in the top, and
    /// where two meet is an edge that is bent.
    #[test]
    fn no_face_stands_across_an_edge() {
        let (x, z, top, r) = (v3(1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0), Part::Below(V3::Y, 1.0), 0.3);
        let mut parts = [x, -x, z, -z].map(|way| arc(&Part::Below(way, 1.0), &top, r)).to_vec();
        parts.push(Part::Below(-V3::Y, 1.0));
        let m = surface(around(1.0), 0.03, &all(parts));
        let s = 2.0 - 2.0 * r;
        let want = 4.0 * (2.0 - r) + s * s * r + s * PI * r * r + 8.0 / 3.0 * r * r * r;
        assert!(closed(&m) && (volume(&m) / want - 1.0).abs() < 1e-3, "{} of {want}", volume(&m));
        let askew = m.tri.iter().filter(|t| {
            let [a, b, c] = t.map(|i| m.p[i as usize]);
            t.iter().any(|&i| m.n[i as usize].dot((b - a).cross(c - a).norm()) < 0.9)
        });
        assert_eq!(askew.count(), 0, "of {}", m.tri.len());
    }

    /// A plate with a hole whose rims are round: with each of the six sides of the plate the
    /// hole has a surface of its own, and all of these are the same but for the rims.
    #[test]
    fn surfaces_that_lie_on_each_other_count_once() {
        let (hole, r) = (Part::Hole(V3::ZERO, v3(1.0, 1.0, 0.0), 0.5), 0.13);
        let sides = block(v3(-1.0, -0.8, -0.4), v3(1.0, 0.8, 0.4));
        let rims: Vec<Part> = sides.iter().map(|side| arc(side, &hole, r)).collect();
        let m = surface(around(1.0), 0.03, &all(rims.clone()));
        let rim = 2.0 * PI * ((0.5 + r) * (1.0 - PI / 4.0) * r * r - r * r * r / 6.0);
        let want = 2.0 * 1.6 * 0.8 - 0.8 * PI * 0.25 - 2.0 * rim;
        assert!(closed(&m) && (volume(&m) / want - 1.0).abs() < 1e-3, "{} of {want}", volume(&m));
        assert!(m.tri.len() < 3000, "{}", m.tri.len());
        // Where the planes themselves are there too each of them comes in one piece.
        let n = surface(around(1.0), 0.03, &all([rims, sides].concat()));
        assert!(closed(&n) && n.tri.len() + 100 < m.tri.len(), "{} and {}", m.tri.len(), n.tri.len());
    }

    /// A body whose slopes nobody knows in large boxes.
    struct Vague(Mix);

    impl Body for Vague {
        type Memory = ();
        fn parts(&self) -> usize {
            self.0.parts()
        }
        fn rough(&self) -> u64 {
            self.0.rough()
        }
        fn slot(&self, part: usize) -> u8 {
            self.0.slot(part)
        }
        fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
            self.0.known(inside, maybe)
        }
        fn at(&self, m: &mut (), asked: Asked, p: &[V3x8], out: &mut [Fx8]) {
            self.0.at(m, asked, p, out);
        }
        fn within(&self, m: &mut (), asked: Asked, case: usize, b: &[[V3x8; 2]], out: &mut [Span]) -> usize {
            let cases = self.0.within(m, asked, case, b, out);
            if asked == Asked::Slopes {
                for (g, [lo, hi]) in b.iter().enumerate() {
                    let size = *hi - *lo;
                    let large = size.x.max(size.y).max(size.z).gt(Fx8::splat(0.2));
                    let endless = [-f32::INFINITY, f32::INFINITY].map(Fx8::splat);
                    (0..self.parts() * 4).filter(|k| k % 4 > 0).for_each(|k| out[k * GROUPS + g] = [0, 1].map(|end| large.select(endless[end], out[k * GROUPS + g][end])));
                }
            }
            cases
        }
    }

    #[test]
    fn what_nobody_knows_is_cut_along_its_longest_side() {
        let ball = || all(vec![Part::Round(V3::ZERO, ALL, 1.0)]);
        let (known, vague) = (surface(around(1.0), 0.1, &ball()), surface(around(1.0), 0.1, &Vague(ball())));
        assert!(closed(&vague) && vague.tri.len() < 2 * known.tri.len(), "{} and {}", known.tri.len(), vague.tri.len());
    }

    /// The volume of what is within 1 of the origin along each axis, by counting.
    fn weighed(body: &Mix) -> f32 {
        const N: usize = 40;
        let place = |i: usize| (i as f32 + 0.5) * 2.0 / N as f32 - 1.0;
        let mut values = vec![Fx8::zero(); body.parts() * GROUPS];
        let mut count = 0;
        for i in 0..N * N * N / LANES {
            body.at(&mut (), Asked::Values, &[V3x8::from_lanes(|l| v3(place((i * LANES + l) % N), place(i * LANES / N % N), place(i * LANES / N / N)))], &mut values);
            let set = |l: usize| (0..body.parts()).fold(0, |set, k| set | ((values[k * GROUPS].lane(l) < 0.0) as u64) << k);
            count += (0..LANES).filter(|&l| (body.is)(set(l))).count();
        }
        count as f32 * (2.0 / N as f32).powi(3)
    }

    /// A block with a few holes in it and with some of it cut off, or with a few added to
    /// what is left of it.
    fn drawn(r: &mut Rng, even: bool) -> Mix {
        let mut parts = block(V3::splat(-1.0), V3::splat(1.0));
        let mut kinds = vec![];
        for _ in 0..1 + r.u32() % 4 {
            let by = [ALL, UPRIGHT, v3(0.0, 1.0, 1.0)][r.u32() as usize % 3];
            // On round numbers more of them touch.
            let round = |v: f32| if even { (v * 4.0).round() * 0.25 } else { v };
            let at = v3(r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0)).map(round);
            let size = round(r.range(0.3, 0.9));
            kinds.push(r.u32() % 3);
            parts.push(if kinds[kinds.len() - 1] == 0 { Part::Hole(at, by, size) } else { Part::Round(at, by, size) });
        }
        let is = move |s: u64| {
            let more = kinds.iter().zip(6..).map(|(kind, part)| (*kind, s >> part & 1 == 1));
            s & 63 == 63 && more.clone().all(|(kind, on)| kind > 1 || on) && (s >> 6 == 0 || more.clone().any(|(kind, on)| kind == 2 && on) || more.clone().all(|(kind, _)| kind < 2))
        };
        Mix { parts, is: Box::new(is) }
    }

    /// A body that only tells what it has been asked for, and lies about the rest.
    struct Strict(Mix);

    impl Strict {
        fn asked([values, slopes]: &mut [Option<u64>; 2], asked: Asked) -> (&mut Option<u64>, usize) {
            if asked == Asked::Values { (values, 1) } else { (slopes, 4) }
        }

        fn hide<T: Copy>(&self, m: &mut [Option<u64>; 2], asked: Asked, out: &mut [T], lie: T) {
            let (some, each) = Strict::asked(m, asked);
            out.chunks_mut(each * GROUPS).take(self.parts()).zip(0..).filter(|(_, part)| some.is_some_and(|some| some >> part & 1 == 0)).for_each(|(out, _)| out.fill(lie));
        }
    }

    impl Body for Strict {
        type Memory = [Option<u64>; 2];
        fn parts(&self) -> usize {
            self.0.parts()
        }
        fn rough(&self) -> u64 {
            self.0.rough()
        }
        fn slot(&self, part: usize) -> u8 {
            self.0.slot(part)
        }
        fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
            self.0.known(inside, maybe)
        }
        fn only(&self, m: &mut Self::Memory, asked: Asked, parts: u64) {
            *Strict::asked(m, asked).0 = Some(parts);
        }
        fn at(&self, m: &mut Self::Memory, asked: Asked, p: &[V3x8], out: &mut [Fx8]) {
            self.0.at(&mut (), asked, p, out);
            self.hide(m, asked, out, Fx8::splat(-7.0));
        }
        fn within(&self, m: &mut Self::Memory, asked: Asked, case: usize, b: &[[V3x8; 2]], out: &mut [Span]) -> usize {
            let cases = self.0.within(&mut (), asked, case, b, out);
            self.hide(m, asked, out, [Fx8::splat(-7.0); 2]);
            cases
        }
    }

    #[test]
    fn a_body_is_asked_for_no_more_than_it_was_told() {
        let mut r = Rng::new(4);
        for k in 0..40 {
            let body = drawn(&mut r, k % 2 == 0);
            let whole = surface(around(1.0), 0.05, &body);
            let some = surface(around(1.0), 0.05, &Strict(body));
            assert!(whole.p == some.p && whole.tri == some.tri && whole.n == some.n, "body {k}: {} and {} triangles", whole.tri.len(), some.tri.len());
        }
    }

    /// A body that is a pattern all over. It takes long to tell its slopes in a box, so
    /// they had better be of use: boxes larger than this are cut whatever they are.
    struct Pattern(Mix, f32);

    impl Body for Pattern {
        type Memory = ();
        fn parts(&self) -> usize {
            self.0.parts()
        }
        fn rough(&self) -> u64 {
            1
        }
        fn slot(&self, part: usize) -> u8 {
            self.0.slot(part)
        }
        fn known(&self, inside: u64, maybe: u64) -> (bool, u64) {
            self.0.known(inside, maybe)
        }
        fn at(&self, _: &mut (), asked: Asked, p: &[V3x8], out: &mut [Fx8]) {
            self.0.at(&mut (), asked, p, out);
        }
        fn within(&self, _: &mut (), asked: Asked, case: usize, b: &[[V3x8; 2]], out: &mut [Span]) -> usize {
            assert!(asked == Asked::Values || b.iter().all(|[lo, hi]| (hi.x - lo.x).lt(Fx8::splat(self.1)).all()));
            self.0.within(&mut (), asked, case, b, out)
        }
    }

    #[test]
    fn a_pattern_is_asked_for_its_slopes_only_where_it_is_not_cut_any_more() {
        let m = surface(around(1.0), 0.05, &Pattern(all(vec![Part::Round(V3::ZERO, ALL, 1.0)]), 0.051));
        assert!(closed(&m) && (volume(&m) / (4.0 / 3.0 * PI) - 1.0).abs() < 0.01, "{}", volume(&m));
    }

    /// Rims that graze a box, edges that cross and walls that end in nothing.
    #[test]
    fn whatever_is_put_together_is_closed() {
        let mut r = Rng::new(3);
        for k in 0..60 {
            let body = drawn(&mut r, k % 2 == 0);
            let m = surface(around(1.0), 0.04, &body);
            let want = weighed(&body);
            assert!(closed(&m), "body {k} has a gap");
            assert!((volume(&m) - want).abs() < 0.03 + 0.015 * want, "body {k}: {} of {want}", volume(&m));
        }
    }
}
