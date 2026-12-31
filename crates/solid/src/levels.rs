//! How deep it is in each of two bodies above and below every piece of every face.
//!
//! Depth is how many times a body goes around a place. It changes only from one side of a face to
//! the other, and by a known number. So it is the same all over a piece of a face that no edge
//! divides, and between two faces that come to an edge one after the other. That ties together
//! all that hangs together, and one look from one place tells the rest.

use crate::ray::Rays;
use crate::space::{across, main_axis, sign, Space};
use crate::weave::{Bodies, Edge, Weave};
use crate::wide::W;
use crate::Fault;
use std::cmp::Ordering;

pub type Depth = [i32; 2];

fn sum(a: Depth, b: Depth) -> Depth {
    [a[0] + b[0], a[1] + b[1]]
}

fn less(a: Depth, b: Depth) -> Depth {
    [a[0] - b[0], a[1] - b[1]]
}

/// Which side of a half: above its plane or below.
#[derive(Copy, Clone, PartialEq)]
enum To {
    Above,
    Below,
}

/// Halves that are tied together, and how much deeper it is above each than above the first.
struct Ties {
    to: Vec<(u32, Depth)>,
}

impl Ties {
    fn first(&mut self, i: u32) -> (u32, Depth) {
        let (mut root, mut deep) = (i, [0; 2]);
        while self.to[root as usize].0 != root {
            let (next, more) = self.to[root as usize];
            (root, deep) = (next, sum(deep, more));
        }
        // All that were passed go there straight.
        let (mut at, mut left) = (i, deep);
        while at != root {
            let (next, more) = std::mem::replace(&mut self.to[at as usize], (root, left));
            (at, left) = (next, less(left, more));
        }
        (root, deep)
    }

    /// It is as deep above `a` as above `b` and `more`. False if that is not so.
    fn tie(&mut self, a: u32, b: u32, more: Depth) -> bool {
        let ((a, deep), (b, other)) = (self.first(a), self.first(b));
        let more = less(sum(other, more), deep);
        match a.cmp(&b) {
            Ordering::Equal => return more == [0; 2],
            Ordering::Less => self.to[b as usize] = (a, less([0; 2], more)),
            Ordering::Greater => self.to[a as usize] = (b, more),
        }
        true
    }
}

/// How deep it is above every half.
pub fn above(space: &Space, bodies: &Bodies, weave: &Weave) -> Result<Vec<Depth>, Fault> {
    let mut ties = Ties { to: (0..weave.halves.len() as u32).map(|i| (i, [0; 2])).collect() };
    let mut order = vec![];
    for edge in &weave.edges {
        let around = Around::of(space, weave, edge, &mut order);
        if !around.is_closed(weave) {
            return Err(Fault::open(space, edge));
        }
        around.tie(weave, &mut ties)?;
    }
    corners(space, bodies, weave, &mut ties)?;
    let mut base: Vec<[Option<i32>; 2]> = vec![[None; 2]; weave.halves.len()];
    if !bodies.alone() {
        // In front of a face it is not within that body, and behind it once.
        for (i, half) in weave.halves.iter().enumerate() {
            let (first, deep) = ties.first(i as u32);
            for k in (0..2).filter(|k| half.step[*k] != 0) {
                base[first as usize][k] = Some((half.step[k] < 0) as i32 - deep[k]);
            }
        }
    }
    let rays = Rays::new(space, bodies);
    (0..weave.halves.len() as u32).map(|i| {
        let (first, deep) = ties.first(i);
        for k in 0..2 {
            if base[first as usize][k].is_none() {
                // `i` is the first of all that hang together.
                let edge = &weave.edges[weave.halves[i as usize].edge as usize];
                let (way, found) = rays.from(weave, edge, k)?;
                let (half, to) = Around::of(space, weave, edge, &mut order).towards(weave, way);
                let above = found - if to == To::Below { weave.halves[half as usize].step[k] } else { 0 };
                base[first as usize][k] = Some(above - ties.first(half).1[k]);
            }
        }
        Ok(sum(base[first as usize].map(|b| b.expect("it was looked up")), deep))
    }).collect()
}

/// The halves at an edge, in the order in which one comes to them turning around it against the
/// clock as seen with its line coming towards one.
struct Around<'a> {
    space: &'a Space,
    /// Along the line.
    way: [i128; 3],
    order: &'a [u32],
}

