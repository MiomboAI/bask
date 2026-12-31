//! Faces: pieces of planes with any outline and any holes, and where another plane goes through
//! one.

use crate::space::{across, sign, Space};
use crate::tree::Reach;
use crate::wide::W;
use std::ops::Range;

/// What of a stretch of a line a face covers: what is to its left, along the way of the line and
/// seen from above the plane, and what is to its right.
pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const BOTH: u8 = LEFT | RIGHT;

/// A stretch of a line on a face from the first of two points to the one further along. Where only
/// one side of it is covered it is a border. Where both are, something else touches the face there.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Side {
    pub line: u32,
    pub ends: [u32; 2],
    pub on: u8,
}

#[derive(Clone, Debug)]
pub struct Face {
    pub plane: u32,
    /// Whether it looks where its plane does. What is solid is behind it.
    pub up: bool,
    /// The number that whoever brought it in has given it.
    pub of: u32,
    pub reach: Reach,
    /// Its own among all sides of a body.
    pub sides: Range<usize>,
}

impl Face {
    pub fn new(space: &Space, (plane, up, of): (u32, bool, u32), all: &[Side], sides: Range<usize>) -> Face {
        let reach = Reach::of(all[sides.clone()].iter().flat_map(|s| s.ends).map(|p| space.points[p as usize].at));
        Face { plane, up, of, reach, sides }
    }
}

/// The borders of a face, and where they begin and end.
#[derive(Copy, Clone)]
pub struct Outline<'a> {
    pub plane: u32,
    borders: &'a [Side],
    ends: [[&'a [f64]; 3]; 2],
    /// Boxes around the first `BLOCK` borders, the next, and so on.
    blocks: &'a [Reach],
}

/// Those that follow each other are most often near each other as well, as around a hole.
const BLOCK: usize = 16;

/// Those of many faces, one after the other.
pub struct Outlines<'a> {
    faces: &'a [Face],
    /// Of each face, its own among the borders and the blocks.
    runs: Vec<[Range<usize>; 2]>,
    borders: Vec<Side>,
    ends: [[Vec<f64>; 3]; 2],
    blocks: Vec<Reach>,
}

impl<'a> Outlines<'a> {
    /// Of those faces that are named.
    pub fn new(space: &Space, faces: &'a [Face], sides: &[Side], named: &[u32]) -> Outlines<'a> {
        let mut all = Outlines { faces, runs: vec![[0..0, 0..0]; faces.len()], borders: vec![], ends: Default::default(), blocks: vec![] };
        for &i in named {
            let from = [all.borders.len(), all.blocks.len()];
            all.borders.extend(sides[faces[i as usize].sides.clone()].iter().filter(|s| s.on != BOTH));
            all.blocks.extend(all.borders[from[0]..].chunks(BLOCK).map(|own| Reach::of(own.iter().flat_map(|b| b.ends).map(|p| space.points[p as usize].at))));
            all.runs[i as usize] = [from[0]..all.borders.len(), from[1]..all.blocks.len()];
        }
        for (e, places) in all.ends.iter_mut().enumerate() {
            for (k, along) in places.iter_mut().enumerate() {
                along.extend(all.borders.iter().map(|b| space.points[b.ends[e] as usize].at[k]));
            }
        }
        all
    }

    pub fn of(&self, face: u32) -> Outline<'_> {
        let [borders, blocks] = self.runs[face as usize].clone();
        let places = |e: usize| [0, 1, 2].map(|k| &self.ends[e][k][borders.clone()]);
        Outline { plane: self.faces[face as usize].plane, borders: &self.borders[borders.clone()], ends: [places(0), places(1)], blocks: &self.blocks[blocks] }
    }
}

const ABOVE: u8 = 1;
const BELOW: u8 = 2;

/// Whether a face meets a plane, but for corners that touch it.
#[derive(Copy, Clone, PartialEq)]
pub enum Meets {
    Not,
    /// All of it is on one side, but one of its borders or several lie in the plane.
    Along,
    Through,
}

/// How the borders of a face lie to a plane.
#[derive(Default)]
pub struct Look {
    /// Those that come to it, by their numbers, and on which side of it either end is.
    near: Vec<(usize, [i32; 2])>,
    at: [Vec<i32>; 2],
    passes: Vec<(u32, u8)>,
}

