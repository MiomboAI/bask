//! Where faces meet: the net of edges in which all of them cross, touch or end, with every face
//! that comes to each edge.
//!
//! A face takes no notice of what goes on at others. It only says of the lines along which one
//! meets it or it ends which stretches it covers, and on which side. Whatever is on one line is
//! then divided at all points that anybody has found there, so whoever comes to an edge comes to
//! the same one.

use crate::face::{Face, Look, Meets, Outline, Outlines, Side, BOTH, LEFT, RIGHT};
use crate::space::Space;
use crate::tree::{Reach, Tree, NONE};

/// Faces of one body or two, one body after the other.
pub struct Bodies<'a> {
    pub faces: &'a [Face],
    pub sides: &'a [Side],
    /// The first face of the second body, if there is one.
    pub second: usize,
    /// Faces with one number here are known to meet nowhere but along the sides that both have.
    pub known: &'a [u32],
    /// The faces that may meet others, in order, and what the other body reaches.
    pub near: Vec<u32>,
    pub reach: [Reach; 2],
}

impl Bodies<'_> {
    pub fn body(&self, face: u32) -> usize {
        (face as usize >= self.second) as usize
    }

    pub fn alone(&self) -> bool {
        self.second == self.faces.len()
    }

    /// Is a point where both bodies may be? All sides that come to it are known there.
    pub fn holds(&self, space: &Space, point: u32) -> bool {
        let at = Reach([space.points[point as usize].at; 2]);
        self.reach.iter().all(|r| r.meets(&at))
    }

    pub fn sides(&self, face: u32) -> &[Side] {
        &self.sides[self.faces[face as usize].sides.clone()]
    }

    /// May something of the other body come to a side of this face?
    pub fn is_near(&self, space: &Space, face: u32, side: &Side) -> bool {
        self.alone() || reach_of(space, side).meets(&self.reach[1 - self.body(face)])
    }
}

pub fn reach_of(space: &Space, side: &Side) -> Reach {
    Reach::of(side.ends.map(|p| space.points[p as usize].at))
}

/// What a face covers of a line.
#[derive(Copy, Clone, Debug)]
struct Claim {
    side: Side,
    face: u32,
    /// It is a side of the face from the outset.
    own: bool,
}

/// A stretch of a line between two points that nothing divides any further.
pub struct Edge {
    pub line: u32,
    pub ends: [u32; 2],
    /// Its own among all halves, those of one plane together and the left one first.
    pub halves: std::ops::Range<usize>,
}

/// What faces of one plane cover on one side of an edge.
pub struct Half {
    pub edge: u32,
    pub plane: u32,
    pub left: bool,
    /// How many times deeper in each of the bodies it is below them than above.
    pub step: [i32; 2],
    /// The first of these faces that looks up and the first that looks down.
    pub faces: [Option<u32>; 2],
}

#[derive(Default)]
pub struct Weave {
    pub edges: Vec<Edge>,
    pub halves: Vec<Half>,
}

impl Weave {
    pub fn new(space: &mut Space, bodies: &Bodies) -> Weave {
        let mut claims = vec![];
        for &face in &bodies.near {
            claims.extend(bodies.sides(face).iter().filter(|s| bodies.is_near(space, face, s)).map(|side| Claim { side: *side, face, own: true }));
        }
        meet(space, bodies, &mut claims);
        let mut marks = crossings(space, bodies, &claims);
        claims.sort_by_key(|c| c.side.line);
        marks.sort_by_key(|m| m.0);
        let mut weave = Weave::default();
        let mut marks = &marks[..];
        let mut rank = vec![0; space.points.len()];
        for claims in claims.chunk_by(|a, b| a.side.line == b.side.line) {
            let line = claims[0].side.line;
            marks = &marks[marks.partition_point(|m| m.0 < line)..];
            let own = marks.partition_point(|m| m.0 == line);
            weave.divide(space, bodies, claims, marks[..own].iter().map(|m| m.1), &mut rank);
        }
        weave
    }

