//! The corners of a net: one in each box for every sheet that runs through it.
//!
//! Crossings on lines around a face between two boxes come in pairs, for what
//! goes into a flat piece must come out of it. Following these pairs from face
//! to face around a box one comes back to where one began: that is one sheet.
//! Every edge between two corners belongs to one such pair, and so to exactly two
//! faces of the net, however the boxes lie.

use super::boxes::Cell;
use super::lines::{inside, Crossing};
use super::{bits, Asked, Body, GROUPS};
use em_base::{par, Aabb, Fx8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;
use std::ops::Range;

pub(super) const NONE: u32 = u32::MAX;

/// Where sheets meet in a box, or where one runs through it.
pub(super) struct Corner {
    pub p: V3,
    /// Parts whose surfaces meet here.
    pub parts: u64,
    /// Crossings around it, by their places in the list of all, each followed by
    /// the one that is its pair on the next face of the box.
    pub around: Range<usize>,
    cell: u32,
}

pub(super) struct Corners {
    pub all: Vec<Corner>,
    /// Crossings around each corner, one list after the other.
    pub order: Vec<u32>,
    /// For each of these whether an edge lies between it and the next one: they
    /// are of different parts, or only one is on a flat piece.
    pub edge: Vec<bool>,
    /// The corner of each crossing in each of the four boxes around it.
    pub of: Vec<[u32; 4]>,
    /// Pairs of crossings that follow each other in a box but have not the same
    /// corner in it; with each the place of the box around it.
    pub gaps: Vec<[(u32, usize); 2]>,
}

/// A crossing as one of the boxes around it sees it.
#[derive(Copy, Clone, Default)]
struct Seen {
    crossing: u32,
    /// The first and the last of its four places that the box takes up.
    places: [u8; 2],
    /// The boxes from which one comes to it and to which one goes on, going around
    /// it with the body on the left.
    beside: [u32; 2],
}

impl Crossing {
    /// Around the crossing with the body on the left: the place to which one goes
    /// `on` from the box at place `q`, or the one from which one has come to it,
    /// and the axis that crosses the face between.
    pub fn beside(&self, q: usize, on: bool) -> (usize, usize) {
        let step = if self.leaves == on { 1 } else { 3 };
        let last = if self.cells[(q + step) % 4] == self.cells[q] { (q + step) % 4 } else { q };
        let next = (last + step) % 4;
        // From the first place to the second it is the next axis, from there to
        // the third the one after that, and so on.
        let side = if step == 1 { last } else { next };
        (next, (self.axis + 1 + side % 2) % 3)
    }

    /// Itself as seen by all boxes around it.
    fn seen(&self, crossing: u32) -> impl Iterator<Item = (usize, Seen)> + '_ {
        let c = &self.cells;
        (0..4).filter(|&q| c[q] != c[(q + 3) % 4]).map(move |q| {
            let last = if c[(q + 1) % 4] == c[q] { (q + 1) % 4 } else { q };
            let ends = [c[(q + 3) % 4], c[(last + 1) % 4]];
            let beside = if self.leaves { ends } else { [ends[1], ends[0]] };
            (c[q] as usize, Seen { crossing, places: [q as u8, last as u8], beside })
        })
    }
}