impl<'a> Around<'a> {
    fn of(space: &'a Space, weave: &Weave, edge: &Edge, order: &'a mut Vec<u32>) -> Around<'a> {
        order.clear();
        order.extend(edge.halves.clone().map(|i| i as u32));
        let way = space.lines[edge.line as usize].way;
        let around = Around { space, way, order: &[] };
        // One or two are in order however they stand.
        if order.len() > 2 {
            let first = order[0];
            let turn = |a: u32, b: u32| around.turn(weave, a, b);
            let quarter = |i: u32| if i == first { 0 } else { [3, 2, 1][(turn(first, i) + 1) as usize] };
            order.sort_by(|&a, &b| quarter(a).cmp(&quarter(b)).then_with(|| turn(b, a).cmp(&0)));
        }
        Around { order, ..around }
    }

    /// Where a half looks to on its side that comes later in the order.
    fn normal(&self, weave: &Weave, i: u32) -> [i64; 3] {
        let half = &weave.halves[i as usize];
        let n = self.space.planes[half.plane as usize].n;
        if half.left { n } else { n.map(|v| -v) }
    }

    /// 1 if less than half a turn leads from `a` to `b`, -1 if more does.
    fn turn(&self, weave: &Weave, a: u32, b: u32) -> i32 {
        let first = self.way.iter().position(|w| *w != 0).expect("it leads somewhere");
        sign(across(self.normal(weave, a), self.normal(weave, b))[first])
    }

    fn sides(weave: &Weave, i: u32) -> [To; 2] {
        // The one before it and the one after.
        if weave.halves[i as usize].left { [To::Below, To::Above] } else { [To::Above, To::Below] }
    }

    /// Whether it is as deep as before after one turn.
    fn is_closed(&self, weave: &Weave) -> bool {
        let more = self.order.iter().map(|i| &weave.halves[*i as usize]).fold([0; 2], |all, h| if h.left { less(all, h.step) } else { sum(all, h.step) });
        more == [0; 2]
    }

    fn tie(&self, weave: &Weave, ties: &mut Ties) -> Result<(), Fault> {
        let step = |i: u32, to: To| if to == To::Below { weave.halves[i as usize].step } else { [0; 2] };
        for (k, &a) in self.order.iter().enumerate() {
            let b = self.order[(k + 1) % self.order.len()];
            let more = less(step(b, Self::sides(weave, b)[0]), step(a, Self::sides(weave, a)[1]));
            if !ties.tie(a, b, more) {
                return Err(Fault::Tangled);
            }
        }
        Ok(())
    }

    /// The half after which one that goes from here along `way` leaves, and to which side of it.
    fn towards(&self, weave: &Weave, way: [i64; 3]) -> (u32, To) {
        let ahead = |i: u32| (0..3).map(|k| self.normal(weave, i)[k] as i128 * way[k] as i128).sum::<i128>() > 0;
        let last = |k: &usize| {
            let (a, b) = (self.order[*k], self.order[(k + 1) % self.order.len()]);
            let narrow = a != b && self.turn(weave, a, b) > 0;
            match (ahead(a), ahead(b)) {
                (true, false) => true,
                (true, true) | (false, false) => !narrow,
                (false, true) => false,
            }
        };
        let i = self.order[(0..self.order.len()).find(last).expect("it goes somewhere")];
        (i, Self::sides(weave, i)[1])
    }
}

/// An edge at one of its points, as others see it that come to the same point in one plane.
#[derive(Copy, Clone)]
struct Corner {
    line: u32,
    /// Whether the line of the edge leads away from the point.
    ahead: bool,
    /// What is to the left of the edge, seen from the point, and what to its right.
    halves: [Option<u32>; 2],
}

impl Corner {
    /// That of the edge which half `i` is at, at its first end or its last. The other half in the
    /// same plane, if there is one, is the next.
    fn of(weave: &Weave, i: usize, end: usize) -> Corner {
        let half = &weave.halves[i];
        let next = weave.halves.get(i + 1).filter(|next| (next.edge, next.plane) == (half.edge, half.plane));
        let mut halves = [Some(i as u32), next.map(|_| i as u32 + 1)];
        if half.left != (end == 0) {
            halves.swap(0, 1);
        }
        Corner { line: weave.edges[half.edge as usize].line, ahead: end == 0, halves }
    }
}

/// Tie together what is between two edges that follow each other around a point on a face.
fn corners(space: &Space, bodies: &Bodies, weave: &Weave, ties: &mut Ties) -> Result<(), Fault> {
    let known = |p: u32| bodies.alone() || bodies.holds(space, p);
    // By plane and point; then the first half at the edge and the end.
    let mut all: Vec<(u64, usize, usize)> = Vec::with_capacity(2 * weave.halves.len());
    let first = |i: usize| i == 0 || (weave.halves[i - 1].edge, weave.halves[i - 1].plane) != (weave.halves[i].edge, weave.halves[i].plane);
    for i in (0..weave.halves.len()).filter(|i| first(*i)) {
        let half = &weave.halves[i];
        let ends = weave.edges[half.edge as usize].ends.into_iter().zip(0..);
        all.extend(ends.filter(|e| known(e.0)).map(|(p, end)| ((half.plane as u64) << 32 | p as u64, i, end)));
    }
    all.sort_unstable();
    let mut own = vec![];
    for same in all.chunk_by(|a, b| a.0 == b.0) {
        own.clear();
        own.extend(same.iter().map(|(_, i, end)| Corner::of(weave, *i, *end)));
        if own.len() > 2 {
            sort(space, (same[0].0 >> 32) as u32, &mut own);
        }
        for k in 0..own.len() {
            match (own[k].halves[0], own[(k + 1) % own.len()].halves[1]) {
                (Some(a), Some(b)) if ties.tie(a, b, [0; 2]) => {}
                (None, None) => {}
                _ => return Err(Fault::Tangled),
            }
        }
    }
    Ok(())
}

/// Against the clock around their point as seen from above their plane.
fn sort(space: &Space, plane: u32, own: &mut [Corner]) {
    let n = space.planes[plane as usize].n;
    let k = main_axis(n);
    let [i, j] = [(k + 1) % 3, (k + 2) % 3];
    let way = |c: &Corner| space.lines[c.line as usize].way.map(|v| if c.ahead { v } else { -v });
    let turn = |a: [i128; 3], b: [i128; 3]| (W::product(a[i], b[j]) - W::product(a[j], b[i])).sign() * n[k].signum() as i32;
    let first = way(&own[0]);
    let quarter = |v: [i128; 3]| match turn(first, v) {
        0 => 2 * (0..3).any(|k| sign(first[k]) != sign(v[k])) as i32,
        t => 2 - t,
    };
    own.sort_by(|a, b| {
        let (a, b) = (way(a), way(b));
        quarter(a).cmp(&quarter(b)).then_with(|| turn(b, a).cmp(&0))
    });
}

