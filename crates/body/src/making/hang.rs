//! What hangs over nothing while a form is built up in layers.
//!
//! A layer may reach out over the one below by as much as it is thick. A face that is more
//! level than that needs something under it, unless it is a short lip, or a bridge from one
//! wall to another.

use super::cells::{Cells, Marks};
use super::form::Form;
use super::near::central;
use super::spans::{Grid, Spans};
use super::thick::{long, AROUND};
use crate::wide::{dot, wide, W3};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The sine of the slope up to which a layer rests on the one below: 45 degrees, and two to
/// spare.
const STEEP: f64 = 0.73;
/// The first layer, cm: what is no higher lies on the plate.
const LAYER: f64 = 0.03;
/// How far a lip may reach out, and a bridge from one side to the other, cm.
pub const LIP: f64 = 0.2;
pub const BRIDGE: f64 = 1.5;

#[derive(Clone, Debug)]
pub struct Hang {
    /// How far it is from the farthest place to what holds it, or from one side to the other
    /// if there is something on both. None if nothing does: it begins there.
    pub far: Option<f64>,
    pub bridge: bool,
    /// Where that is, and how much needs something under it, cm2.
    pub at: W3,
    pub area: f64,
}

/// A face that looks down and is too level.
struct Ceiling {
    span: usize,
    at: [usize; 2],
    low: f64,
    /// How far it is to what holds it, by the steps `AROUND` and whichever way one likes.
    far: [f64; 8],
    near: f64,
}

/// What hangs over nothing if the form stands with the way of the lines of this grid up, or
/// `over` on its head, but only what `counts`: a triangle that is made so.
pub fn hang(form: &Form, grid: &Grid, over: bool, counts: impl Fn(u32) -> bool) -> Option<Hang> {
    let side = if over { -1.0 } else { 1.0 };
    let up = grid.ways[2].map(|c| side * c);
    let foot = form.body.p.iter().map(|p| dot(wide(*p), up)).fold(f64::INFINITY, f64::min);
    let is_ceiling = |t: u32| dot(form.looks[t as usize], up) < -STEEP && counts(t);
    let mut marks = Marks::none(grid.many);
    for (_, corners) in (0..).zip(&form.body.tri).filter(|(t, _)| is_ceiling(*t)) {
        if corners.iter().any(|i| dot(wide(form.body.p[*i as usize]), up) > foot + LAYER) {
            grid.cover(*corners, &mut marks);
        }
    }
    if marks.is_empty() {
        return None;
    }
    let cells = Cells::from(marks.spread());
    let spans = Spans::of(form, grid, &cells);
    // Where matter begins, where it ends, and the face that it begins with.
    let seen = |k: usize| {
        let s = spans.all[k];
        if over { (-s.hi, -s.lo, s.to) } else { (s.lo, s.hi, s.from) }
    };
    let mut of = vec![u32::MAX; spans.all.len()];
    let mut all: Vec<Ceiling> = vec![];
    for (k, at) in spans.places().enumerate() {
        let (low, _, face) = seen(k);
        if is_ceiling(face) && low > foot + LAYER {
            of[k] = all.len() as u32;
            all.push(Ceiling { span: k, at, low, far: [f64::INFINITY; 8], near: f64::INFINITY });
        }
    }
    let slack = 1.1 * form.grain;
    // What is steep enough rests on what is lower.
    let held = |c: &Ceiling, step| spans.beside(c.at, step).any(|k| of[k] == u32::MAX && seen(k).0 < c.low + form.touch && seen(k).1 > c.low);
    let holds: Vec<[bool; 8]> = all.iter().map(|c| AROUND.map(|step| held(c, step))).collect();
    let goes_on = |all: &[Ceiling], i: usize, way: usize| {
        let Ceiling { at, low, .. } = all[i];
        spans.beside(at, AROUND[way]).map(|k| of[k]).filter(|j| *j != u32::MAX).map(|j| j as usize).find(|j| (all[*j].low - low).abs() <= long(AROUND[way]) * slack)
    };
    // Lines come one after the other, so what the first four steps lead to is known by then,
    // and what the others lead to on the way back.
    let mut reach = |i: usize, way: usize| {
        let before = goes_on(&all, i, way).map(|j| all[j].far[way]).or_else(|| holds[i][way].then_some(0.0));
        all[i].far[way] = before.map_or(f64::INFINITY, |b| b + long(AROUND[way]) * form.grain);
    };
    (0..holds.len()).for_each(|i| (0..4).for_each(|way| reach(i, way)));
    (0..holds.len()).rev().for_each(|i| (4..8).for_each(|way| reach(i, way)));
    let mut next = BinaryHeap::new();
    for (i, c) in all.iter_mut().enumerate() {
        c.near = (0..8).filter(|way| holds[i][*way]).map(|way| long(AROUND[way]) * form.grain).fold(f64::INFINITY, f64::min);
        next.extend((c.near < f64::INFINITY).then(|| Reverse((c.near.to_bits(), i))));
    }
    while let Some(Reverse((near, i))) = next.pop() {
        if all[i].near.to_bits() != near {
            continue;
        }
        for way in 0..8 {
            let there = f64::from_bits(near) + long(AROUND[way]) * form.grain;
            if let Some(j) = goes_on(&all, i, way).filter(|j| all[*j].near > there) {
                all[j].near = there;
                next.push(Reverse((there.to_bits(), j)));
            }
        }
    }
    let mut area = 0.0;
    // How bad it is, how far, and where: what begins in the air is worst, and of that the
    // lowest place.
    let mut bad: Vec<(f64, Option<(f64, bool)>, W3)> = vec![];
    for c in &all {
        let bridge = (0..4).map(|way| c.far[way] + c.far[way + 4]).fold(f64::INFINITY, f64::min);
        if c.near <= LIP + form.grain || bridge <= BRIDGE + 2.0 * form.grain {
            continue;
        }
        area += form.grain.powi(2) / dot(form.looks[seen(c.span).2 as usize], up).abs();
        let far = [(bridge, true), (c.near, false)].into_iter().find(|f| f.0 < f64::INFINITY);
        bad.push((far.map_or(1e9 - c.low, |f| f.0), far, spans.point(c.at, side * c.low)));
    }
    // A few lines that go by an edge are no face.
    if area <= LIP * LIP {
        return None;
    }
    let (worst, far, _) = *bad.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    let alike: Vec<W3> = bad.iter().filter(|b| b.0 >= worst - 0.5 * form.grain).map(|b| b.2).collect();
    Some(Hang { far: far.map(|f| f.0), bridge: far.is_some_and(|f| f.1), at: central(&alike), area })
}
