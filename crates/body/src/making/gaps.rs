//! Slots and clearances that are too narrow to stay open, or for any tool to get into.

use super::close::{Between, Close};
use super::form::Form;
use super::near::{central, measured};
use super::spans::{across, laid, Grid, Spans, ALONG};
use super::thick::AROUND;
use super::{Craft, Limits, SLACK};
use crate::groups::Groups;
use crate::wide::{dot, W3};

/// Where two round things touch the gap beside that gets as narrow as one likes. Of one
/// that was meant most is no more than so many times as wide as its narrowest place.
const EVEN: f64 = 3.0;
/// So many places are measured in the end.
const CLOSER: usize = 64;
/// A face of something flat looks the same way at its corners, but for so much, as a cosine.
const FLAT: f64 = 0.9999;
/// And it goes on for so many times as far as it is wide, whichever way one goes.
const DEEP: f64 = 1.0;

#[derive(Clone, Debug)]
pub struct Gap {
    pub wide: f64,
    pub at: W3,
}

/// Air between the faces of two triangles.
struct Narrow {
    faces: [u32; 2],
    lo: f64,
    hi: f64,
    at: [usize; 2],
    wide: f64,
    /// The way across it is nearer to that of the line than to the other two axes.
    best: bool,
}

/// How wide a gap is of interest at most, cm.
pub fn reach(limits: Limits) -> f64 {
    SLACK * limits.gap.max(limits.fit)
}

/// The narrowest gap that is narrower than `limit` in what is made by a craft. `counts` tells
/// how wide one between these two solids is at least, or within one, if it counts.
pub fn narrow(form: &Form, close: &Close, grids: &[Grid; 3], craft: Craft, limit: f64, counts: impl Fn(u32, u32) -> Option<f64> + Sync) -> Option<Gap> {
    let limit = SLACK * limit;
    let made = |t: u32| form.craft[t as usize] == Some(craft);
    let most = |a: u32, b: u32| (made(a) || made(b)).then(|| counts(form.solid[a as usize], form.solid[b as usize])).flatten().map(|_| limit);
    let marks = close.lines(grids, close.pairs.iter().filter(|p| p.what == Between::Air), most);
    let found = laid(form, grids, marks, |spans| narrowest(form, spans, craft, limit, &counts));
    found.into_iter().flatten().min_by(|a, b| a.wide.total_cmp(&b.wide))
}