impl Look {
    pub fn meets(&mut self, space: &Space, face: Outline, plane: u32) -> Meets {
        self.near.clear();
        let mut on = [false; 3];
        for (block, reach) in face.blocks.iter().enumerate() {
            let apart = if face.blocks.len() > 1 { space.apart(plane, &reach.0) } else { 0 };
            on[(apart + 1) as usize] = true;
            if apart != 0 {
                continue;
            }
            let run = block * BLOCK..((block + 1) * BLOCK).min(face.borders.len());
            for (e, at) in self.at.iter_mut().enumerate() {
                space.sides(plane, face.ends[e].map(|along| &along[run.clone()]), face.borders[run.clone()].iter().map(|b| &b.ends[e]), at);
            }
            for (i, (a, b)) in run.zip(self.at[0].iter().zip(&self.at[1])) {
                (on[(a + 1) as usize], on[(b + 1) as usize]) = (true, true);
                if a * b <= 0 {
                    self.near.push((i, [*a, *b]));
                }
            }
        }
        match on {
            [true, _, true] => Meets::Through,
            _ if self.near.iter().any(|n| n.1 == [0; 2]) => Meets::Along,
            _ => Meets::Not,
        }
    }

    /// What the face has in common with stretches of the line in which that plane meets the one of
    /// the face: with each of these what the face covers of it.
    pub fn covered(&mut self, space: &mut Space, face: Outline, plane: u32, stretches: &[Side], cuts: &mut Vec<Side>, mut found: impl FnMut(Side, Side)) {
        cuts.clear();
        for s in stretches {
            match self.holds(space, face, s) {
                Some(true) => found(*s, Side { on: BOTH, ..*s }),
                Some(false) => {}
                None => {
                    if cuts.is_empty() {
                        self.cut(space, face, plane, s.line, cuts);
                    }
                    shared(space, &[*s], cuts, &mut found);
                }
            }
        }
    }

    /// Whether a stretch of the line is within the face, if none of its borders comes to it.
    fn holds(&self, space: &Space, face: Outline, stretch: &Side) -> Option<bool> {
        let way = space.lines[stretch.line as usize].way;
        let mut covered = 0;
        for (side, [a, b]) in self.near.iter().map(|(i, at)| (&face.borders[*i], *at)) {
            let beside = space.beside(side.line, face.plane);
            let [from, to] = stretch.ends.map(|p| space.side(beside, p));
            if from * to <= 0 {
                return None;
            }
            // Those that the line comes through before the stretch say where that is.
            let n = space.planes[beside as usize].n;
            if (0..3).fold(W::default(), |sum, k| sum + W::product(way[k], n[k] as i128)).sign() == from {
                covered ^= Look::passes(a, b);
            }
        }
        Some(covered != 0)
    }

    /// Whether a border goes on above the plane, below it, or both.
    fn passes(a: i32, b: i32) -> u8 {
        (a.max(b) > 0) as u8 * ABOVE | (a.min(b) < 0) as u8 * BELOW
    }

    /// The stretches of `line`, in which that plane meets the one of the face, that are on the
    /// face or its border.
    pub fn cut(&mut self, space: &mut Space, face: Outline, plane: u32, line: u32, out: &mut Vec<Side>) {
        // Just above the plane and just below it the face begins and ends where its borders go
        // from there to the other side, or to the plane.
        self.passes.clear();
        for (side, [a, b]) in self.near.iter().map(|(i, at)| (&face.borders[*i], *at)).filter(|(_, [a, b])| a != b) {
            let point = match (a, b) {
                (0, _) => side.ends[0],
                (_, 0) => side.ends[1],
                _ => space.meet(side.line, plane),
            };
            self.passes.push((point, Look::passes(a, b)));
        }
        self.passes.sort_by(|a, b| space.order(a.0, b.0));
        let way = space.lines[line as usize].way;
        let first = way.iter().position(|w| *w != 0).expect("it leads somewhere");
        let left = sign(across(space.planes[plane as usize].n, space.planes[face.plane as usize].n)[first]) > 0;
        let mut covered = 0;
        for pair in self.passes.windows(2) {
            covered ^= pair[0].1;
            if covered == 0 || pair[0].0 == pair[1].0 {
                continue;
            }
            let on = if covered == BOTH || left { covered } else { BOTH - covered };
            out.push(Side { line, ends: [pair[0].0, pair[1].0], on });
        }
    }
}

/// What two lists of stretches of one line, each in the order of the line, have in common: with
/// what the first covers, and the second.
pub fn shared(space: &Space, a: &[Side], b: &[Side], mut found: impl FnMut(Side, Side)) {
    let (mut i, mut j) = (0, 0);
    while let (Some(p), Some(q)) = (a.get(i), b.get(j)) {
        let from = if space.order(p.ends[0], q.ends[0]).is_lt() { q.ends[0] } else { p.ends[0] };
        let last = space.order(p.ends[1], q.ends[1]);
        let to = if last.is_gt() { q.ends[1] } else { p.ends[1] };
        if space.order(from, to).is_lt() {
            found(Side { ends: [from, to], ..*p }, Side { ends: [from, to], ..*q });
        }
        i += last.is_le() as usize;
        j += last.is_ge() as usize;
    }
}
