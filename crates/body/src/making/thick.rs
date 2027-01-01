//! Walls, pins and webs that are too thin.
//!
//! Lines through a form find them, and how thick they are is measured between the faces
//! themselves: it does not depend on where the lines are.

use super::form::Form;
use super::near::{central, measured};
use super::cells::Marks;
use super::close::{Between, Close};
use super::spans::{across, laid, Grid, Span, Spans, ALONG};
use super::{Craft, Limits, SLACK};
use crate::wide::{dot, W3};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// A wall is so large, cm2, or else this part of the largest side of the box around the thing.
/// Less is an edge that did not come out well.
const ENOUGH: f64 = 0.01;
const PART: f64 = 0.05;
/// This part of that may be thinner than what is told: the finer one looks, the more corners one
/// finds that are a little thinner than all the rest.
const SPOT: f64 = 0.25;
/// Of what thins out half is thicker than is told. If it is a blade this part of it is thinner
/// than so much of that.
const THINNER: f64 = 0.25;
const BLADE: f64 = 0.6;
/// So many places of a wall are measured in the end, and of a pin.
const CLOSER: usize = 1000;
const ROUND: usize = 64;
/// Steps to the lines around one.
pub const AROUND: [[isize; 2]; 8] = [[-1, 0], [0, -1], [-1, -1], [1, -1], [1, 0], [0, 1], [1, 1], [-1, 1]];

/// Something too thin.
#[derive(Clone, Debug)]
pub struct Thin {
    pub thick: f64,
    pub at: W3,
    /// How much of it there is, cm2, if it is a wall.
    pub area: Option<f64>,
    pub craft: Craft,
}

/// Matter that is shorter along its line than a wall has to be.
struct Short {
    span: usize,
    at: [usize; 2],
    /// Where it comes in, the middle of it, and the faces on both sides.
    from: W3,
    middle: W3,
    faces: [u32; 2],
    thick: f64,
    lean: f64,
    /// Whether its two faces are level with each other: those of a wedge are not.
    level: bool,
    /// Not all around it are others whose faces are level.
    last: bool,
    /// The way through the wall is nearer to that of the line than to the other two axes. Of a
    /// line that leans more the two faces may be beside each other.
    best: bool,
    craft: Craft,
    /// How far it is from there to something thicker.
    far: f64,
}

impl Short {
    /// How much of a wall it stands for.
    fn area(&self, form: &Form) -> f64 {
        form.grain.powi(2) / self.lean
    }

    /// Is it told by what is right beside it whether it is too thin?
    fn is_known(&self) -> bool {
        let limits = self.craft.limits();
        !self.level || self.far <= limits.reach || self.thick < SLACK * limits.held || self.thick >= SLACK * limits.wall
    }

    /// Is it, if it is so `thick` there?
    fn is_too_thin(&self, thick: f64) -> bool {
        let limits = self.craft.limits();
        self.level && thick < SLACK * limits.held || self.far > limits.reach && thick < SLACK * limits.wall
    }
}

/// How thick a wall is of interest at most, cm.
pub fn reach(limits: Limits) -> f64 {
    SLACK * limits.wall
}

/// The thinnest thing of each craft that is thinner than that allows, but for what has a
/// `told` triangle on one side.
pub fn thin(form: &Form, close: &Close, grids: &[Grid; 3], told: &impl Fn(u32) -> bool) -> Vec<Thin> {
    let most = |from: u32, to: u32| form.craft[from as usize].or(form.craft[to as usize]).map(|c| c.limits().wall);
    let along = |marks: [Marks; 3]| laid(form, grids, marks, |spans| shorts(form, spans));
    let mut all = None;
    if !close.pointed {
        let marks = close.lines(grids, close.pairs.iter().filter(|p| p.what == Between::Matter), |a, b| most(a, b).map(|m| SLACK * m));
        if marks.iter().all(Marks::is_empty) {
            return vec![];
        }
        // Where something thicker is right beside all that is thin no one has to look farther.
        all = Some(along(marks)).filter(|all| all.iter().flatten().all(Short::is_known));
    }
    let shorts = all.unwrap_or_else(|| along(close.lines(grids, close.all_thin().iter(), most)));
    let crafts = [Craft::Printed, Craft::Milled].into_iter();
    crafts.filter_map(|craft| {
        let (level, other): (Vec<&Short>, Vec<&Short>) = shorts.iter().flatten().filter(|s| s.craft == craft && s.is_too_thin(s.thick) && !s.faces.iter().any(|t| told(*t))).filter(|s| s.level || close.pointed).partition(|s| s.level);
        // A pin has no two faces that are level with each other.
        wall(form, level).or_else(|| pin(form, close, other))
    })
    .collect()
}

/// The thinnest wall, if they are more than an edge that did not come out well.
fn wall(form: &Form, mut all: Vec<&Short>) -> Option<Thin> {
    all.retain(|s| s.best);
    let area: f64 = all.iter().map(|s| s.area(form)).sum();
    let sides = form.size();
    let largest = (0..3).map(|k| sides[k] * sides[(k + 1) % 3]).fold(0.0, f64::max);
    let enough = ENOUGH.min(PART * largest);
    if area <= enough {
        return None;
    }
    all.sort_by(|a, b| a.thick.total_cmp(&b.thick));
    // The first that is thicker than so much of it.
    let after = |much: f64| {
        let mut sum = 0.0;
        let first = all.iter().position(|s| {
            sum += s.area(form);
            sum >= much
        });
        first.unwrap_or(0)
    };
    let (thick, first) = if all[0].last {
        // It thins out towards an edge that is round, as a flat wire does, or there is no end
        // to that and it is a blade.
        let [part, half] = [THINNER, 0.5].map(|p| after(p * area));
        if all[part].thick < BLADE * all[half].thick { (0.0, 0) } else { (all[half].thick, half) }
    } else {
        // No two faces are closer than what they are parts of.
        let first = after(SPOT * enough);
        let mut thick = f64::INFINITY;
        for s in all[first..].iter().take(CLOSER) {
            if s.thick > thick - form.touch {
                break;
            }
            thick = Some(measured(form, s.faces, s.thick)).filter(|t| s.is_too_thin(*t)).map_or(thick, |t| t.min(thick));
        }
        if thick == f64::INFINITY {
            return None;
        }
        (thick, first)
    };
    // Where all of it is alike the middle is as good a place as any.
    let told = all[first].thick;
    let alike = all.iter().filter(|s| (s.thick - told).abs() < 0.01 * told + form.touch);
    let at = central(&alike.map(|s| s.middle).collect::<Vec<_>>());
    Some(Thin { thick: some(form, thick), at, area: Some(area), craft: all[0].craft })
}