impl Corners {
    pub fn new(body: &impl Body, crossings: &[Crossing], cells: &[Cell], plain: u64) -> Corners {
        // The crossings of all boxes in one list, those of each in a row.
        let mut first = vec![0; cells.len() + 1];
        crossings.iter().for_each(|c| c.seen(0).for_each(|(cell, _)| first[cell + 1] += 1));
        (1..first.len()).for_each(|k| first[k] += first[k - 1]);
        let (mut seen, mut end) = (vec![Seen::default(); first[cells.len()]], first.clone());
        for (c, k) in crossings.iter().zip(0..) {
            for (cell, s) in c.seen(k) {
                seen[end[cell]] = s;
                end[cell] += 1;
            }
        }
        let count = seen.len();
        let mut out = Corners { all: vec![], order: Vec::with_capacity(count), edge: Vec::with_capacity(count), of: vec![[NONE; 4]; crossings.len()], gaps: vec![] };
        let (mut done, mut around, mut rings) = (vec![false; count], vec![], vec![]);
        for (cell, own) in cells.iter().enumerate() {
            // Amidst flat faces nothing needs a corner.
            if own.quiet && own.parts & plain == own.parts {
                continue;
            }
            let ring = Ring { body, crossings, cells, cell, seen: &seen[first[cell]..first[cell + 1]] };
            let done = &mut done[first[cell]..first[cell + 1]];
            for start in 0..done.len() {
                let mut at = start;
                while !std::mem::replace(&mut done[at], true) {
                    around.push(at);
                    at = ring.next(at);
                }
                if !around.is_empty() {
                    ring.split(std::mem::take(&mut around), &mut rings, &mut out.gaps);
                    rings.drain(..).for_each(|r| out.push(&ring, &r));
                }
            }
        }
        out
    }

    /// A corner with these crossings of a box around it.
    fn push(&mut self, ring: &Ring<impl Body>, around: &[usize]) {
        let (from, mut parts, mut sum) = (self.order.len(), 0, V3::ZERO);
        for (k, &at) in around.iter().enumerate() {
            let s = ring.seen[at];
            let c = &ring.crossings[s.crossing as usize];
            (parts, sum) = (parts | 1 << c.part, sum + c.p);
            s.places.iter().for_each(|&q| self.of[s.crossing as usize][q as usize] = self.all.len() as u32);
            self.order.push(s.crossing);
            self.edge.push(ring.sort(at) != ring.sort(around[(k + 1) % around.len()]));
        }
        self.all.push(Corner { p: sum * (1.0 / around.len() as f32), parts, around: from..self.order.len(), cell: ring.cell as u32 });
    }

    /// The first place around a crossing of the box that has a corner.
    pub fn place_of(&self, crossing: u32, corner: u32) -> usize {
        self.of[crossing as usize].iter().position(|&o| o == corner).expect("a corner lies in one of the boxes around each of its crossings")
    }
}

/// The crossings that one box has.
struct Ring<'a, B: Body> {
    body: &'a B,
    crossings: &'a [Crossing],
    cells: &'a [Cell],
    cell: usize,
    seen: &'a [Seen],
}

