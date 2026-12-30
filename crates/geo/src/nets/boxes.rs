//! Space cut into boxes in each of which a body is simple.

use super::{bits, Asked, Body, Detail, GROUPS};
use crate::profile::CLOSEST;
use crate::relief::meet;
use em_base::{par, Aabb, Fx8, Mx8, V3x8, LANES, V3};
use std::array::from_fn;

/// A box and what has become of it.
#[derive(Copy, Clone, Debug)]
pub(super) enum Node {
    /// Two boxes, those with these two numbers, below and above a place on an
    /// axis.
    Cut { axis: usize, at: f32, halves: [u32; 2] },
    /// One in which the surface may be, by its number among the cells.
    Cell(u32),
    /// All of it is inside of the body, or none.
    Even,
}

pub(super) struct Cell {
    pub b: Aabb,
    /// Parts that all of it is inside of.
    pub inside: u64,
    /// Parts of whose surfaces the body is made in this box.
    pub parts: u64,
    /// Those that are flat in it.
    pub flat: u64,
    /// Those that may turn or jump in it.
    pub wild: u64,
    /// Those that do jump.
    pub leaps: u64,
    /// All are flat, and none meets another: there is no edge.
    pub quiet: bool,
}

/// What is known of all of a box.
#[derive(Copy, Clone)]
struct Known {
    /// Parts that it is inside of all over.
    inside: u64,
    /// Those on which it hangs what belongs to the body. Of all others it makes no
    /// difference to know more, in no box within this one either.
    hangs: u64,
}

/// What is found out about a box.
#[derive(Copy, Clone)]
enum Found {
    Cut(usize, f32, Known),
    Cell { known: Known, flat: u64, wild: u64, leaps: u64, quiet: bool },
    Even,
}

/// Boxes that one thread takes on at a time.
const BATCH: usize = 16 * GROUPS * LANES;

/// Nanoseconds that a body may take at one point of every box: with what else there is to
/// do, a minute of one processor.
const TIME: f32 = 4e9;

/// Cut `root` until all is simple, or until it is too much.
pub(super) fn cut<B: Body>(body: &B, root: Aabb, d: &Detail) -> Option<(Vec<Node>, Vec<Cell>)> {
    let all = u64::MAX >> (64 - body.parts());
    let (mut nodes, mut cells, mut open) = (vec![Node::Even], vec![], vec![(root, Known { inside: 0, hangs: all })]);
    // The boxes of one round all come from the round before, in its order.
    let mut these = vec![0u32];
    let mut d = *d;
    let mut time = 0.0;
    while !open.is_empty() {
        time += open.len() as f32 * body.time();
        if open.len().max(cells.len()) > d.most || time > TIME {
            return None;
        }
        // Those of a pattern are as small as `res` anyway.
        if open.iter().filter(|(b, _)| b.size().max_comp() < 0.75 * d.res).count() > d.many {
            d.least = d.res;
        }
        let found = par::map(open.len().div_ceil(BATCH), |k| Eyes::new(body, &d).look(&open[k * BATCH..open.len().min((k + 1) * BATCH)]));
        let (mut next, mut those) = (vec![], vec![]);
        for (((b, _), n), found) in open.iter().zip(&these).zip(found.iter().flatten()) {
            nodes[*n as usize] = match *found {
                Found::Even => Node::Even,
                Found::Cell { known, flat, wild, leaps, quiet } => {
                    cells.push(Cell { b: *b, inside: known.inside, parts: known.hangs, flat, wild, leaps, quiet });
                    Node::Cell(cells.len() as u32 - 1)
                }
                Found::Cut(axis, at, known) => {
                    let first = nodes.len() as u32;
                    nodes.extend([Node::Even; 2]);
                    those.extend([first, first + 1]);
                    next.extend(halves(b, axis, at).map(|b| (b, known)));
                    Node::Cut { axis, at, halves: [first, first + 1] }
                }
            };
        }
        (open, these) = (next, those);
    }
    Some((nodes, cells))
}

pub(super) fn halves(b: &Aabb, axis: usize, at: f32) -> [Aabb; 2] {
    let (mut below, mut above) = (*b, *b);
    (below.hi[axis], above.lo[axis]) = (at, at);
    [below, above]
}

