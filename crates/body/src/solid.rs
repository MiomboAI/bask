//! Bodies by their faces, the edges between these and the corners at their ends, as
//! programs that construct things have them.

mod ends;
mod faces;
mod grid;
pub mod line;
mod loose;
pub mod net;
mod pieces;
pub mod smooth;
mod solve;
pub mod surface;

use crate::body::Body;
use crate::mend::angle;
use crate::sides::{shells, Shell, LONE};
use crate::wide::{dot, normal, six_volumes, sub, unit, W3};
use em_base::Xf;
use faces::Faces;
pub use faces::Sheet;
use line::Line;
use net::Net;
use pieces::{next, Skin};
use smooth::Smooth;
use std::f64::consts::TAU;
use std::ops::Range;
use surface::{across, Outline, Round, Surface};

/// The cosine of the angle by which a line turns at a corner: more than that of
/// anything round, which has eight steps at least.
const CORNER: f64 = 0.6;
/// Into so many parts the way around a hole is divided to tell whether there is wall on
/// all of it.
const PARTS: u32 = 12;

#[derive(Default)]
pub struct Solid {
    pub corners: Vec<W3>,
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
    pub hulls: Vec<Hull>,
    /// The longest side of the box around it, cm.
    pub size: f64,
    /// How far its edges and corners may be from the faces beside them, cm.
    pub near: f64,
}

pub struct Edge {
    /// Corners. One that goes all around comes back to the same.
    pub ends: [usize; 2],
    pub line: Line,
    /// How far it is from the faces beside it where it is farthest, cm.
    pub off: f64,
}

pub struct Face {
    pub sheet: Sheet,
    /// Which run of triangles of the body it was, and so what it is made of.
    pub run: usize,
    /// Edges around it with the face on the left, seen from outside, and whether
    /// each is taken from its first end to its last.
    pub loops: Vec<Vec<(usize, bool)>>,
}

/// Faces that hang together, and those around hollows within them.
pub struct Hull {
    pub outer: Vec<usize>,
    pub hollows: Vec<Vec<usize>>,
    /// It has no rim, and so an inside.
    pub closed: bool,
}

impl Solid {
    pub fn of(body: &Body) -> Solid {
        let skin = Skin::of(body);
        let faces = Faces::of(&skin);
        let mut solid = Solid { hulls: hulls(&skin, &faces), size: body.size(&Xf::ID), ..Solid::default() };
        let loops = Borders::of(&skin, &faces).lay(&mut solid);
        let mut runs = vec![0; loops.len()];
        faces.of.iter().zip(&skin.run).for_each(|(&f, &run)| runs[f as usize] = run);
        let sheets = faces.sheets.into_iter().zip(faces.loose).zip(&loops);
        let sheets: Vec<Sheet> = sheets.map(|((sheet, loose), loops)| if loose { solid.between(&loops[0]) } else { sheet }).collect();
        solid.faces = sheets.into_iter().zip(runs).zip(loops).map(|((sheet, run), loops)| Face { sheet, run, loops }).collect();
        solid.near = solid.edges.iter().map(|e| e.off).fold(skin.near, f64::max);
        solid
    }

    /// The smooth sheet that fits edges of one step each.
    fn between(&self, edges: &[(usize, bool)]) -> Sheet {
        let side = |&(edge, ahead): &(usize, bool)| {
            let Edge { ends, line, .. } = &self.edges[edge];
            let own = if let Line::Smooth(s) = line { s.clone() } else { Smooth::straight(self.corners[ends[0]], self.corners[ends[1]], 1.0) };
            if ahead { own } else { own.back() }
        };
        Sheet::Net(Net::between(edges.iter().map(side).collect()))
    }
}