impl<B: Body> Ring<'_, B> {
    /// The surface that a crossing is on.
    fn sort(&self, at: usize) -> (usize, bool) {
        let c = &self.crossings[self.seen[at].crossing as usize];
        (c.part, c.flat)
    }

    /// Around a box one may come to the same surface twice, as where an edge leaves
    /// it for a moment and returns. No corner can be on the edge in both places, so
    /// such a ring becomes two, each with a share of that surface; between them
    /// is a gap that has to be closed.
    fn split(&self, around: Vec<usize>, out: &mut Vec<Vec<usize>>, gaps: &mut Vec<[(u32, usize); 2]>) {
        let n = around.len();
        let sort = |k: usize| self.sort(around[k % n]);
        if (0..n).filter(|&k| sort(k) != sort(k + 1)).count() > 3 {
            let joints: Vec<usize> = (0..n).filter(|&k| sort(k) == sort(k + 1)).collect();
            for (k, &i) in joints.iter().enumerate() {
                let apart = |j: usize| sort(j) == sort(i) && (i..j).any(|m| sort(m) != sort(i)) && (j..n + i).any(|m| sort(m) != sort(i));
                if let Some(&j) = joints[k + 1..].iter().find(|&&j| apart(j)) {
                    // Two that follow each other only since the ring was cut there before
                    // have no face of the box between them.
                    for m in [i, j].into_iter().filter(|&m| self.next(around[m % n]) == around[(m + 1) % n]) {
                        gaps.push([m, m + 1].map(|m| {
                            let s = &self.seen[around[m % n]];
                            (s.crossing, s.places[0] as usize)
                        }));
                    }
                    self.split(around[i + 1..=j].to_vec(), out, gaps);
                    return self.split([&around[j + 1..], &around[..=i]].concat(), out, gaps);
                }
            }
        }
        out.push(around);
    }

    /// The pair of a crossing on the face over which one goes on from it.
    fn next(&self, at: usize) -> usize {
        let other = self.seen[at].beside[1];
        let mut those = (0..self.seen.len()).filter(|&k| self.seen[k].beside[0] == other);
        match (those.next(), those.next()) {
            (Some(one), None) => one,
            (None, _) => at,
            // Several sheets run over the same face.
            _ => {
                let on = self.seen.iter().filter(|s| s.beside.contains(&other)).map(|s| s.crossing);
                let pair = self.pair(self.seen[at].crossing, on.collect(), other as usize);
                self.seen.iter().position(|s| Some(s.crossing) == pair).unwrap_or(at)
            }
        }
    }

    /// The pair of crossing `of` among those `on` the face towards another box.
    /// Pairs do not cross each other, so there are always two next to each other
    /// around the face. The answer hangs on nothing but the face, so that both
    /// boxes come to the same.
    fn pair(&self, of: u32, on: Vec<u32>, other: usize) -> Option<u32> {
        let (a, b) = (&self.cells[self.cell].b, &self.cells[other].b);
        let face = Aabb::new(a.lo.max(b.lo), a.hi.min(b.hi));
        let size = face.size();
        let up = (0..3).find(|&k| size[k] <= 0.0)?;
        let (u, v) = ((up + 1) % 3, (up + 2) % 3);
        // How far each is on a way around the face, and whether the body ends
        // there for one who goes that way.
        let place = |k: u32| {
            let c = &self.crossings[k as usize];
            let (q, across) = (c.p - face.lo, if c.axis == u { v } else { u });
            match (c.axis == u, q[across] > face.hi[across] - c.p[across]) {
                (true, false) => (q[u], c.leaves, k),
                (false, true) => (size[u] + q[v], c.leaves, k),
                (true, true) => (2.0 * size[u] + size[v] - q[u], !c.leaves, k),
                (false, false) => (2.0 * (size[u] + size[v]) - q[v], !c.leaves, k),
            }
        };
        let mut ring: Vec<(f32, bool, u32)> = on.into_iter().map(place).collect();
        ring.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        let part = |k: u32| self.crossings[k as usize].part;
        let twice = ring.iter().all(|a| ring.iter().filter(|b| part(a.2) == part(b.2)).count() == 2);
        // Sheets of different parts tell for themselves. Where they do not, as when an
        // edge runs through the face, the middle tells whether what is in it holds
        // together or what is around it.
        let mean = ring.iter().fold(V3::ZERO, |sum, r| sum + self.crossings[r.2 as usize].p) * (1.0 / ring.len() as f32);
        let mut within = None;
        while ring.len() > 1 {
            let next = |k: usize| &ring[(k + 1) % ring.len()];
            let mut turns = (0..ring.len()).filter(|&k| ring[k].1 != next(k).1);
            let own = turns.clone().find(|&k| twice && part(ring[k].2) == part(next(k).2));
            let k = own.or_else(|| {
                let within = *within.get_or_insert_with(|| self.body.known(inside(self.body, &mut B::Memory::default(), mean), 0).0);
                turns.find(|&k| ring[k].1 == within)
            })?;
            let two = [ring[k].2, ring[(k + 1) % ring.len()].2];
            if two.contains(&of) {
                return Some(two[(two[0] == of) as usize]);
            }
            ring.retain(|r| !two.contains(&r.2));
        }
        None
    }
}

/// A point on its way to where some surfaces meet.
#[derive(Copy, Clone)]
struct Place {
    p: V3,
    parts: u64,
    /// Those of them that do not tell where to go.
    loose: u64,
    /// An axis along which it must not move.
    held: Option<usize>,
    /// It must not go further than this from where it began.
    reach: f32,
}