fn pin(form: &Form, close: &Close, all: Vec<&Short>) -> Option<Thin> {
    let step = all.len().div_ceil(ROUND).max(1);
    let through = all.into_iter().step_by(step).filter_map(|s| straight(form, close, s).map(|(thick, at)| Thin { thick, at, area: None, craft: s.craft }));
    through.filter(|t| t.thick < SLACK * t.craft.limits().wall).min_by(|a, b| a.thick.total_cmp(&b.thick)).map(|t| Thin { thick: some(form, t.thick), ..t })
}

/// What is thinner than a thousandth of a millimetre is not there: how much less that is
/// comes from rounding.
fn some(form: &Form, thick: f64) -> f64 {
    if thick > form.touch.max(1e-4) { thick } else { 0.0 }
}

fn shorts(form: &Form, spans: &Spans) -> Vec<Short> {
    let mut of = vec![u32::MAX; spans.all.len()];
    let mut all: Vec<Short> = vec![];
    for ((k, s), at) in spans.all.iter().enumerate().zip(spans.places()) {
        let Some(craft) = form.craft[s.from as usize].or(form.craft[s.to as usize]) else { continue };
        let limit = craft.limits().wall;
        // Nothing that leans less against its line is thinner than that.
        if s.hi - s.lo >= limit / ALONG || s.hi - s.lo <= form.touch {
            continue;
        }
        let faces = [s.from, s.to];
        let (way, lean, level) = across(faces.map(|t| form.looks[t as usize]), spans.grid.ways[2]);
        let thick = (s.hi - s.lo) * lean;
        if thick < limit && lean >= ALONG {
            let best = spans.grid.ways.iter().all(|w| dot(*w, way).abs() <= lean + 1e-9);
            of[k] = all.len() as u32;
            let [from, middle] = [s.lo, 0.5 * (s.lo + s.hi)].map(|high| spans.point(at, high));
            all.push(Short { span: k, at, from, middle, faces, thick, lean, level, last: false, best, craft, far: f64::INFINITY });
        }
    }
    let beside = |s: &Short, step: [isize; 2]| {
        let own = spans.all[s.span];
        let slack = form.grain * (1.0 / s.lean.powi(2) - 1.0).max(0.0).sqrt() + form.touch;
        spans.beside(s.at, step).filter(move |j| meet(&own, &spans.all[*j], slack))
    };
    let last: Vec<bool> = all.iter().map(|s| !AROUND.iter().all(|step| beside(s, *step).any(|j| of[j] != u32::MAX && all[of[j] as usize].level))).collect();
    all.iter_mut().zip(last).for_each(|(s, l)| s.last = l);
    // From what is thicker inwards, always from the nearest that is known.
    let mut next = BinaryHeap::new();
    for i in 0..all.len() {
        let thicker = AROUND.iter().filter(|step| beside(&all[i], **step).any(|j| of[j] == u32::MAX)).map(|step| long(*step)).fold(f64::INFINITY, f64::min);
        if thicker < f64::INFINITY {
            all[i].far = thicker * form.grain / all[i].lean;
            next.push(Reverse((all[i].far.to_bits(), i as u32)));
        }
    }
    while let Some(Reverse((far, i))) = next.pop() {
        let far = f64::from_bits(far);
        if far > all[i as usize].far {
            continue;
        }
        for step in AROUND {
            for j in beside(&all[i as usize], step).map(|j| of[j]).filter(|j| *j != u32::MAX) {
                let there = far + long(step) * form.grain / all[j as usize].lean;
                if there < all[j as usize].far {
                    all[j as usize].far = there;
                    next.push(Reverse((there.to_bits(), j)));
                }
            }
        }
    }
    all
}

/// Do they have some height in common?
fn meet(a: &Span, b: &Span, slack: f64) -> bool {
    a.lo <= b.hi + slack && b.lo <= a.hi + slack
}

pub fn long(step: [isize; 2]) -> f64 {
    ((step[0] * step[0] + step[1] * step[1]) as f64).sqrt()
}

/// Straight through from the face where the line comes in, and where the middle of that is.
fn straight(form: &Form, close: &Close, s: &Short) -> Option<(f64, W3)> {
    let way = form.looks[s.faces[0] as usize].map(|c| -c);
    let (mut times, mut thick) = (1, 2.0 * form.touch);
    for (far, t) in close.tree.along(s.from, way) {
        // Two that have an edge in common may be met there, and that is once.
        if far > thick {
            times += if dot(form.looks[t as usize], way) > 0.0 { -1 } else { 1 };
            thick = far + 0.1 * form.touch;
        }
        if times == 0 {
            return Some((far, std::array::from_fn(|k| s.from[k] + 0.5 * far * way[k])));
        }
    }
    None
}