/// Up to eight boxes side by side; the last one is there again for those that
/// are missing.
fn wide(count: usize, of: impl Fn(usize) -> Aabb) -> [V3x8; 2] {
    let of = |l: usize| of(l.min(count - 1));
    [V3x8::from_lanes(|l| of(l).lo), V3x8::from_lanes(|l| of(l).hi)]
}

fn axis(v: V3x8, a: usize) -> Fx8 {
    [v.x, v.y, v.z][a]
}

/// Where a slope may be this many times as far off as it is long, nobody knows a thing of
/// it, and one side of a box is as good to cut as the other but for its length.
const NOBODY: f32 = 1e9;

/// Boxes of a pattern are cut down to this many times `res`, which they come to but for
/// their last digits.
const ONE: f32 = 1.01;

/// A box in which something is.
#[derive(Copy, Clone)]
struct Open {
    /// Its number among those looked at.
    at: usize,
    known: Known,
}

/// The surface of one part as it runs through eight boxes.
struct Sheet {
    part: usize,
    /// Boxes in which it counts.
    on: Mx8,
    /// Its slope on average, and its value in the middle, or on the side of a jump
    /// where it is closer to nothing.
    slope: V3x8,
    value: Fx8,
    /// The axis along which it jumps most, or none of them, and its value on the other
    /// side of that jump.
    jump: Fx8,
    beyond: Fx8,
    /// How much its direction changes across the box along each axis.
    turn: [Fx8; 3],
    /// Between what its slope may be anywhere in the box, as a share of it.
    wide: [Fx8; 3],
    /// It runs one way all over the box, so there is one sheet and no more.
    sure: Mx8,
    /// It faces away from itself in some corners of the box: what turns back within
    /// it may be a wall or a rod thinner than that.
    back: Mx8,
    /// Whether it comes into the box at all.
    near: Mx8,
}

/// One pair of eyes, with the memory it works with.
struct Eyes<'a, B: Body> {
    body: &'a B,
    d: &'a Detail,
    memory: B::Memory,
    spans: Vec<[Fx8; 2]>,
    slopes: Vec<[Fx8; 2]>,
    corners: Vec<Fx8>,
    sheets: Vec<Sheet>,
}

