//! What hangs over nothing while a form is built up in layers.
//!
//! A layer may reach out over the one below by as much as it is thick. A face that is more
//! level than that needs something under it, unless it is a short lip, or a bridge from one
//! wall to another.

use super::cells::{Cells, Marks};
use super::form::Form;
use super::near::central;
use super::spans::{Grid, Rows, Spans};
use super::thick::{long, AROUND};
use crate::wide::{dot, wide, W3};
use std::collections::VecDeque;
use std::ops::Range;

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

/// Places where a face looks down and is too level, one after the other along the rows of lines.
#[derive(Default)]
struct Ceilings {
    span: Vec<u32>,
    at: Vec<[usize; 2]>,
    low: Vec<f64>,
    /// On which sides of each there is something that holds it, one bit for each step `AROUND`,
    /// and which other goes on there, or `NONE`.
    held: Vec<u8>,
    on: Vec<[u32; 8]>,
}

const NONE: u32 = u32::MAX;
/// Something may hold up what is there, or may not.
const UNSURE: u32 = NONE - 1;

/// Lines so many times as far apart are enough to tell that so much hangs over nothing, cm2.
const ROUGH: f64 = 8.0;
const SURE: f64 = 0.5;

/// Does anything hang over nothing if the form stands so? Most of what does is seen with fewer
/// lines.
pub fn hangs(form: &Form, grid: &Grid, over: bool, counts: impl Fn(u32) -> bool) -> bool {
    let few = Grid::of(form, grid.ways, ROUGH * grid.grain);
    look(form, &few, over, &counts, true).is_some_and(|h| h.area > SURE) || hang(form, grid, over, counts).is_some()
}

/// What hangs over nothing if the form stands with the way of the lines of this grid up, or
/// `over` on its head, but only what `counts`: a triangle that is made so.
pub fn hang(form: &Form, grid: &Grid, over: bool, counts: impl Fn(u32) -> bool) -> Option<Hang> {
    look(form, grid, over, &counts, false)
}

/// The same, or only what does so for sure: lines that are far apart go by a thin wall.
fn look(form: &Form, grid: &Grid, over: bool, counts: &impl Fn(u32) -> bool, sure: bool) -> Option<Hang> {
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
    let holders = sure.then(|| holders(form, grid, side, |t, low| !is_ceiling(t) || low <= foot + LAYER));
    let mut of = vec![NONE; spans.all.len()];
    let mut all = Ceilings::default();
    for (k, at) in spans.places().enumerate() {
        let (low, _, face) = seen(k);
        if is_ceiling(face) && low > foot + LAYER {
            // Within the squares beside it a ceiling rises no more than that.
            if holders.as_ref().is_some_and(|h| h[at[0] + grid.many[0] * at[1]] < low + 2.0 * grid.grain) {
                of[k] = UNSURE;
                continue;
            }
            of[k] = all.span.len() as u32;
            all.span.push(k as u32);
            all.at.push(at);
            all.low.push(low);
        }
    }
    let far = AROUND.map(|step| long(step) * grid.grain);
    let mut rows = Rows::default();
    for (at, own) in all.at.iter().zip(&all.low) {
        let (mut held, mut on) = (0, [NONE; 8]);
        for (way, line) in spans.around(*at, &mut rows).into_iter().enumerate() {
            for k in line {
                match of[k] {
                    UNSURE => held |= 1 << way,
                    NONE => {
                        // What is steep enough rests on what is lower.
                        let (low, high, _) = seen(k);
                        held |= u8::from(low < own + form.touch && high > *own) << way;
                    }
                    other if on[way] == NONE && (all.low[other as usize] - own).abs() <= 1.1 * far[way] => on[way] = other,
                    _ => {}
                }
            }
        }
        all.held.push(held);
        all.on.push(on);
    }
    let near = all.nearest(&far);
    let bridges = all.bridges(&far);
    let mut area = 0.0;
    // How bad each is, less than nothing if it is not: what begins in the air is worst, and of
    // that the lowest place.
    let mut bad = vec![-1.0; near.len()];
    let mut worst = (-1.0, None);
    for i in (0..near.len()).filter(|i| near[*i] > LIP + grid.grain && bridges[*i] > BRIDGE + 2.0 * grid.grain) {
        area += grid.grain.powi(2) / dot(form.looks[seen(all.span[i] as usize).2 as usize], up).abs();
        let far = [(bridges[i], true), (near[i], false)].into_iter().find(|f| f.0 < f64::INFINITY);
        bad[i] = far.map_or(1e9 - all.low[i], |f| f.0);
        if bad[i] >= worst.0 {
            worst = (bad[i], far);
        }
    }
    // A few lines that go by an edge are no face.
    if area <= LIP * LIP {
        return None;
    }
    let (worst, far) = worst;
    let alike: Vec<W3> = (0..bad.len()).filter(|i| bad[*i] >= worst - 0.5 * grid.grain).map(|i| spans.point(all.at[i], side * all.low[i])).collect();
    Some(Hang { far: far.map(|f| f.0), bridge: far.is_some_and(|f| f.1), at: central(&alike), area })
}

