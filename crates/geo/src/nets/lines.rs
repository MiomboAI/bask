//! Lines at which boxes meet, and where they run through the surface.

use super::boxes::{halves, Cell, Node};
use super::{bits, Asked, Body, GROUPS};
use em_base::{par, Aabb, Fx8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;

/// A stretch along an axis with the same boxes all along it: four, in the order
/// in which one meets them going from the next axis to the one after that, the
/// first on the lower side of both. One that lies on a face of a larger box has
/// that box twice.
struct Line {
    axis: usize,
    from: V3,
    to: f32,
    cells: [u32; 4],
}

impl Line {
    /// The place that lies this share of it from its lower end.
    fn at(&self, share: f32) -> V3 {
        with(self.from, self.axis, self.from[self.axis] + (self.to - self.from[self.axis]) * share)
    }
}

/// A place where a line runs through the surface of the body.
pub(super) struct Crossing {
    pub p: V3,
    pub axis: usize,
    /// The part whose surface that is.
    pub part: usize,
    /// It is flat in all the boxes around.
    pub flat: bool,
    /// Its function does not run through nothing here but jumps over it.
    pub jump: bool,
    /// The body ends here for one who goes up the axis.
    pub leaves: bool,
    pub cells: [u32; 4],
}

/// Lines that a body is asked about at once, and those of which one thread takes
/// care at a time.
const LINES: usize = GROUPS / 2 * LANES;
const BATCH: usize = 32 * LINES;

/// What is thinner than this share of all that is looked at is not there: numbers
/// tell no more than that.
const NOTHING: f32 = 3e-6;

/// All places where a line between cells runs through the surface. `plain` are
/// parts that are flat wherever there is something of them; amidst boxes with
/// nothing but these, and no edges, there are no lines worth looking at.
pub(super) fn crossings<B: Body>(body: &B, root: Aabb, nodes: &[Node], cells: &[Cell], plain: u64) -> Vec<Crossing> {
    let mut walk = Walk { nodes, cells, plain, lines: vec![] };
    walk.within(0, root);
    let lines = walk.lines;
    let close = root.size().len() * NOTHING;
    let found = par::map(lines.len().div_ceil(BATCH), |k| {
        let (mut memory, mut values, mut out) = (B::Memory::default(), vec![Fx8::zero(); body.parts() * GROUPS], vec![]);
        // Of eight lines those that begin and those that end inside of each part.
        let mut inside = vec![[0u32; 2]; body.parts()];
        for some in lines[k * BATCH..lines.len().min((k + 1) * BATCH)].chunks(LINES) {
            let of = |g: usize, l: usize| &some[(g / 2 * LANES + l).min(some.len() - 1)];
            // On others than the parts of the boxes around it nothing hangs.
            let near: Vec<u64> = some.iter().map(|l| l.cells.iter().fold(0, |all, &c| all | cells[c as usize].parts)).collect();
            let these = near.iter().fold(0, |all, near| all | near);
            body.only(&mut memory, Asked::Values, these);
            let ends: [V3x8; GROUPS] = from_fn(|g| V3x8::from_lanes(|l| if g % 2 == 0 { of(g, l).from } else { with(of(g, l).from, of(g, l).axis, of(g, l).to) }));
            body.at(&mut memory, Asked::Values, &ends[..some.len().div_ceil(LANES) * 2], &mut values);
            for (g, (some, near)) in some.chunks(LANES).zip(near.chunks(LANES)).enumerate() {
                let value = |part: usize, end: usize| values[part * GROUPS + 2 * g + end];
                for part in bits(these) {
                    let on = near.iter().zip(0..).fold(0, |m, (near, l)| m | ((near >> part & 1) as u32) << l);
                    inside[part] = [0, 1].map(|end| value(part, end).lt(Fx8::zero()).bits() & on);
                }
                let turned = |part: usize| inside[part][0] ^ inside[part][1];
                let change = bits(these).fold(0, |all, part| all | turned(part));
                if change == 0 {
                    continue;
                }
                let mut turns: Vec<(usize, [Turn; LANES])> = vec![];
                for part in bits(these).filter(|&part| turned(part) != 0) {
                    turns.push((part, turn(body, &mut memory, cells, some, part, [value(part, 0), value(part, 1)], turned(part))));
                }
                for l in Mx8::from_bits(change).each() {
                    let known = cells[some[l].cells[0] as usize].inside & !near[l];
                    let sets = [0, 1].map(|end| bits(near[l]).fold(known, |set, part| set | ((inside[part][end] >> l & 1) as u64) << part));
                    let these = turns.iter().filter(|(part, _)| turned(*part) >> l & 1 == 1).map(|(part, t)| (t[l], *part)).collect();
                    through(body, &mut memory, cells, &some[l], close, plain, sets, these, &mut out);
                }
            }
        }
        out
    });
    found.into_iter().flatten().collect()
}

fn with(mut p: V3, axis: usize, at: f32) -> V3 {
    p[axis] = at;
    p
}

/// Where on a line, as a share of it, a part changes sides, and whether it jumps
/// there.
#[derive(Copy, Clone, Default)]
struct Turn {
    at: f32,
    jump: bool,
}

/// Where part `part` changes sides on those of up to eight lines that are in
/// `these`; `ends` are its values at both of their ends. In boxes as simple as
/// these it runs all but straight from one end to the other, unless it is wild in
/// one of them.
fn turn<B: Body>(body: &B, m: &mut B::Memory, cells: &[Cell], lines: &[Line], part: usize, ends: [Fx8; 2], these: u32) -> [Turn; LANES] {
    let [a, b] = ends;
    let at = a / (a - b);
    let mut out = from_fn(|l| Turn { at: at.lane(l), jump: false });
    let wild = lines.iter().zip(0..).filter(|(line, _)| line.cells.iter().any(|&c| cells[c as usize].wild >> part & 1 == 1)).fold(0, |m, (_, l)| m | 1u32 << l) & these;
    if wild != 0 {
        body.only(m, Asked::Values, 1 << part);
        let mut value = |p: V3x8| {
            let mut values = vec![Fx8::zero(); body.parts() * GROUPS];
            body.at(m, Asked::Values, &[p], &mut values);
            values[part * GROUPS]
        };
        let v = value(V3x8::from_lanes(|l| lines.get(l).map_or(V3::ZERO, |line| line.at(at.lane(l)))));
        // Still as far from nothing as one of the ends: it has not run there.
        let far = v.abs().gt((v * a).gt(Fx8::zero()).select(a, b).abs() * 0.5);
        for l in far.each().filter(|l| wild >> l & 1 == 1) {
            let (mut t, mut v) = ([0.0, 1.0], ends.map(|v| v.lane(l)));
            for _ in 0..5 {
                let some: [f32; LANES] = from_fn(|k| t[0] + (t[1] - t[0]) * (k + 1) as f32 / (LANES + 1) as f32);
                let all = value(V3x8::from_lanes(|k| lines[l].at(some[k])));
                let k = (0..LANES).find(|&k| (all.lane(k) < 0.0) != (v[0] < 0.0)).unwrap_or(LANES);
                if k > 0 {
                    (t[0], v[0]) = (some[k - 1], all.lane(k - 1));
                }
                if k < LANES {
                    (t[1], v[1]) = (some[k], all.lane(k));
                }
            }
            out[l] = Turn { at: 0.5 * (t[0] + t[1]), jump: (v[0] - v[1]).abs() > 0.1 * (a.lane(l) - b.lane(l)).abs() };
        }
    }
    out
}

/// Where the body begins and ends on line `l`, by the places at which its parts
/// change sides. What lies between two of these is asked for, not guessed: they
/// may be as good as one, if they are no further apart than `close`. `sets` are
/// the parts that its ends are inside of.
fn through<B: Body>(body: &B, m: &mut B::Memory, cells: &[Cell], l: &Line, close: f32, plain: u64, sets: [u64; 2], mut turns: Vec<(Turn, usize)>, out: &mut Vec<Crossing>) {
    let long = l.to - l.from[l.axis];
    let is = |set: u64| body.known(set, 0).0;
    // What the line only grazes is not met at all.
    let met = sets[0] ^ sets[1];
    if turns.len() > 1 {
        body.only(m, Asked::Values, met);
    }
    turns.sort_by(|a, b| a.0.at.total_cmp(&b.0.at));
    let mut now = sets[0];
    for (k, (turn, _)) in turns.iter().enumerate() {
        let next = match turns.get(k + 1) {
            Some((next, _)) if (next.at - turn.at) * long < close => continue,
            Some((next, _)) => sets[0] & !met | inside(body, m, l.at((turn.at + next.at) * 0.5)) & met,
            None => sets[1],
        };
        if is(now) != is(next) {
            // Where several surfaces lie on each other only one may be that of the body: one
            // that the boxes around know of, better one that runs there than one that jumps,
            // and better a plane than what only touches it here.
            let known = l.cells.iter().fold(u64::MAX, |all, &c| all & cells[c as usize].parts);
            let mut changed: Vec<&(Turn, usize)> = turns.iter().filter(|(_, part)| (now ^ next) >> part & 1 == 1).collect();
            changed.sort_by_key(|(turn, part)| (known >> part & 1 == 0, turn.jump, plain >> part & 1 == 0, *part));
            let alone = changed.iter().find(|(_, part)| is(now ^ 1 << part) != is(now));
            let &&(Turn { at, jump }, part) = alone.or(changed.first()).expect("something has changed");
            let flat = l.cells.iter().all(|&c| cells[c as usize].flat >> part & 1 == 1);
            out.push(Crossing { p: l.at(at), axis: l.axis, part, flat, jump, leaves: is(now), cells: l.cells });
        }
        now = next;
    }
}

/// The parts that a point is inside of, among those for which `m` is there.
pub(super) fn inside<B: Body>(body: &B, m: &mut B::Memory, p: V3) -> u64 {
    let mut values = vec![Fx8::zero(); body.parts() * GROUPS];
    body.at(m, Asked::Values, &[V3x8::splat(p)], &mut values);
    (0..body.parts()).filter(|k| values[k * GROUPS].lane(0) < 0.0).fold(0, |m, k| m | 1 << k)
}

/// A walk through all boxes and the faces between them.
struct Walk<'a> {
    nodes: &'a [Node],
    cells: &'a [Cell],
    plain: u64,
    lines: Vec<Line>,
}