/// Up to eight such points.
struct Places {
    from: V3x8,
    p: V3x8,
    /// Parts, and for which of the points they count.
    parts: Vec<(usize, Mx8)>,
    held: [Mx8; 3],
    reach: Fx8,
}

impl Places {
    fn new(some: &[Place]) -> Places {
        let of = |l: usize| &some[l.min(some.len() - 1)];
        let p = V3x8::from_lanes(|l| of(l).p);
        let lanes = |f: &dyn Fn(&Place) -> bool| Mx8::from_bits((0..LANES).fold(0, |m, l| m | (f(of(l)) as u32) << l));
        let parts = bits(some.iter().fold(0, |all, s| all | s.parts)).map(|k| (k, lanes(&|s| (s.parts & !s.loose) >> k & 1 == 1))).collect();
        let held = [0, 1, 2].map(|a| lanes(&|s| s.held == Some(a)));
        Places { from: p, p, parts, held, reach: Fx8::from_array(std::array::from_fn(|l| of(l).reach)) }
    }

    /// Go to where the planes meet that touch the surfaces at this point [Newton],
    /// by the shortest way if that is a line or a plane. `at` gives what the body
    /// says of the point: number `c` of part `k`. Whether all have come to rest.
    fn step(&mut self, at: impl Fn(usize, usize) -> Fx8) -> bool {
        let (mut shift, mut ways) = (V3x8::zero(), [V3x8::zero(); 3]);
        let mut meet = |on: Mx8, n: V3x8, h: Fx8| {
            // Only what no plane before has asked for is still free.
            let free = ways.iter().fold(n, |r, w| r - *w * w.dot(n));
            let l = free.len();
            let on = on & l.gt(Fx8::splat(0.02));
            let way = free * on.select(l, Fx8::one()).recip();
            shift = V3x8::select(on, shift - way * ((h + n.dot(shift)) / l), shift);
            ways = [V3x8::select(on, way, ways[0]), V3x8::select(on, ways[0], ways[1]), V3x8::select(on, ways[1], ways[2])];
        };
        for (a, on) in self.held.iter().enumerate().filter(|(_, on)| on.any()) {
            let one = |k: usize| Fx8::splat((k == a) as u8 as f32);
            meet(*on, V3x8::new(one(0), one(1), one(2)), Fx8::zero());
        }
        for &(k, on) in &self.parts {
            let slope = V3x8::new(at(k, 1), at(k, 2), at(k, 3));
            let unit = slope.len().max(Fx8::splat(1e-20)).recip();
            meet(on, slope * unit, at(k, 0) * unit);
        }
        let known = shift.x.is_finite() & shift.y.is_finite() & shift.z.is_finite();
        let to = self.p + V3x8::select(known, shift, V3x8::zero()) - self.from;
        let far = to.len();
        let p = self.from + to * far.gt(self.reach).select(self.reach / far, Fx8::one());
        let still = (p - self.p).len().lt(self.reach * 1e-5).all();
        self.p = p;
        still
    }
}

/// Places that one thread moves at a time.
const BATCH: usize = 16 * GROUPS * LANES;

