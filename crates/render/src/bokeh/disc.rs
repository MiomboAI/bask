//! The disc of a small thing as the rows of a picture show it: some instants
//! together, and only as much of it as nothing hides.
//!
//! Still lamps take the `Still` single-lookup path whenever all instants lie well
//! inside or outside the pupil, falling back to per-instant shading only near the
//! rim. Moving lamps delegate row spans and time integration to `Trail`.

use super::hidden::{is_free, lines, Hidden};
use super::spot::{Glass, Seen, Spot};
use super::trail::Trail;
use super::OF_ROW;
use crate::frame::Overlay;
use crate::lens::Lens;
use crate::prepare::Prepared;
use em_base::{Fx8, Mx8, V3x8, LANES, V3};
use em_scene::Camera;
use std::ops::Range;

const RIM: f32 = 1.3;
pub(super) const APART: f32 = 2.5;

/// What a row shows together of one thing.
pub(super) struct Disc<'a> {
    pub all: &'a [Spot],
    pub glass: Glass<'a>,
    pub rows: Range<usize>,
    pub open: bool,
    still: Option<Still>,
    pub trail: Option<Trail>,
}

/// One that hardly moves (always a lamp with `cover == 0`): away from the rim, one
/// lookup stands for all instants.
struct Still { middle: Spot, aside: Vec<(f32, f32)>, inside: f32, outside: f32, light: V3 }

impl Still {
    fn new(all: &[Spot], lens: &Lens, pixel: f32) -> Option<Still> {
        all[0].when.turn?;
        debug_assert!(all.iter().all(|s| s.cover == 0.0));
        let middle = Spot::middle(all);
        let aside: Vec<_> = all.iter().map(|s| s.aside(&middle, pixel)).collect();
        let (soft, far, beyond) = (middle.soft(pixel), aside.iter().map(|a| a.0.hypot(a.1)).fold(0.0, f32::max), lens.beyond(middle.least_blur()));
        Some(Still {
            middle, aside,
            inside: soft + soft * soft * 0.1 + APART * far,
            outside: -(soft + beyond + APART * far + 0.02),
            light: all.iter().fold(V3::ZERO, |a, s| a + s.light),
        })
    }

    fn inside_all(&self, seen: Seen, all: &mut Vec<Seen>) -> bool {
        let same = seen.inside.gt(Fx8::splat(self.inside)).all();
        if same { all.extend(self.aside.iter().map(|&(x, y)| Seen { x: seen.x + x, y: seen.y + y, ..seen })); }
        same
    }

    fn outside_all(&self, seen: &Seen) -> bool { seen.inside.lt(Fx8::splat(self.outside)).all() }
}

