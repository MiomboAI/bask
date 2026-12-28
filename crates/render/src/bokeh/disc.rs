//! The disc of a small thing as the rows of a picture show it: some instants
//! together, and only as much of it as nothing hides.

use super::spot::{Glass, Seen, Spot};
use super::{When, OF_ROW};
use crate::frame::Overlay;
use crate::lens::Lens;
use crate::matter::{Between, Goal};
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::{Fx8, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::Lines;
use std::ops::Range;

/// Rays by which eight pixels find out whether something stands before a lamp, over
/// all instants, and those that tell how much where they do not agree, along the
/// edge of a leaf. Of every instant there are at least so many.
pub(super) const RAYS: usize = 32;
pub(super) const MORE: usize = 160;
/// Where less of a lamp than this can be seen, so many again.
const LITTLE: f32 = 0.12;
const MOST: usize = 576;
const FEWEST: usize = 2;
/// What is to be seen of a lamp behind twigs in places counts by how much it is
/// more than this part of it: less would be found by some pixels and not by others.
const SLIVER: f32 = 0.03;
/// Shares of light that differ by less are the same.
const ALIKE: f32 = 0.02;
/// Beyond so many radii of the pupil no light gets to the film, even that of a
/// colour that goes astray.
const RIM: f32 = 1.3;
/// More than a picture has.
const MOST_COLUMNS: usize = 1 << 14;
/// How much further apart than without errors the lens may take two places of the
/// film to two of the pupil.
const APART: f32 = 2.5;

/// What a row shows together of one thing.
pub(super) struct Disc<'a> {
    all: &'a [Spot],
    glass: Glass<'a>,
    /// Rows of the picture that may show it.
    pub rows: Range<usize>,
    /// Nothing stands between it and the lens.
    open: bool,
    still: Option<Still>,
}

/// One that hardly moves. All that a row shows of it is spread evenly over the pixel
/// and the exposure, and where neither gets near its rim one look will do.
struct Still {
    /// In the middle of the pixel and of the exposure.
    middle: Spot,
    /// How far away from there each looks through the pupil, and how far inside it that
    /// has to be.
    aside: Vec<(f32, f32)>,
    inside: f32,
}

impl Still {
    fn new(all: &[Spot], pixel: f32) -> Option<Still> {
        all[0].when.turn?;
        let middle = Spot::middle(all);
        let aside: Vec<_> = all.iter().map(|s| s.aside(&middle, pixel)).collect();
        let (soft, far) = (middle.soft(pixel), aside.iter().map(|a| a.0.hypot(a.1)).fold(0.0, f32::max));
        Some(Still { middle, aside, inside: soft + soft * soft * 0.1 + APART * far })
    }

    /// What all of them see, if it is the same but for the marks of the lens.
    fn seen(&self, seen: Seen, all: &mut Vec<Seen>) -> bool {
        let same = seen.inside.gt(Fx8::splat(self.inside)).all();
        if same {
            all.extend(self.aside.iter().map(|&(x, y)| Seen { x: seen.x + x, y: seen.y + y, ..seen }));
        }
        same
    }
}

impl<'a> Disc<'a> {
    /// That of one thing at the instants `all`, in pictures of `w` by `h` pixels.
    pub fn new(all: &'a [Spot], r: &Prepared, lens: &Lens<'a>, (w, h): (usize, usize)) -> Disc<'a> {
        let pixel = 2.0 / w as f32;
        let rows = all.iter().map(|s| s.rows(w, h, lens)).reduce(|a, b| a.start.min(b.start)..a.end.max(b.end)).unwrap_or(0..0);
        let far = |s: &Spot| RIM + 2.0 * s.soft(pixel);
        let open = all[0].open || is_free(&all[0], r, &r.matter.between(&lines(all, |i| [[-far(&all[i]), far(&all[i])]; 2]), all[0].goal));
        Disc { all, glass: all[0].glass(lens, pixel), rows, open, still: Still::new(all, pixel) }
    }

    /// Lay it over one row of a picture that is `h` rows high.
    pub fn draw(&self, r: &Prepared, row: usize, line: &mut [Overlay], h: usize, m: &mut Machine) {
        let (all, cam) = (self.all, &r.scene.camera);
        if all[0].when.turn.is_some_and(|turn| row % OF_ROW != turn) {
            return;
        }
        let w = line.len();
        let pixel = 2.0 / w as f32;
        let up = |s: &Spot| h as f32 / w as f32 - (row as f32 + s.when.at.1) * pixel;
        let column = |x: f32| (((x + 1.0) / pixel).max(0.0) as usize).min(w);
        let columns = all.iter().filter_map(|s| s.across(up(s), &self.glass, pixel)).fold(w..0, |c, x| c.start.min(column(x.start))..c.end.max(column(x.end + pixel)));
        let mut seen: Vec<Seen> = Vec::with_capacity(all.len());
        for x in columns.step_by(LANES) {
            let n = LANES.min(w - x);
            seen.clear();
            let look = |s: &Spot| {
                let steps = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + s.when.at.0));
                s.shine(&self.glass, cam, steps * pixel - 1.0, Fx8::splat(up(s)), pixel)
            };
            if !self.still.as_ref().is_some_and(|s| s.seen(look(&s.middle), &mut seen)) {
                seen.extend(all.iter().map(look));
            }
            let share = seen.iter().fold(V3x8::zero(), |a, c| a + c.share);
            if !share.max_comp().gt(Fx8::zero()).any() {
                continue;
            }
            let left = if self.open { V3x8::one() } else { unblocked(all, r, &seen, (row, x), n, pixel, m) };
            for (s, c) in all.iter().zip(&seen) {
                let seen = c.share * left;
                let (light, hides) = ((seen * V3x8::splat(s.light)).to_lanes(), seen.to_lanes());
                for (l, o) in line[x..x + n].iter_mut().enumerate() {
                    o.light += light[l];
                    o.left *= (1.0 - s.cover * hides[l].y).max(0.0);
                }
            }
        }
    }
}