/// Move all places to where they belong, and tell which way the surfaces face
/// there, one after the other for each place.
fn settle<B: Body>(body: &B, places: &mut [Place]) -> Vec<V3> {
    let ways = par::map_into(places.chunks_mut(BATCH).collect(), |_, some| {
        let (mut memory, mut out, mut ways) = (B::Memory::default(), vec![Fx8::zero(); body.parts() * 4 * GROUPS], vec![]);
        for some in some.chunks_mut(GROUPS * LANES) {
            body.only(&mut memory, Asked::Slopes, some.iter().fold(0, |all, s| all | s.parts));
            let mut groups: Vec<Places> = some.chunks(LANES).map(Places::new).collect();
            // Every step makes about twice as many digits right.
            for _ in 0..8 {
                let at: Vec<V3x8> = groups.iter().map(|g| g.p).collect();
                body.at(&mut memory, Asked::Slopes, &at, &mut out);
                let still = groups.iter_mut().enumerate().fold(true, |still, (g, places)| places.step(|k, c| out[(k * 4 + c) * GROUPS + g]) & still);
                if still {
                    break;
                }
            }
            for (i, s) in some.iter_mut().enumerate() {
                let (g, l) = (i / LANES, i % LANES);
                let way = |k: usize| V3x8::new(out[(k * 4 + 1) * GROUPS + g], out[(k * 4 + 2) * GROUPS + g], out[(k * 4 + 3) * GROUPS + g]).lane(l).norm();
                s.p = groups[g].p.lane(l);
                ways.extend(bits(s.parts).map(way));
            }
        }
        ways
    });
    ways.concat()
}

/// A corner at which a function jumps. How its surface runs there one sees only
/// beside the jump.
struct Ledge {
    place: usize,
    /// The first of its ways.
    ways: usize,
    /// Which of the places beside jumps are its own.
    own: Range<usize>,
    /// Where it jumps, and the axis on which one meets that.
    at: Option<(V3, usize)>,
    /// The box that it is in.
    cell: u32,
}

/// From `p` to where these planes meet, each given by the way it faces and a
/// place on it, and the ways that lead there. If that is a line or a plane, to where
/// it is closest to `toward`.
fn meeting(mut p: V3, planes: &[(V3, V3)], toward: Option<V3>) -> (V3, Vec<V3>) {
    let mut ways: Vec<V3> = vec![];
    for (n, on) in planes {
        let free = ways.iter().fold(*n, |r, w| r - *w * w.dot(*n));
        let l = free.len();
        if l > 0.02 {
            p -= free * (n.dot(p - *on) / (l * l));
            ways.push(free * (1.0 / l));
        }
    }
    let d = toward.map_or(V3::ZERO, |t| t - p);
    (p + ways.iter().fold(d, |r, w| r - *w * w.dot(d)), ways)
}

/// Between which places box `b` holds the line through `p` that runs `way`, by how far
/// they are from there. Nothing if the line misses it.
fn stretch(b: &Aabb, p: V3, way: V3) -> Option<[f32; 2]> {
    let mut ends = [f32::MIN, f32::MAX];
    for a in (0..3).filter(|&a| way[a].abs() > 1e-6) {
        let two = [b.lo[a], b.hi[a]].map(|side| (side - p[a]) / way[a]);
        ends = [ends[0].max(two[0].min(two[1])), ends[1].min(two[0].max(two[1]))];
    }
    (ends[0] < ends[1]).then_some(ends)
}

/// How far it is from `p` along `way` to where part `part` jumps between these `ends`:
/// to the closest place, if there is one.
fn brink<B: Body>(body: &B, part: usize, p: V3, way: V3, mut ends: [f32; 2]) -> Option<f32> {
    let (mut memory, mut values) = (B::Memory::default(), vec![Fx8::zero(); body.parts() * GROUPS]);
    body.only(&mut memory, Asked::Values, 1 << part);
    let mut high = 0.0;
    for _ in 0..6 {
        let at = |k: usize| ends[0] + (ends[1] - ends[0]) * k as f32 / (LANES - 1) as f32;
        body.at(&mut memory, Asked::Values, &[V3x8::from_lanes(|k| p + way * at(k))], &mut values);
        let v = values[part * GROUPS];
        // It rises as much from each place to the next, but for where it jumps.
        let rise: [f32; LANES - 1] = from_fn(|k| v.lane(k + 1) - v.lane(k));
        let mut order = rise;
        order.sort_by(f32::total_cmp);
        let jump = rise.map(|r| (r - order[LANES / 2 - 1]).abs());
        let most = jump.iter().copied().fold(0.0, f32::max);
        high = most.max(high);
        if most <= 0.5 * high {
            return None;
        }
        let these = (0..LANES - 1).filter(|&k| jump[k] > 0.6 * most).map(|k| [at(k), at(k + 1)]);
        ends = these.min_by(|a, b| (a[0] + a[1]).abs().total_cmp(&(b[0] + b[1]).abs()))?;
    }
    Some(0.5 * (ends[0] + ends[1]))
}