fn narrowest(form: &Form, spans: &Spans, craft: Craft, limit: f64, counts: &impl Fn(u32, u32) -> Option<f64>) -> Option<Gap> {
    let mut all: Vec<Narrow> = vec![];
    // The first gap over each span that is among them.
    let mut of = vec![u32::MAX; spans.all.len()];
    for (k, at) in spans.places().enumerate() {
        if k + 1 >= spans.line(at).end {
            continue;
        }
        let (below, above) = (spans.all[k], spans.all[k + 1]);
        let faces = [below.to, above.from];
        let made = |t: u32| form.craft[t as usize] == Some(craft);
        if above.lo - below.hi >= 2.0 * limit || !faces.into_iter().any(made) {
            continue;
        }
        let Some(least) = counts(form.solid[faces[0] as usize], form.solid[faces[1] as usize]) else { continue };
        let (way, lean, level) = across(faces.map(|t| form.looks[t as usize]), spans.grid.ways[2]);
        let wide = (above.lo - below.hi) * lean;
        if level && lean >= ALONG && wide < limit && wide > least {
            of[k] = all.len() as u32;
            all.push(Narrow { faces, lo: below.hi, hi: above.lo, at, wide, best: spans.grid.ways.iter().all(|w| dot(*w, way).abs() <= lean + 1e-9) });
        }
    }
    // Those that go on from line to line are one.
    let mut groups = Groups::new(all.len());
    for (i, a) in all.iter().enumerate() {
        let slack = 2.0 * form.grain;
        for j in AROUND[..4].iter().flat_map(|step| spans.beside(a.at, *step)).map(|k| of[k]).filter(|j| *j != u32::MAX) {
            let b = &all[j as usize];
            if a.lo <= b.hi + slack && b.lo <= a.hi + slack {
                groups.unite(i as u32, j);
            }
        }
    }
    let mut order: Vec<(u32, &Narrow, u32)> = (0..).zip(&all).zip(depths(form, spans, &all, &of)).map(|((i, n), deep)| (groups.first(i), n, deep)).collect();
    order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.wide.total_cmp(&b.1.wide)));
    let gaps = order.chunk_by(|a, b| a.0 == b.0).filter_map(|one| {
        let (least, most) = (one[0].1, one[one.len() / 2].1.wide);
        let deep = form.grain * (2 * one.iter().map(|n| n.2).max().unwrap_or(0)).saturating_sub(1) as f64;
        if !one.iter().any(|n| n.1.best) || deep < DEEP * most || most > EVEN * least.wide {
            return None;
        }
        // If most of its border is where it only gets wider, two round things come by each
        // other there, as the turns of a spring do. Flat ones have edges that may be round.
        let flat = one.iter().filter(|n| n.1.faces.iter().all(|t| form.turns(*t) > FLAT)).count();
        let (ends, opens) = one.iter().map(|n| border(form, spans, n.1, &of)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        if 2 * flat < one.len() && ends <= opens {
            return None;
        }
        let alike = one.iter().map(|n| n.1).take_while(|n| n.wide < 1.01 * least.wide + form.touch);
        let at = central(&alike.map(|n| spans.point(n.at, 0.5 * (n.lo + n.hi))).collect::<Vec<_>>());
        let wide = one.iter().take(CLOSER).map(|n| measured(form, n.1.faces, n.1.wide)).fold(least.wide, f64::min);
        // Those that touch somewhere were meant to.
        let [a, b] = least.faces.map(|t| form.solid[t as usize]);
        (wide > counts(a, b)?).then_some(Gap { wide, at })
    });
    gaps.min_by(|a, b| a.wide.total_cmp(&b.wide))
}

/// To how many sides of a place the gap ends there, and to how many it gets wider.
fn border(form: &Form, spans: &Spans, n: &Narrow, of: &[u32]) -> (u32, u32) {
    let (mut ends, mut opens) = (0, 0);
    for step in [AROUND[0], AROUND[1], AROUND[4], AROUND[5]] {
        let line = spans.beside(n.at, step);
        let slack = 2.0 * form.grain;
        let gap = (line.start..line.end.saturating_sub(1)).find(|k| spans.all[*k].hi <= n.hi + slack && n.lo <= spans.all[*k + 1].lo + slack);
        match gap {
            Some(k) if of[k] != u32::MAX => {}
            Some(k) => {
                // One that goes on around a pin is only seen better along another axis.
                let faces = [spans.all[k].to, spans.all[k + 1].from];
                let (_, lean, level) = across(faces.map(|t| form.looks[t as usize]), spans.grid.ways[2]);
                opens += u32::from(!level || lean > 0.5);
            }
            None => ends += 1,
        }
    }
    (ends, opens)
}

/// How many steps it is from each to where the gap ends, 1 at its border.
fn depths(form: &Form, spans: &Spans, all: &[Narrow], of: &[u32]) -> Vec<u32> {
    let slack = 2.0 * form.grain;
    let beside = |i: usize| {
        AROUND.map(|step| {
            let a = &all[i];
            spans.beside(a.at, step).map(|k| of[k]).filter(|j| *j != u32::MAX).find(|j| a.lo <= all[*j as usize].hi + slack && all[*j as usize].lo <= a.hi + slack)
        })
    };
    let mut deep: Vec<u32> = (0..all.len()).map(|i| u32::from(beside(i).iter().any(Option::is_none))).collect();
    let mut last: Vec<usize> = (0..all.len()).filter(|i| deep[*i] == 1).collect();
    let mut step = 1;
    while !last.is_empty() {
        step += 1;
        let next: Vec<usize> = last.iter().flat_map(|i| beside(*i)).flatten().map(|j| j as usize).collect();
        last = next.into_iter().filter(|j| deep[*j] == 0 && std::mem::replace(&mut deep[*j], step) == 0).collect();
    }
    deep
}