impl<'a> Disc<'a> {
    pub fn new(all: &'a [Spot], r: &Prepared, lens: &Lens<'a>, (w, h): (usize, usize)) -> Disc<'a> {
        let pixel = 2.0 / w as f32;
        let rows = all.iter().map(|s| s.rows(w, h, lens)).reduce(|a, b| a.start.min(b.start)..a.end.max(b.end)).unwrap_or(0..0);
        let far = |s: &Spot| RIM + 2.0 * s.soft(pixel);
        let open = rows.is_empty() || all[0].open || is_free(&all[0], r, &r.matter.between(&lines(all, |i| [[-far(&all[i]), far(&all[i])]; 2]), all[0].goal));
        let glass = all[all.len() / 2].glass(lens, pixel);
        Disc { all, still: Still::new(all, lens, pixel), trail: Trail::new(all, &glass, pixel), glass, rows, open }
    }

    pub fn turn(&self) -> Option<usize> { self.all[0].when.turn }
    pub fn has(&self, row: usize) -> bool { self.rows.contains(&row) && self.turn().is_none_or(|turn| row % OF_ROW == turn) }

    pub fn columns(&self, row: usize, (w, h): (usize, usize)) -> Range<usize> {
        if let Some(trail) = &self.trail { return trail.columns(h as f32 / w as f32 - (row as f32 + 0.5) * 2.0 / w as f32, (w, h)); }
        let pixel = 2.0 / w as f32;
        let col = |x: f32| (((x + 1.0) / pixel).max(0.0) as usize).min(w);
        self.all.iter().filter_map(|s| s.across(up(s, row, (w, h)), &self.glass, pixel)).fold(w..0, |c, x| c.start.min(col(x.start))..c.end.max(col(x.end + pixel)))
    }

    pub fn pupil_row(&self, cam: &Camera, (row, x, apart): (usize, usize, usize), cap: usize, (w, h): (usize, usize), seen: &mut Vec<Seen>) {
        let pixel = 2.0 / w as f32;
        let steps_of = |s: &Spot| Fx8::from_array(std::array::from_fn(|l| (x + l.min(cap) * apart) as f32 + s.when.at.0)) * pixel - 1.0;
        seen.clear();
        if let Some(still) = &self.still {
            let mid = still.middle.pupil_inside(&self.glass, cam, steps_of(&still.middle), Fx8::splat(up(&still.middle, row, (w, h))), pixel);
            if still.inside_all(mid, seen) { return; }
        }
        seen.extend(self.all.iter().map(|s| s.pupil(&self.glass, cam, steps_of(s), Fx8::splat(up(s, row, (w, h))), pixel)));
    }

    pub fn locate(&self, cam: &Camera, (row, x, apart): (usize, usize, usize), (w, h): (usize, usize), seen: &mut Vec<Seen>) -> Mx8 {
        let pixel = 2.0 / w as f32;
        let at = |s: &Spot| s.locate(&self.glass, cam, Fx8::from_array(std::array::from_fn(|l| (x + l * apart) as f32 + s.when.at.0)) * pixel - 1.0, Fx8::splat(up(s, row, (w, h))), pixel);
        seen.clear();
        if let Some(still) = &self.still {
            let (mid, lit) = at(&still.middle);
            if still.outside_all(&mid) { return Mx8::splat(false); }
            if still.inside_all(mid, seen) { return lit; }
        }
        self.all.iter().fold(Mx8::splat(false), |lit, s| { let (c, m) = at(s); seen.push(c); lit | m })
    }

    pub fn draw(&self, cam: &Camera, row: usize, line: &mut [Overlay], h: usize, hidden: Option<&Hidden>) {
        if !self.has(row) { return; }
        if let Some(trail) = &self.trail { trail.draw_row((self.all, &self.glass), cam, (row, h), line, hidden); return; }
        let (w, pixel) = (line.len(), 2.0 / line.len() as f32);
        let look = |s: &Spot, x: usize| s.shine(&self.glass, cam, Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + s.when.at.0)) * pixel - 1.0, Fx8::splat(up(s, row, (w, h))), pixel);
        for x in self.columns(row, (w, h)).step_by(LANES) {
            let left = hidden.map_or(V3x8::one(), |h| h.left(row, x));
            if !left.max_comp().gt(Fx8::zero()).any() { continue; }
            if let Some(still) = &self.still {
                let mid = look(&still.middle, x);
                if still.outside_all(&mid) { continue; }
                let acc = if mid.inside.gt(Fx8::splat(still.inside)).all() { mid.share * V3x8::splat(still.light) }
                    else { self.all.iter().fold(V3x8::zero(), |a, s| a + look(s, x).share * V3x8::splat(s.light)) };
                if acc.max_comp().gt(Fx8::zero()).any() {
                    let light = (acc * left).to_lanes();
                    for (l, o) in line[x..].iter_mut().take(LANES).enumerate() { o.light += light[l]; }
                }
                continue;
            }
            for s in self.all {
                let c = look(s, x);
                if !c.share.max_comp().gt(Fx8::zero()).any() { continue; }
                let vis = c.share * left;
                let (light, hides) = ((vis * V3x8::splat(s.light)).to_lanes(), vis.to_lanes());
                for (l, o) in line[x..].iter_mut().take(LANES).enumerate() {
                    o.light += light[l];
                    o.left *= (1.0 - s.cover * hides[l].y).max(0.0);
                }
            }
        }
    }
}

fn up(s: &Spot, row: usize, (w, h): (usize, usize)) -> f32 {
    h as f32 / w as f32 - (row as f32 + s.when.at.1) * 2.0 / w as f32
}