/// How low the lowest of what may hold something up reaches in each square of a grid and those
/// beside it: of all faces that look down those that do, by how low each is.
fn holders(form: &Form, grid: &Grid, side: f64, holds: impl Fn(u32, f64) -> bool) -> Vec<f64> {
    let [wide, deep] = grid.many;
    let mut lowest = vec![f64::INFINITY; wide * deep];
    for (t, corners) in (0..).zip(&form.body.tri) {
        let p = corners.map(|i| grid.p[i as usize]);
        let low = p.iter().map(|p| side * p[2] * grid.grain).fold(f64::INFINITY, f64::min);
        if side * dot(form.looks[t as usize], grid.ways[2]) > -1e-6 || !holds(t, low) {
            continue;
        }
        let squares = |k: usize, most: usize| {
            let (from, to) = p.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[k]), b.max(p[k])));
            // Less than nothing becomes nothing.
            (from - 1.0) as usize..most.min((to + 2.0) as usize)
        };
        for y in squares(1, deep) {
            squares(0, wide).for_each(|x| lowest[x + wide * y] = lowest[x + wide * y].min(low));
        }
    }
    lowest
}

impl Ceilings {
    /// How far it is from each to what holds it, whichever way one likes: from what is held to
    /// what goes on from there, always on from the nearest. One step is either straight or
    /// aslant, and those of each kind come in the order of how far they are.
    fn nearest(&self, far: &[f64; 8]) -> Vec<f64> {
        let held = |held: &u8| (0..8).filter(|way| held >> way & 1 == 1).map(|way| far[way]).fold(f64::INFINITY, f64::min);
        let mut all: Vec<f64> = self.held.iter().map(held).collect();
        let mut next = [0, 2].map(|way| (0..).zip(&all).filter(|(_, near)| **near == far[way]).map(|(i, near)| (*near, i)).collect::<VecDeque<(f64, u32)>>());
        while let Some(kind) = (0..2).filter(|k| !next[*k].is_empty()).min_by(|a, b| next[*a][0].0.total_cmp(&next[*b][0].0)) {
            let Some((near, i)) = next[kind].pop_front() else { break };
            if all[i as usize] < near {
                continue;
            }
            for (way, on) in self.on[i as usize].into_iter().enumerate().filter(|(_, on)| *on != NONE) {
                let there = near + far[way];
                if all[on as usize] > there {
                    all[on as usize] = there;
                    next[usize::from(far[way] > far[0])].push_back((there, on));
                }
            }
        }
        all
    }

    /// How far it is at each from one side that holds it to the other, straight across it.
    fn bridges(&self, far: &[f64; 8]) -> Vec<f64> {
        let mut steps = vec![[NONE; 8]; self.on.len()];
        // Lines come one after the other, so what the first four steps lead to is known by then,
        // and what the others lead to on the way back.
        let mut reach = |i: usize, ways: Range<usize>| {
            for way in ways {
                let before = match self.on[i][way] {
                    NONE => (self.held[i] >> way & 1 == 1).then_some(0),
                    on => Some(steps[on as usize][way]).filter(|s| *s != NONE),
                };
                steps[i][way] = before.map_or(NONE, |b| b + 1);
            }
        };
        (0..self.on.len()).for_each(|i| reach(i, 0..4));
        (0..self.on.len()).rev().for_each(|i| reach(i, 4..8));
        let across = |s: &[u32; 8]| (0..4).filter(|way| s[*way] != NONE && s[way + 4] != NONE).map(|way| s[way] as f64 * far[way] + s[way + 4] as f64 * far[way + 4]).fold(f64::INFINITY, f64::min);
        steps.iter().map(across).collect()
    }
}