/// How wide the round holes of a body are that go straight on, and which of them each
/// triangle is on, `LONE` if none, if only those are looked at that `count`.
pub fn holes(body: &Body, count: &[bool]) -> (Vec<f64>, Vec<u32>) {
    let own: Vec<usize> = (0..body.tri.len()).filter(|t| count[*t]).collect();
    let run = |r: &Range<usize>| own.partition_point(|t| *t < r.start)..own.partition_point(|t| *t < r.end);
    let part = Body { tri: own.iter().map(|t| body.tri[*t]).collect(), runs: body.runs.iter().map(|(slot, r)| (*slot, run(r))).collect(), ..body.clone() };
    let faces = Faces::of(&Skin::of(&part));
    let wide = |sheet: &Sheet| match sheet {
        Sheet::Told(Surface::Round(Round { hollow: true, outline: Outline::Line { up, far }, .. })) if up[1].abs() < 1e-3 => Some(2.0 * (far / up[0]).abs()),
        _ => None,
    };
    let wide: Vec<Option<f64>> = faces.sheets.iter().map(wide).collect();
    // One that is only a part of the way around rounds an inner corner.
    let mut around = vec![0u32; wide.len()];
    for (t, &f) in part.tri.iter().zip(&faces.of) {
        if let (Some(_), Sheet::Told(Surface::Round(r))) = (wide[f as usize], &faces.sheets[f as usize]) {
            let [x, y] = across(r.axis);
            let n = normal(t.map(|i| crate::wide::wide(body.p[i as usize])));
            let turn = dot(n, y).atan2(dot(n, x)).rem_euclid(TAU) / TAU;
            around[f as usize] |= 1 << ((turn * PARTS as f64) as u32).min(PARTS - 1);
        }
    }
    let mut number = vec![LONE; wide.len()];
    let mut all = vec![];
    for (f, w) in wide.into_iter().enumerate().filter(|(f, _)| around[*f].count_ones() + 1 >= PARTS) {
        number[f] = all.len() as u32;
        all.extend(w);
    }
    let mut of = vec![LONE; body.tri.len()];
    own.iter().zip(&faces.of).for_each(|(t, f)| of[*t] = number[*f as usize]);
    (all, of)
}

/// The sides of triangles between two faces.
struct Borders<'a> {
    skin: &'a Skin,
    faces: &'a Faces,
    /// Places at which not just two of them meet, or which are a corner between these.
    joint: Vec<bool>,
    /// The angle of the face at the first end of each, and at its last. Only what is told
    /// has any: the others go wherever their edges do.
    angles: Vec<[f64; 2]>,
}