    /// Divide a line at all points on it. `rank` is there to look up where these are.
    fn divide(&mut self, space: &Space, bodies: &Bodies, claims: &[Claim], marks: impl Iterator<Item = u32>, rank: &mut [u32]) {
        let mut points: Vec<u32> = claims[0].side.ends.into_iter().chain(claims[1..].iter().map(|c| c.side.ends).filter(|e| *e != claims[0].side.ends).flatten()).chain(marks).collect();
        if points.len() > 2 {
            points.sort_unstable();
            points.dedup();
            points.sort_by(|a, b| space.order(*a, *b));
        }
        points.iter().zip(0..).for_each(|(p, k)| rank[*p as usize] = k);
        let mut all: Vec<(u32, u32, u32, u8)> = vec![];
        for c in claims {
            let [from, to] = c.side.ends.map(|p| rank[p as usize]);
            all.extend((from..to).map(|k| (k, bodies.faces[c.face as usize].plane, c.face, c.side.on)));
        }
        all.sort_unstable();
        for own in all.chunk_by(|a, b| a.0 == b.0) {
            let (first, edge, k) = (self.halves.len(), self.edges.len() as u32, own[0].0 as usize);
            for sheet in own.chunk_by(|a, b| a.1 == b.1) {
                self.halves.extend([LEFT, RIGHT].into_iter().filter_map(|on| half(bodies, edge, sheet, on)));
            }
            self.edges.push(Edge { line: claims[0].side.line, ends: [points[k], points[k + 1]], halves: first..self.halves.len() });
        }
    }
}

/// What the faces of one plane cover on one side of an edge, if they do.
fn half(bodies: &Bodies, edge: u32, sheet: &[(u32, u32, u32, u8)], on: u8) -> Option<Half> {
    let mut half = Half { edge, plane: sheet[0].1, left: on == LEFT, step: [0; 2], faces: [None; 2] };
    for same in sheet.chunk_by(|a, b| a.2 == b.2).filter(|same| same.iter().any(|c| c.3 & on != 0)) {
        let (number, up) = (same[0].2, bodies.faces[same[0].2 as usize].up);
        half.step[bodies.body(number)] += if up { 1 } else { -1 };
        half.faces[!up as usize].get_or_insert(number);
    }
    half.faces.iter().any(Option::is_some).then_some(half)
}

/// Add what faces cover of the lines in which others meet them.
fn meet(space: &mut Space, bodies: &Bodies, claims: &mut Vec<Claim>) {
    let (a, b) = bodies.near.split_at(bodies.near.partition_point(|f| (*f as usize) < bodies.second));
    let among = if bodies.alone() { a } else { b };
    let tree = Tree::new(among.iter().map(|f| (bodies.faces[*f as usize].reach, bodies.known[*f as usize])));
    let outlines = Outlines::new(space, bodies.faces, bodies.sides, &bodies.near);
    let mut near = vec![];
    let mut looks = [Look::default(), Look::default()];
    let (mut stretches, mut cuts) = (vec![], vec![]);
    for &f in a {
        near.clear();
        tree.near(&bodies.faces[f as usize].reach, bodies.known[f as usize], |k| near.push(among[k as usize]));
        near.retain(|g| *g > f);
        near.sort_unstable();
        'pairs: for &g in &near {
            let mut two = [f, g];
            let mut own = two.map(|f| outlines.of(f));
            if own[0].plane == own[1].plane {
                lie(space, bodies, two, own[1], &mut looks[0], claims);
                lie(space, bodies, [g, f], own[0], &mut looks[0], claims);
                continue;
            }
            let mut meets = [Meets::Not; 2];
            for k in 0..2 {
                meets[k] = looks[k].meets(space, own[k], own[1 - k].plane);
                if meets[k] == Meets::Not {
                    continue 'pairs;
                }
            }
            // One that goes along with borders alone claims those already.
            if meets == [Meets::Along; 2] {
                continue;
            }
            // Such a one is the first, or the smaller one: most often nothing of the other's
            // outline comes near what it has of the line.
            let size = two.map(|f| bodies.faces[f as usize].reach.size());
            if meets[1] == Meets::Along || meets[0] != Meets::Along && size[1] < size[0] {
                (two.swap(0, 1), own.swap(0, 1), meets.swap(0, 1), looks.swap(0, 1));
            }
            let [p, q] = own.map(|o| o.plane);
            let Some(line) = space.line(p, q) else { continue };
            stretches.clear();
            looks[0].cut(space, own[0], q, line, &mut stretches);
            looks[1].covered(space, own[1], p, &stretches, &mut cuts, |s, t| {
                let sides = two.into_iter().zip([s, t]).zip(meets);
                claims.extend(sides.filter(|c| c.1 == Meets::Through).map(|((face, side), _)| Claim { side, face, own: false }));
            });
        }
    }
}