impl Ledge {
    /// Where it lies if these planes meet there. `p` is a place on those that do not
    /// jump, and part `part` does so.
    fn corner<B: Body>(&self, body: &B, b: &Aabb, part: usize, p: V3, planes: &[(V3, V3)]) -> V3 {
        let (mut p, ways) = meeting(p, planes, self.at.map(|at| at.0));
        // It mostly jumps straight across an axis.
        let jump = self.at.map(|(at, axis)| (at, axis, [V3::X, V3::Y, V3::Z][axis]));
        let (way, least) = match (&ways[..], jump) {
            // Along the line in which they meet, or in the only plane, unless that lies
            // about as the jump does.
            ([m, n], _) => (m.cross(*n), 0.02),
            ([n], Some((_, _, across))) => (across - *n * n.dot(across), 0.3),
            _ => return p,
        };
        if way.len() < least {
            return p;
        }
        let way = way.norm();
        if let Some((at, axis, across)) = jump.filter(|j| way[j.1].abs() > 0.02) {
            p += way * ((at[axis] - p[axis]) / way[axis]);
            if let [n] = ways[..] {
                let edge = n.cross(across).norm();
                p += stretch(b, p, edge).map_or(V3::ZERO, |ends| edge * 0f32.clamp(ends[0], ends[1]));
            }
        }
        let Some([from, to]) = stretch(b, p, way) else { return p };
        // It may jump just on the side of the box.
        let hair = (to - from) * 1e-3;
        p + way * brink(body, part, p, way, [from - hair, to + hair]).unwrap_or(0f32.clamp(from, to))
    }
}