impl Walk<'_> {
    fn even(&self, n: u32) -> bool {
        matches!(self.nodes[n as usize], Node::Even)
    }

    /// Lines within node `n`, which fills `b`.
    fn within(&mut self, n: u32, b: Aabb) {
        if let Node::Cut { axis, at, halves: [below, above] } = self.nodes[n as usize] {
            let [lower, upper] = halves(&b, axis, at);
            self.within(below, lower);
            self.within(above, upper);
            self.between([below, above], axis, at, b);
        }
    }

    /// Lines on the face between two nodes, which is where `b` is cut at `level`
    /// on an axis.
    fn between(&mut self, mut two: [u32; 2], up: usize, level: f32, b: Aabb) {
        loop {
            if two.iter().any(|&n| self.even(n)) {
                return;
            }
            let cut = |side: usize| match self.nodes[two[side] as usize] {
                Node::Cut { axis, at, halves } => Some((side, axis, at, halves)),
                _ => None,
            };
            let Some((side, axis, at, halves)) = cut(0).or(cut(1)) else { return };
            if axis == up {
                // The half that touches the face.
                two[side] = halves[1 - side];
            } else if at <= b.lo[axis] {
                two[side] = halves[1];
            } else if at >= b.hi[axis] {
                two[side] = halves[0];
            } else {
                let with = |half: u32| if side == 0 { [half, two[1]] } else { [two[0], half] };
                let parts = self::halves(&b, axis, at);
                self.between(with(halves[0]), up, level, parts[0]);
                self.between(with(halves[1]), up, level, parts[1]);
                let along = 3 - up - axis;
                let mut around = [0; 4];
                for (over, beyond) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let place = if up == (along + 1) % 3 { [over, beyond] } else { [beyond, over] };
                    around[[[0, 3], [1, 2]][place[0]][place[1]]] = with(halves[beyond])[over];
                }
                let mut from = b.lo;
                (from[up], from[axis]) = (level, at);
                return self.along(around, along, from, b.hi[along]);
            }
        }
    }

    /// Lines along an axis from one place on it to another, with these nodes
    /// around.
    fn along(&mut self, mut around: [u32; 4], axis: usize, from: V3, to: f32) {
        // Below or above the line on the next axis and on the one after that.
        const SIDES: [[usize; 2]; 4] = [[0, 0], [1, 0], [1, 1], [0, 1]];
        loop {
            if around.iter().any(|&n| self.even(n)) {
                return;
            }
            let cut = (0..4).find_map(|q| match self.nodes[around[q] as usize] {
                Node::Cut { axis, at, halves } => Some((q, axis, at, halves)),
                _ => None,
            });
            let Some((q, across, at, halves)) = cut else { break };
            if across != axis {
                let above = SIDES[q][(across + 2 - axis) % 3];
                // The half next to the line on this side of it.
                let half = if above == 1 { at <= from[across] } else { at < from[across] };
                around[q] = halves[half as usize];
            } else if at <= from[axis] {
                around[q] = halves[1];
            } else if at >= to {
                around[q] = halves[0];
            } else {
                let mut with = around;
                with[q] = halves[0];
                self.along(with, axis, from, at);
                with[q] = halves[1];
                return self.along(with, axis, self::with(from, axis, at), to);
            }
        }
        let cells = around.map(|n| match self.nodes[n as usize] {
            Node::Cell(c) => c,
            _ => unreachable!("nothing is left to cut"),
        });
        let parts = self.cells[cells[0] as usize].parts;
        let skip = |c: &Cell| c.quiet && c.parts == parts;
        if parts & self.plain != parts || !cells.iter().all(|&c| skip(&self.cells[c as usize])) {
            self.lines.push(Line { axis, from, to, cells });
        }
    }
}