/// Add what face `g`, which goes along `outline`, covers of the sides of `f`, which is in the same
/// plane.
fn lie(space: &mut Space, bodies: &Bodies, [f, g]: [u32; 2], outline: Outline, look: &mut Look, claims: &mut Vec<Claim>) {
    let reach = bodies.faces[g as usize].reach;
    let mut cuts = vec![];
    for side in bodies.sides(f).iter().filter(|s| s.on != BOTH) {
        let by = space.beside(side.line, outline.plane);
        if reach_of(space, side).meets(&reach) && look.meets(space, outline, by) != Meets::Not {
            look.covered(space, outline, by, &[*side], &mut cuts, |_, s| claims.push(Claim { side: s, face: g, own: false }));
        }
    }
}

/// A stretch of a line that is on faces of one plane.
struct Stretch {
    reach: Reach,
    side: Side,
    /// What `Bodies::known` says of two of the faces that have it as a side, or `NONE`.
    of: [u32; 2],
}

impl Stretch {
    /// Have both been divided where they meet? Those of faces that know each other are.
    fn knows(&self, other: &Stretch) -> bool {
        self.of.iter().any(|k| *k != NONE && other.of.contains(k))
    }
}

/// The points in which stretches of two lines cross or touch each other on a face, with either
/// line that is to be divided there.
fn crossings(space: &mut Space, bodies: &Bodies, claims: &[Claim]) -> Vec<(u32, u32)> {
    let known = |c: &Claim| if c.own { bodies.known[c.face as usize] } else { NONE };
    let mut order: Vec<(u32, u32, [u32; 2], u32)> = claims.iter().map(|c| (bodies.faces[c.face as usize].plane, c.side.line, c.side.ends, known(c))).collect();
    order.sort_unstable();
    order.dedup();
    let (mut marks, mut near) = (vec![], vec![]);
    for sheet in order.chunk_by(|a, b| a.0 == b.0) {
        if sheet[0].3 != NONE && sheet.iter().all(|c| c.3 == sheet[0].3) {
            continue;
        }
        let stretch = |same: &[(u32, u32, [u32; 2], u32)]| {
            let side = Side { line: same[0].1, ends: same[0].2, on: BOTH };
            Stretch { reach: reach_of(space, &side), side, of: [same[0].3, same.get(1).map_or(NONE, |c| c.3)] }
        };
        let all: Vec<Stretch> = sheet.chunk_by(|a, b| (a.1, a.2) == (b.1, b.2)).map(stretch).collect();
        let tree = Tree::new(all.iter().map(|s| (s.reach, s.of[0])));
        for (i, a) in all.iter().enumerate() {
            tree.near(&a.reach, a.of[0], |k| near.extend(Some(&all[k as usize]).filter(|b| k as usize > i && b.side.line != a.side.line && !b.knows(a)).map(|_| k)));
            near.sort_unstable();
            near.drain(..).for_each(|k| cross(space, sheet[0].0, [&a.side, &all[k as usize].side], &mut marks));
        }
    }
    marks
}

fn cross(space: &mut Space, plane: u32, two: [&Side; 2], marks: &mut Vec<(u32, u32)>) {
    let beside = two.map(|s| space.beside(s.line, plane));
    let at = [0, 1].map(|k| two[k].ends.map(|p| space.side(beside[1 - k], p)));
    match at.map(|[a, b]| a * b) {
        [-1, -1] => {
            let point = space.meet(two[0].line, beside[1]);
            marks.extend(two.map(|s| (s.line, point)));
        }
        [0, -1] => marks.push((two[1].line, two[0].ends[(at[0][0] != 0) as usize])),
        [-1, 0] => marks.push((two[0].line, two[1].ends[(at[1][0] != 0) as usize])),
        _ => {}
    }
}
