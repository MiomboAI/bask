//! Holes that are too near to an edge, or to each other.

use super::cells::{Cells, Marks};
use super::close::{Between, Close, Pair};
use super::form::Form;
use super::near::measured;
use super::spans::{across, Grid, Spans, ALONG};
use super::{round, Craft, Limits, SLACK};
use crate::sides::LONE;
use crate::wide::{dot, W3};

/// Beside a hole a wall is so many times as thick as it has to be elsewhere, for the drill
/// pushes it out and the screw pulls at it, or as this part of how wide the hole is, if that is
/// less.
const TIMES: f64 = 2.0;
const PART: f64 = 0.25;
/// If more of a wall around a hole than this is not thicker than so many times what is too
/// thin, that is a tube, and meant so.
const TUBE: f64 = 0.3;
const SOME: f64 = 1.5;
/// What the corners of one triangle tell of how wide a hole is may be so many times too little.
const UNSURE: f64 = 1.5;

/// How much of a wall beside a hole is of interest at most, cm.
pub fn reach(limits: Limits) -> f64 {
    SLACK * TIMES * limits.wall
}

/// How much of a wall there should be beside a hole so wide.
fn least(craft: Craft, wide: f64) -> f64 {
    (TIMES * craft.limits().wall).min(PART * wide)
}

#[derive(Clone, Debug)]
pub struct Near {
    /// How wide the hole is, what is left beside it, and how much that should be.
    pub wide: f64,
    pub wall: f64,
    pub least: f64,
    /// The middle of what is left.
    pub at: W3,
    pub craft: Craft,
}

/// The hole beside which there is least, and which triangles are on one that is too near.
pub fn near_an_edge(form: &Form, close: &Close, grids: &[Grid; 3]) -> Option<(Near, Vec<bool>)> {
    // Most forms have no round wall that is close to another, and nobody has to ask then which
    // of their faces are holes.
    let least_of = |t: u32, wide: f64| form.craft[t as usize].map(|c| least(c, wide));
    let mut walls: Vec<&Pair> = close.pairs.iter().filter(|p| p.what == Between::Matter).collect();
    walls.retain(|p| {
        let least = p.faces.iter().filter_map(|t| least_of(*t, UNSURE * form.hollow(*t)?)).reduce(f64::max);
        least.is_some_and(|l| close.are_near(grids, p, SLACK * l))
    });
    if walls.is_empty() {
        return None;
    }
    let (holes, of) = round::holes(form, walls.iter().flat_map(|w| w.faces));
    let mut too_near = vec![false; holes.len()];
    for wall in walls {
        let own = wall.faces.map(|t| of[t as usize]);
        for (hole, face) in own.into_iter().zip(wall.faces).filter(|(hole, _)| *hole != LONE && own[0] != own[1]) {
            too_near[hole as usize] |= least_of(face, holes[hole as usize]).is_some_and(|l| close.are_near(grids, wall, SLACK * l));
        }
    }
    if !too_near.contains(&true) {
        return None;
    }
    struct Thin {
        near: Option<Near>,
        area: f64,
        looked: f64,
    }
    let mut thin: Vec<Thin> = holes.iter().map(|_| Thin { near: None, area: 0.0, looked: 0.0 }).collect();
    for grid in grids {
        // All around those holes, to know how much of a wall there is.
        let mut marks = Marks::none(grid.many);
        (0..).zip(&of).filter(|(_, hole)| too_near.get(**hole as usize) == Some(&true)).for_each(|(t, _): (usize, _)| grid.cover(form.body.tri[t], &mut marks));
        let cells = Cells::from(marks);
        let spans = Spans::of(form, grid, &cells);
        for (s, at) in spans.all.iter().zip(spans.places()) {
            for (face, beyond) in [(s.from, s.to), (s.to, s.from)] {
                let (hole, Some(craft)) = (of[face as usize] as usize, form.craft[face as usize]) else { continue };
                let Some(wide) = holes.get(hole) else { continue };
                let (_, lean, level) = across([s.from, s.to].map(|t| form.looks[t as usize]), grid.ways[2]);
                let own = dot(form.looks[face as usize], grid.ways[2]).abs();
                // Each part of its wall is looked at along that axis which it faces most.
                let best = grid.ways.iter().all(|w| dot(*w, form.looks[face as usize]).abs() <= own + 1e-9);
                let area = form.grain.powi(2) / own.max(0.1);
                let t = &mut thin[hole];
                t.looked += if best { area } else { 0.0 };
                let least = least(craft, *wide);
                let wall = (s.hi - s.lo) * lean;
                if !level || lean < ALONG || wall >= SOME * least || of[beyond as usize] as usize == hole {
                    continue;
                }
                t.area += if best { area } else { 0.0 };
                // The faces of two round holes that are level with each other need not be over
                // each other, and are farther apart then.
                let better = |wall: f64, near: &Option<Near>| wall < SLACK * least && near.as_ref().is_none_or(|n| wall < n.wall - form.touch);
                if better(wall, &t.near) {
                    let wall = measured(form, [s.from, s.to], wall);
                    if better(wall, &t.near) {
                        t.near = Some(Near { wide: *wide, wall, least, at: spans.point(at, 0.5 * (s.lo + s.hi)), craft });
                    }
                }
            }
        }
    }
    let near: Vec<Option<Near>> = thin.into_iter().map(|t| t.near.filter(|_| t.area < TUBE * t.looked)).collect();
    let on = of.iter().map(|h| near.get(*h as usize).is_some_and(Option::is_some)).collect();
    near.into_iter().flatten().min_by(|a, b| (a.wall / a.least).total_cmp(&(b.wall / b.least))).map(|n| (n, on))
}