/// All lines to a thing at the instants `all` from pupil points that are, at number
/// `i` of them, in the ranges `points(i)` along both axes.
fn lines(all: &[Spot], points: impl Fn(usize) -> [[f32; 2]; 2]) -> Lines {
    let ends = all.iter().enumerate().map(|(i, s)| s.ends(points(i)));
    let (from, to) = ends.reduce(|a, b| (a.0.union(&b.0), a.1.union(&b.1))).expect("an instant");
    Lines::new(from, to)
}

/// Is a thing in full view along lines that have only this in their way?
fn is_free(s: &Spot, r: &Prepared, there: &Between) -> bool {
    there.is_nothing() && r.clouds.is_empty() && s.goal != Goal::Sun
}

/// The share of the thing's light that reaches the pupil points which it was `seen`
/// through at the instants `all`, for pixels of that `row` from that `column` on.
/// Instants that a row shows together ask together: each for itself would often miss
/// what shows of a lamp behind a leaf.
fn unblocked(all: &[Spot], r: &Prepared, seen: &[Seen], (row, column): (usize, usize), n: usize, pixel: f32, m: &mut Machine) -> V3x8 {
    let one = &all[0];
    let there = Fx8::from_array(std::array::from_fn(|l| l as f32)).lt(Fx8::splat(n as f32));
    let lit: Mx8 = seen.iter().fold(Fx8::zero(), |a, c| a + c.share.max_comp()).gt(Fx8::zero()) & there;
    let there = r.matter.between(&lines(all, |i| all[i].points(&seen[i], lit, pixel)), one.goal);
    if is_free(one, r, &there) {
        return V3x8::one();
    }
    let lanes: Vec<usize> = lit.each().collect();
    let first = (row * MOST_COLUMNS + column) as u32;
    let mut out = [V3::ZERO; LANES];
    // To a speck every line is the same.
    if one.is_point() {
        let sights = lanes.iter().map(|&l| one.sight_to(&seen[0], l, combine(one.seed, first + l as u32), None, pixel)).collect();
        lanes.iter().zip(one.left(r, &there, sights, m)).for_each(|(&l, left)| out[l] = left);
        return V3x8::from_lanes(|l| out[l]);
    }
    // Those of one pixel are spread evenly over the exposure, the pixel and the
    // lamp, whatever the instants that they belong to.
    let (When { rank, of, .. }, mut from) = (one.when, 0);
    let others = of / all.len();
    let mut ask = |of_all: usize, some: &[usize]| {
        let each = (of_all / others).max(FEWEST);
        let numbers = from + rank * each..from + (rank + 1) * each;
        from += others * each;
        let sights = some.iter().flat_map(|&l| {
            let pixel_seed = combine(one.seed, first + l as u32);
            numbers.clone().map(move |i| all[i % all.len()].sight_to(&seen[i % all.len()], l, pixel_seed, Some(i as u32), pixel))
        });
        (each, one.left(r, &there, sights.collect(), m))
    };
    let (each, told) = ask(RAYS, &lanes);
    let of = |f: fn(f32, f32) -> f32| told.iter().map(|v| v.y).reduce(f).unwrap_or(0.0);
    if of(f32::max) - of(f32::min) <= ALIKE {
        for (&l, told) in lanes.iter().zip(told.chunks(each)) {
            out[l] = told.iter().fold(V3::ZERO, |a, v| a + *v) / each as f32;
        }
        return V3x8::from_lanes(|l| out[l]);
    }
    // An edge that all lines of one pixel have missed is found by those next to
    // it. How much shows is told by lines to points that all pixels share. What
    // little shows of a lamp is still bright, and takes more of them.
    let (mut torn, mut asked) = (lanes.clone(), 0);
    for many in [MORE, MOST] {
        let (more, told) = ask(many, &torn);
        for (&l, told) in torn.iter().zip(told.chunks(more)) {
            out[l] = told.iter().fold(out[l] * asked as f32, |a, v| a + *v) / (asked + more) as f32;
        }
        asked += more;
        torn.retain(|&l| (1e-4..LITTLE).contains(&out[l].y));
        if torn.is_empty() {
            break;
        }
    }
    for l in lanes {
        out[l] *= ((1.0 - SLIVER / out[l].y.max(1e-6)) / (1.0 - SLIVER)).max(0.0);
    }
    V3x8::from_lanes(|l| out[l])
}