impl<'a> Borders<'a> {
    fn of(skin: &'a Skin, faces: &'a Faces) -> Borders<'a> {
        let mut b = Borders { skin, faces, joint: vec![], angles: vec![] };
        let mut met = vec![0; skin.p.len()];
        let mut turns = vec![false; skin.p.len()];
        let mut angles = vec![[0.0; 2]; skin.mate.len()];
        for s in (0..skin.mate.len() as u32).filter(|&s| b.is_border(s)) {
            let (after, angle) = b.after(s);
            let own = b.face(s);
            let angle = if matches!(faces.sheets[own], Sheet::Told(_)) && !faces.loose[own] { angle } else { TAU };
            angles[s as usize][1] = angle;
            angles[after as usize][0] = angle;
            turns[b.skin.from(after)] |= dot(b.way(s), b.way(after)) < CORNER;
            // Where there is a face beyond it, that counts it as well.
            let count = if skin.mate[s as usize] == LONE { 2 } else { 1 };
            met[b.skin.from(s)] += count;
            met[b.skin.from(next(s))] += count;
        }
        // Nets and what is loose have a corner at the end of each side.
        faces.along.iter().filter(|(_, [_, i])| *i == 0).for_each(|(&s, _)| turns[skin.from(s)] = true);
        (0..skin.mate.len() as u32).filter(|&s| faces.loose[b.face(s)] && b.is_border(s)).for_each(|s| turns[skin.from(s)] = true);
        (b.joint, b.angles) = (met.iter().zip(turns).map(|(&m, t)| m != 4 || t).collect(), angles);
        b
    }

    fn face(&self, s: u32) -> usize {
        self.faces.of[s as usize / 3] as usize
    }

    fn beyond(&self, s: u32) -> Option<usize> {
        Some(self.skin.mate[s as usize]).filter(|m| *m != LONE).map(|m| self.face(m))
    }

    fn is_border(&self, s: u32) -> bool {
        self.beyond(s) != Some(self.face(s))
    }

    /// Which way it goes on.
    fn way(&self, s: u32) -> W3 {
        unit(sub(self.skin.at(next(s)), self.skin.at(s)))
    }

    /// The border of the same face that goes on where this one ends, and the angle
    /// that the face has there.
    fn after(&self, s: u32) -> (u32, f64) {
        self.skin.around(s, true, |t| self.faces.of[t as usize] == self.faces.of[s as usize / 3])
    }

    /// Give a solid its edges and corners; the loops that its faces have.
    fn lay(&self, solid: &mut Solid) -> Vec<Vec<Vec<(usize, bool)>>> {
        let mut loops = vec![vec![]; self.faces.sheets.len()];
        let mut corner = vec![None; self.skin.p.len()];
        let mut seen = vec![false; self.skin.mate.len()];
        // Of sides whose neighbours are a part of an edge that is there, which.
        let mut made = vec![None; self.skin.mate.len()];
        for first in 0..seen.len() as u32 {
            if seen[first as usize] || !self.is_border(first) {
                continue;
            }
            let mut around = vec![first];
            while let Some(s) = around.last().map(|s| self.after(*s).0).filter(|s| *s != first) {
                around.push(s);
            }
            around.iter().for_each(|s| seen[*s as usize] = true);
            // It begins at a joint, if it has one.
            let at = around.iter().position(|s| self.joint[self.skin.from(*s)]);
            around.rotate_left(at.unwrap_or(0));
            let mut edges = vec![];
            for part in around.chunk_by(|_, s| at.is_none() || !self.joint[self.skin.from(*s)]) {
                let edge = made[part[0] as usize].map(|e| (e, false)).unwrap_or_else(|| {
                    let new = solid.edges.len();
                    part.iter().map(|s| self.skin.mate[*s as usize]).filter(|m| *m != LONE).for_each(|m| made[m as usize] = Some(new));
                    let edge = self.edge(part, |place| *corner[place].get_or_insert_with(|| {
                        solid.corners.push(self.skin.p[place]);
                        solid.corners.len() - 1
                    }));
                    solid.edges.push(edge);
                    (new, true)
                });
                edges.push(edge);
            }
            loops[self.face(first)].push(edges);
        }
        loops
    }

    /// How narrow the faces beside these sides are at both ends.
    fn room(&self, sides: &[u32]) -> [f64; 2] {
        let one = |s: u32, end: usize| {
            let beyond = self.beyond(s).map(|_| self.angles[self.skin.mate[s as usize] as usize][1 - end]);
            self.angles[s as usize][end].min(beyond.unwrap_or(TAU))
        };
        [one(sides[0], 0), one(sides[sides.len() - 1], 1)]
    }

    /// The one that these sides are.
    fn edge(&self, sides: &[u32], mut corner: impl FnMut(usize) -> usize) -> Edge {
        let last = next(sides[sides.len() - 1]);
        let points: Vec<W3> = sides.iter().chain([&last]).map(|s| self.skin.at(*s)).collect();
        let (line, off) = Line::of(&self.faces.beside(&self.skin.mate, sides), &points, self.room(sides), self.skin.near);
        Edge { ends: [sides[0], last].map(|s| corner(self.skin.from(s))), line, off }
    }
}