impl<'a, B: Body> Eyes<'a, B> {
    fn new(body: &'a B, d: &'a Detail) -> Eyes<'a, B> {
        let (most, none) = (body.parts() * 4 * GROUPS, Fx8::zero());
        let spans = vec![[none; 2]; most];
        Eyes { body, d, memory: B::Memory::default(), slopes: spans.clone(), spans, corners: vec![none; most], sheets: vec![] }
    }

    fn look(mut self, boxes: &[(Aabb, Known)]) -> Vec<Found> {
        let mut out = vec![Found::Even; boxes.len()];
        let mut open = vec![];
        for (k, some) in boxes.chunks(GROUPS * LANES).enumerate() {
            let known = self.known(some);
            open.extend(known.into_iter().zip(k * GROUPS * LANES..).filter(|(k, _)| k.hangs != 0).map(|(known, at)| Open { at, known }));
        }
        // A pattern gets boxes of one size, whatever its slopes are.
        let (large, open): (Vec<Open>, Vec<Open>) =
            open.into_iter().partition(|o| o.known.hangs & !self.body.rough() == 0 && boxes[o.at].0.size().max_comp() > self.d.res * ONE);
        for o in large {
            let (b, size) = (&boxes[o.at].0, boxes[o.at].0.size());
            let longest = (0..3).fold(0, |a, b| if size[b] > size[a] { b } else { a });
            out[o.at] = Found::Cut(longest, b.center()[longest], o.known);
        }
        for some in open.chunks(GROUPS * LANES) {
            self.body.only(&mut self.memory, Asked::Slopes, some.iter().fold(0, |all, o| all | o.known.hangs));
            let groups: Vec<[V3x8; 2]> = some.chunks(LANES).map(|some| wide(some.len(), |k| boxes[some[k].at].0)).collect();
            // Slopes jump where a fold lies on a face, and nobody inside sees that.
            let hair = V3x8::splat(V3::splat(self.d.room * 1e-6));
            let insides: Vec<[V3x8; 2]> = groups.iter().map(|[lo, hi]| [*lo + hair, *hi - hair]).collect();
            let cases = self.body.within(&mut self.memory, Asked::Slopes, 0, &insides, &mut self.slopes);
            for case in 1..cases {
                self.body.within(&mut self.memory, Asked::Slopes, case, &insides, &mut self.spans);
                self.slopes.iter_mut().zip(&self.spans).for_each(|(a, b)| *a = [a[0].min(b[0]), a[1].max(b[1])]);
            }
            for (g, some) in some.chunks(LANES).enumerate() {
                self.judge(boxes, some, groups[g], g, &mut out);
            }
        }
        out
    }

    /// The same of each of these boxes, from what is known of the one that it was cut out of.
    fn known(&mut self, some: &[(Aabb, Known)]) -> Vec<Known> {
        let groups: Vec<[V3x8; 2]> = some.chunks(LANES).map(|some| wide(some.len(), |k| some[k].0)).collect();
        let these = some.iter().fold(0, |all, (_, known)| all | known.hangs);
        self.body.only(&mut self.memory, Asked::Values, these);
        let mut all: Vec<Known> = vec![];
        let (mut case, mut cases) = (0, 1);
        while case < cases {
            cases = cases.max(self.body.within(&mut self.memory, Asked::Values, case, &groups, &mut self.spans));
            let mut now = vec![Known { inside: 0, hangs: 0 }; groups.len() * LANES];
            for (g, now) in now.chunks_mut(LANES).enumerate() {
                for part in bits(these) {
                    let [least, most] = self.spans[part * GROUPS + g];
                    let within = most.lt(Fx8::zero());
                    within.each().for_each(|l| now[l].inside |= 1 << part);
                    // What is no number may be anything.
                    let maybe = !(within | least.ge(Fx8::zero()));
                    maybe.each().for_each(|l| now[l].hangs |= 1 << part);
                }
            }
            now.truncate(some.len());
            for (now, (_, before)) in now.iter_mut().zip(some) {
                now.inside = now.inside & before.hangs | before.inside;
                now.hangs = self.body.known(now.inside, now.hangs & before.hangs).1;
            }
            if case == 0 {
                all = now;
            } else {
                all.iter_mut().zip(now).for_each(|(a, b)| *a = self.either(*a, b));
            }
            case += 1;
        }
        all
    }

    /// What is known of a box that a jump runs through, from what is known of it
    /// for either side.
    fn either(&self, a: Known, b: Known) -> Known {
        let open = a.hangs | b.hangs;
        // Mostly the two sides make no difference to the body.
        let same = open.count_ones() < 5 && {
            let mut set = open;
            loop {
                if self.body.known(a.inside | set, 0).0 != self.body.known(b.inside | set, 0).0 {
                    break false;
                }
                if set == 0 {
                    break true;
                }
                set = (set - 1) & open;
            }
        };
        if same { Known { hangs: open, ..a } } else { Known { inside: a.inside & b.inside, hangs: open | (a.inside ^ b.inside) } }
    }

    /// Say what is to become of up to eight boxes, whose slopes are those of
    /// group `g`.
    fn judge(&mut self, boxes: &[(Aabb, Known)], some: &[Open], [lo, hi]: [V3x8; 2], g: usize, out: &mut [Found]) {
        let size = hi - lo;
        let corners: [V3x8; 8] = from_fn(|q| {
            let side = |a: usize| if q >> a & 1 == 0 { axis(lo, a) } else { axis(hi, a) };
            V3x8::new(side(0), side(1), side(2))
        });
        self.body.at(&mut self.memory, Asked::Slopes, &corners, &mut self.corners);
        let these = some.iter().fold(0, |all, o| all | o.known.hangs);
        self.sheets.clear();
        for part in bits(these) {
            let on = some.iter().zip(0..).fold(0, |m, (o, l)| m | ((o.known.hangs >> part & 1) as u32) << l);
            let sheet = self.sheet(part, Mx8::from_bits(on), g, size);
            self.sheets.push(sheet);
        }
        // Where little is known of a sheet only small boxes will tell. What bends
        // is cut into as many pieces as it takes, not in halves: that would leave
        // most of them smaller than they need to be.
        let d = self.d;
        let (mut far, mut far_on) = (Fx8::zero(), Fx8::zero());
        let (mut pieces, mut pieces_on) = (Fx8::splat(1.5), Fx8::zero());
        for s in &self.sheets {
            let rough = Mx8::splat(self.body.rough() >> s.part & 1 == 1);
            let coarse = rough.select(Fx8::splat(d.res * ONE), Fx8::splat(d.least));
            let limit = s.back.select(coarse, coarse.max(Fx8::splat(d.res)));
            for a in 0..3 {
                let (size, name) = (axis(size, a), Fx8::splat(a as f32));
                let open = s.on & s.near & size.gt(limit);
                let unknown = s.wide[a].min(Fx8::splat(NOBODY)) * size;
                let more = open & unknown.gt(s.sure.select(Fx8::splat(f32::INFINITY), far));
                (far, far_on) = (more.select(unknown, far), more.select(name, far_on));
                // A pattern shows less of itself in the corners than there is.
                let turn = rough.select(s.wide[a].max(s.turn[a]), s.turn[a].max(s.wide[a] * 0.25));
                // How far a flat face over it would lie off, which no lens shows below
                // a certain size, as long as it turns by less than a side of a coin.
                let off = turn * size * 0.125;
                let need = (turn * (1.0 / d.turn)).min((off * (1.0 / CLOSEST)).sqrt().max(turn * 2.5)).max((off * (1.0 / d.off)).sqrt());
                let more = s.on & s.near & s.sure & size.gt(coarse) & need.gt(pieces);
                (pieces, pieces_on) = (more.select(need, pieces), more.select(name, pieces_on));
            }
        }
        let bend = pieces.round();
        for (l, o) in some.iter().enumerate() {
            let b = &boxes[o.at].0;
            let (inside, close) = self.sides(o, l);
            let parts = self.body.known(inside, close).1;
            let known = Known { inside, hangs: parts };
            out[o.at] = if parts == 0 {
                Found::Even
            } else if far.lane(l) > 0.0 {
                let a = far_on.lane(l) as usize;
                Found::Cut(a, b.center()[a], known)
            } else if pieces.lane(l) > 1.5 {
                let (a, n) = (pieces_on.lane(l) as usize, bend.lane(l));
                Found::Cut(a, b.lo[a] + (b.hi[a] - b.lo[a]) * (n * 0.5).floor() / n, known)
            } else {
                self.settle(b, known, l)
            };
        }
    }

    /// The sheet of a part in the boxes of group `g`, whose corners are at hand.
    fn sheet(&self, part: usize, on: Mx8, g: usize, size: V3x8) -> Sheet {
        let at = |c: usize, q: usize| self.corners[(part * 4 + c) * GROUPS + q];
        let span = |a: usize| self.slopes[(part * 4 + 1 + a) * GROUPS + g];
        let values: [Fx8; 8] = from_fn(|q| at(0, q));
        let slopes: [V3x8; 8] = from_fn(|q| V3x8::new(at(1, q), at(2, q), at(3, q)));
        let tiny = Fx8::splat(1e-20);
        let ways = slopes.map(|s| s * s.len().max(tiny).recip());
        let slope = slopes[1..].iter().fold(slopes[0], |sum, s| sum + *s) * 0.125;
        let steep = slope.len().max(tiny);
        let unit = steep.recip();
        // Rounding leaves values a little off.
        let slack = steep * (self.d.room * 2e-6);
        let (mut turn, mut wide) = ([Fx8::zero(); 3], [Fx8::zero(); 3]);
        let (mut least, mut bulge) = (Fx8::zero(), slack);
        let sum = |on: &dyn Fn(usize) -> bool| (0..8).filter(|&q| on(q)).fold(Fx8::zero(), |sum, q| sum + values[q]);
        let (mut value, mut jump, mut far) = (sum(&|_| true) * 0.125, Fx8::splat(-1.0), Fx8::zero());
        let mut beyond = value;
        for a in 0..3 {
            let ([lo, hi], size) = (span(a), axis(size, a));
            let mean = axis(slope, a);
            least += (lo * mean).min(hi * mean);
            let mut excess = Fx8::zero();
            for q in (0..8).filter(|q| q >> a & 1 == 0) {
                let (p, q) = (q, q | 1 << a);
                turn[a] = turn[a].max((ways[q] - ways[p]).len2());
                let rise = values[q] - values[p];
                excess = excess.max(rise - hi * size).max(lo * size - rise);
            }
            turn[a] = turn[a].sqrt();
            let over = excess.gt(slack).select(excess * unit, Fx8::zero());
            let most = over.gt(far);
            if most.any() {
                let sides = [0, 1].map(|side| sum(&|q| q >> a & 1 == side) * 0.25);
                let first = sides[0].abs().lt(sides[1].abs());
                (value, beyond) = (most.select(first.select(sides[0], sides[1]), value), most.select(first.select(sides[1], sides[0]), beyond));
                (jump, far) = (most.select(Fx8::splat(a as f32), jump), most.select(over, far));
            }
            wide[a] = (hi - lo) * unit + over / size;
            // Between two ends of a line a function can fall by no more than this
            // below the lower one.
            let turns = lo.lt(Fx8::zero()) & hi.gt(Fx8::zero());
            bulge += turns.select(-lo * hi * size / (hi - lo).max(tiny), Fx8::zero());
        }
        let jumps = far.gt(Fx8::zero());
        for a in 0..3 {
            // A box that held both ends of a jump would not show what lies between.
            let rise = axis(slope, a).abs() * unit;
            let both = jumps & (rise * axis(size, a)).gt(far * 0.5);
            wide[a] = both.select(wide[a].max(rise), wide[a]);
        }
        let (low, high) = values[1..].iter().fold((values[0], values[0]), |(l, h), v| (l.min(*v), h.max(*v)));
        let sure = least.gt(steep * steep * 0.5) & !jumps;
        let back = (0..4).fold(Mx8::splat(false), |m, q| m | ways[q].dot(ways[7 - q]).lt(Fx8::zero()));
        let near = !(low.gt(bulge) | high.lt(-bulge)) | jumps;
        Sheet { part, on, slope, value, jump, beyond, turn, wide, sure, back, near }
    }

    /// The parts that all of a box in lane `l` is inside of, and those that come into
    /// it, as far as their sheets tell.
    fn sides(&self, o: &Open, l: usize) -> (u64, u64) {
        self.sheets.iter().filter(|s| s.on.has(l)).fold((o.known.inside, 0), |(inside, close), s| {
            let part = 1 << s.part;
            if s.near.has(l) { (inside, close | part) } else if s.value.lane(l) < 0.0 { (inside | part, close) } else { (inside, close) }
        })
    }

    /// What is to become of box `b`, in lane `l`, in which no sheet bends.
    fn settle(&mut self, b: &Aabb, known: Known, l: usize) -> Found {
        let (parts, mut flat, mut wild, mut leaps) = (known.hangs, 0, 0, 0);
        for s in self.sheets.iter().filter(|s| s.on.has(l) && s.near.has(l)) {
            let part = 1u64 << s.part;
            if s.jump.lane(l) >= 0.0 {
                leaps |= part;
            }
            if !s.sure.has(l) {
                wild |= part;
            } else if s.turn.iter().all(|t| t.lane(l) < 1e-5) {
                flat |= part;
            }
        }
        let planes = self.planes(parts, l, b.size());
        if planes.len() > 2 && crowded(&planes) {
            if let Some((axis, at)) = self.apart(b, &planes) {
                return Found::Cut(axis, at, known);
            }
        }
        let quiet = flat & parts == parts && planes[1..].iter().all(|p| p.way.dot(planes[0].way).abs() > 0.999999);
        Found::Cell { known, flat: flat & parts, wild, leaps, quiet }
    }

    /// The planes of some sheets, seen from the middle of a box whose sides are
    /// 2 long. One that jumps has a second plane there, which may be anywhere. Sheets
    /// that lie on each other have one between them.
    fn planes(&self, which: u64, l: usize, size: V3) -> Vec<Plane> {
        let mut planes = vec![];
        for s in self.sheets.iter().filter(|s| which >> s.part & 1 == 1) {
            let (slope, high, jump) = (s.slope.lane(l), s.value.lane(l), s.jump.lane(l));
            let n = slope * size * 0.5;
            let unit = 1.0 / n.len().max(1e-20);
            // A quarter of what it bends, and what rounding makes of its value.
            let bend = s.turn.iter().fold(0.0, |most: f32, t| most.max(t.lane(l)));
            let off = 0.25 * bend + slope.len() * unit * self.d.room * 4e-6;
            let same = |p: &Plane| p.way.dot(n * unit) > 0.999999 && (p.high - high * unit).abs() < 1e-4;
            if (jump < 0.0 || high.abs() < n.map(f32::abs).dot(V3::ONE)) && !planes.iter().any(same) {
                planes.push(Plane { way: n * unit, high: high * unit, off });
            }
            if jump >= 0.0 {
                planes.push(Plane { way: [V3::X, V3::Y, V3::Z][jump as usize], high: 0.0, off: 1.0 });
                // Both ends of a step in one box would come to one corner.
                let beyond = s.beyond.lane(l);
                if self.body.rough() >> s.part & 1 == 0 && beyond.abs() < n.map(f32::abs).dot(V3::ONE) {
                    planes.push(Plane { way: n * unit, high: beyond * unit, off });
                }
            }
        }
        planes
    }

    /// Where to cut a box so that as few as possible of these sheets run through
    /// either half.
    fn apart(&self, b: &Aabb, planes: &[Plane]) -> Option<(usize, f32)> {
        let size = b.size();
        let mut best = None;
        for a in (0..3).filter(|&a| size[a] > self.d.least) {
            // Half way between two sheets that lie apart along this axis.
            let mut at: Vec<f32> = planes.iter().filter(|p| p.way[a].abs() > 0.2).map(|p| -p.high / p.way[a]).filter(|s| s.abs() < 1.0).collect();
            at.sort_by(f32::total_cmp);
            let gap = at.windows(2).map(|w| (w[1] - w[0], 0.5 * (w[0] + w[1]))).fold((1e-3, 0.0), |a, b| if b.0 > a.0 { b } else { a });
            // Those that come into a half: into the lower one, whose middle lies
            // at `(at - 1) / 2` and which is `at + 1` long, or into the upper one.
            let into = |side: f32| {
                let (middle, half) = ((gap.1 + side) * 0.5, (1.0 - side * gap.1) * 0.5);
                planes.iter().filter(|p| (p.high + p.way[a] * middle).abs() < p.way.map(f32::abs).dot(V3::ONE) - p.way[a].abs() * (1.0 - half)).count()
            };
            let (x, y) = (into(-1.0), into(1.0));
            let cost = (x.max(y), x + y, -size[a]);
            if best.as_ref().is_none_or(|(least, _)| cost < *least) {
                best = Some((cost, (a, b.center()[a] + gap.1 * 0.5 * size[a])));
            }
        }
        best.map(|b| b.1)
    }
}