impl Corners {
    /// Put the corners where they belong that somebody needs: not those amidst a
    /// flat face, and not those on a straight edge between two. For each corner
    /// this gives the first of the directions in which its surfaces face, or
    /// `NONE`, and all directions.
    pub fn place(&mut self, body: &impl Body, crossings: &[Crossing], cells: &[Cell]) -> (Vec<u32>, Vec<V3>) {
        let (mut first, mut count) = (vec![NONE; self.all.len()], 0);
        let (mut places, mut ends) = (Vec::with_capacity(self.all.len()), vec![]);
        let (mut ledges, mut beside) = (vec![], vec![]);
        for (k, c) in self.all.iter().enumerate() {
            let edges = c.around.clone().filter(|&at| self.edge[at]).count();
            if edges < 3 && c.around.clone().all(|at| crossings[self.order[at] as usize].flat) {
                continue;
            }
            (first[k], count) = (count, count + c.parts.count_ones());
            let reach = cells[c.cell as usize].b.size().len();
            let start = Place { p: c.p, parts: c.parts, loose: 0, held: None, reach };
            let leaps = cells[c.cell as usize].leaps & c.parts;
            if leaps != 0 {
                let mean = |jump: bool, parts: u64| {
                    let these = c.around.clone().map(|at| &crossings[self.order[at] as usize]).filter(|x| x.jump == jump && parts >> x.part & 1 == 1);
                    let (n, sum, axis) = these.fold((0, V3::ZERO, 0), |(n, sum, _), x| (n + 1, sum + x.p, x.axis));
                    (n > 0).then(|| (sum * (1.0 / n as f32), axis))
                };
                let from = beside.len();
                beside.extend(bits(leaps).filter_map(|k| Some(Place { p: mean(false, 1 << k)?.0, parts: 1 << k, ..start })));
                ledges.push(Ledge { place: places.len(), ways: first[k] as usize, own: from..beside.len(), at: mean(true, leaps), cell: c.cell });
                places.push(Place { loose: leaps, ..start });
                continue;
            }
            places.push(start);
            // An edge that runs through the box gets its corner half way between
            // where it comes in and where it goes out: so corners follow each
            // other along it in the order of their boxes, evenly.
            let after = |at: usize| if at + 1 == c.around.end { c.around.start } else { at + 1 };
            let part = |at: usize| crossings[self.order[at] as usize].part;
            let turns: Vec<usize> = c.around.clone().filter(|&at| part(at) != part(after(at))).collect();
            if turns.len() == 2 {
                for at in turns {
                    let next = after(at);
                    let (x, y) = (&crossings[self.order[at] as usize], &crossings[self.order[next] as usize]);
                    let across = x.beside(self.place_of(self.order[at], k as u32), true).1;
                    ends.push((places.len() - 1, Place { p: (x.p + y.p) * 0.5, held: Some(across), ..start }));
                }
            }
        }
        let (of, mut ends): (Vec<usize>, Vec<Place>) = ends.into_iter().unzip();
        settle(body, &mut ends);
        for (of, two) in of.chunks(2).zip(ends.chunks(2)) {
            places[of[0]].p = (two[0].p + two[1].p) * 0.5;
        }
        let (sides, mut ways) = (settle(body, &mut beside), settle(body, &mut places));
        for l in ledges {
            let s = &mut places[l.place];
            let of = |part: u64| l.ways + (s.parts & (part - 1)).count_ones() as usize;
            l.own.clone().for_each(|k| ways[of(beside[k].parts)] = sides[k]);
            let mut planes: Vec<(V3, V3)> = l.own.clone().map(|k| (sides[k], beside[k].p)).collect();
            planes.extend(bits(s.parts & !s.loose).map(|k| (ways[of(1 << k)], s.p)));
            let b = &cells[l.cell as usize].b;
            // Planes that only touch what is round may meet far from there.
            s.p = l.corner(body, b, s.loose.trailing_zeros() as usize, s.p, &planes).max(b.lo).min(b.hi);
        }
        let used = self.all.iter_mut().zip(&first).filter(|(_, f)| **f != NONE);
        used.zip(&places).for_each(|((c, _), place)| c.p = place.p);
        // Two boxes beside each other may both have found the corner that lies between
        // them, but for the last digits.
        for (a, b) in self.of.iter().flat_map(|of| (0..4).map(|k| (of[k], of[(k + 1) % 4]))) {
            if a != b && [a, b].iter().all(|&c| c != NONE && first[c as usize] != NONE) {
                let (p, c) = (self.all[a as usize].p, &mut self.all[b as usize]);
                let near = 1e-4 * cells[c.cell as usize].b.size().len();
                if (c.p - p).len2() < near * near {
                    c.p = p;
                }
            }
        }
        (first, ways)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Mix;
    use super::*;

    /// There the box beside has the same gap, or a face closes it. Between two crossings
    /// that only come together where the ring was cut before there is neither.
    #[test]
    fn a_ring_cut_in_three_has_gaps_only_on_the_faces_of_its_box() {
        let body = Mix { parts: vec![], is: Box::new(|_| false) };
        let one = |part| Crossing { p: V3::ZERO, axis: 0, part, flat: false, jump: false, leaves: true, cells: [0; 4] };
        let crossings: Vec<Crossing> = [0, 0, 1, 0, 0, 1, 0, 0, 1].map(one).into();
        let seen: Vec<Seen> = (0..9).map(|k| Seen { crossing: k, places: [0; 2], beside: [k, (k + 1) % 9] }).collect();
        let ring = Ring { body: &body, crossings: &crossings, cells: &[], cell: 0, seen: &seen };
        let (mut rings, mut gaps) = (vec![], vec![]);
        ring.split((0..9).collect(), &mut rings, &mut gaps);
        assert_eq!((rings.len(), gaps.len()), (3, 3), "{rings:?} {gaps:?}");
        assert!(gaps.iter().all(|[a, b]| (a.0 + 1) % 9 == b.0), "{gaps:?}");
    }
}