fn hulls(skin: &Skin, faces: &Faces) -> Vec<Hull> {
    let corners = |t: &u32| skin.tri[*t as usize].map(|i| skin.p[i as usize]);
    let volume = |s: &Shell| s.tri.iter().map(|t| six_volumes(corners(t))).sum::<f64>();
    let own = |s: &Shell| {
        let mut own: Vec<usize> = s.tri.iter().map(|t| faces.of[*t as usize] as usize).collect();
        own.sort_unstable();
        own.dedup();
        own
    };
    // Where two solids touch, their sides are left within, and nothing is between
    // these.
    let area = |s: &Shell| s.tri.iter().map(|t| normal(corners(t))).map(|n| dot(n, n).sqrt()).sum::<f64>();
    let real = shells(&skin.mate).into_iter().filter(|s| !s.closed || volume(s).abs() > skin.near * area(s));
    let (hollow, solid): (Vec<Shell>, Vec<Shell>) = real.partition(|s| s.closed && volume(s) < 0.0);
    let mut all: Vec<Hull> = solid.iter().map(|s| Hull { outer: own(s), hollows: vec![], closed: s.closed }).collect();
    for h in &hollow {
        // The smallest that it is in.
        let p = corners(&h.tri[0])[0];
        let around = |s: &Shell| s.closed && s.tri.iter().map(|t| angle(corners(t).map(|c| sub(c, p)))).sum::<f64>() > TAU;
        let within = (0..solid.len()).filter(|&k| around(&solid[k])).min_by(|&a, &b| volume(&solid[a]).total_cmp(&volume(&solid[b])));
        if let Some(k) = within {
            all[k].hollows.push(own(h));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::{shapes, Mesh};

    /// How many corners, edges, faces and loops it has. Each edge bounds two faces,
    /// one each way, and every loop goes on where it is.
    fn count(solid: &Solid) -> [usize; 4] {
        let mut uses = vec![[0, 0]; solid.edges.len()];
        for l in solid.faces.iter().flat_map(|f| &f.loops) {
            for ((a, ahead), (b, on)) in l.iter().zip(l.iter().cycle().skip(1)) {
                uses[*a][*ahead as usize] += 1;
                assert_eq!(solid.edges[*a].ends[*ahead as usize], solid.edges[*b].ends[!*on as usize]);
            }
        }
        assert!(uses.iter().all(|u| *u == [1, 1]));
        [solid.corners.len(), solid.edges.len(), solid.faces.len(), solid.faces.iter().map(|f| f.loops.len()).sum()]
    }

    fn solid(mesh: &Mesh) -> Solid {
        Solid::of(&Body::new(mesh))
    }

    #[test]
    fn a_solid_has_the_corners_and_edges_that_it_was_made_with() {
        assert_eq!(count(&solid(&shapes::rounded_box(v3(3.0, 1.0, 2.0), 0.0, 1))), [8, 12, 6, 6]);
        let hole = |x: f32| (0..24).map(|k| (std::f32::consts::TAU * k as f32 / 24.0).sin_cos()).map(|(s, c)| (x + 0.4 * c, 0.4 * s)).collect::<Vec<_>>();
        let plate = shapes::extrude(&[(-2.0, -1.0), (2.0, -1.0), (2.0, 1.0), (-2.0, 1.0)], &[hole(-1.0), hole(1.0)], 0.5, 0.0);
        assert_eq!(count(&solid(&plate)), [8 + 4, 12 + 4, 6 + 2, 6 + 2 * 4]);
        assert_eq!(count(&solid(&shapes::lathe(&[(0.0, 0.0), (3.0, 0.0), (2.0, 4.0), (0.0, 4.0)], 48))), [2, 2, 3, 4]);
        assert_eq!(count(&solid(&shapes::sphere(1.0, 32))), [0, 0, 1, 0]);
    }

    #[test]
    fn a_hollow_belongs_to_what_is_around_it() {
        let mut mesh = shapes::sphere(2.0, 32);
        let mut within = shapes::rounded_box(v3(1.0, 1.0, 1.0), 0.0, 1);
        within.tri.iter_mut().for_each(|t| t.swap(1, 2));
        within.n.iter_mut().for_each(|n| *n = -*n);
        mesh.append(&within);
        let one = solid(&mesh);
        assert_eq!((one.hulls.len(), one.hulls[0].closed, one.hulls[0].outer.len()), (1, true, 1));
        assert_eq!(one.hulls[0].hollows.iter().map(|h| h.len()).collect::<Vec<_>>(), [6]);
        // Two sheets on one another hold nothing.
        let mut sheets = shapes::plane(2.0, 1.0);
        sheets.tri.extend(sheets.tri.clone().iter().map(|&[a, b, c]| [a, c, b]));
        assert!(solid(&sheets).hulls.is_empty());
        let open = solid(&shapes::plane(2.0, 1.0));
        assert_eq!((open.hulls.len(), open.hulls[0].closed, open.corners.len(), open.edges.len()), (1, false, 4, 4));
        assert!(open.edges.iter().all(|e| e.line == Line::Straight));
    }
}