/// A sheet as one sees it from the middle of a box whose sides are 2 long.
struct Plane {
    /// Where it faces.
    way: V3,
    /// How high the middle lies over it.
    high: f32,
    /// How far the sheet may lie off this plane.
    off: f32,
}

/// Whether some of these sheets meet in the box, but not all of them in one
/// place.
fn crowded(planes: &[Plane]) -> bool {
    let (mut edge, mut wall) = (false, false);
    for (k, p) in planes.iter().enumerate() {
        for q in &planes[k + 1..] {
            let c = p.way.dot(q.way);
            let s = 1.0 - c * c;
            if s > 1e-4 {
                // The square of how far their line runs from the middle.
                edge |= (p.high * p.high + q.high * q.high - 2.0 * c * p.high * q.high) / s < 3.0;
            } else {
                wall |= (p.high - c * q.high).abs() > p.off + q.off;
            }
        }
    }
    if !edge || wall {
        return edge;
    }
    // This is not found to the last digit.
    const NEAR: f32 = 5e-4;
    let known = || planes.iter().filter(|p| p.off < 1.0);
    let corner = meet(known().map(|p| (p.way, -p.high)));
    let off = known().map(|p| p.off).fold(0.0, f32::max);
    corner.map(f32::abs).max_comp() > 1.02 || known().any(|p| (p.way.dot(corner) + p.high).abs() > p.off + off + NEAR)
}
