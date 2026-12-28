//! The disc of a small thing as the rows of a picture show it: some instants
//! together, and only as much of it as nothing hides.

use super::hidden::{is_free, lines, Hidden};
use super::spot::{Glass, Seen, Spot};
use super::OF_ROW;
use crate::frame::Overlay;
use crate::lens::Lens;
use crate::prepare::Prepared;
use em_base::{Fx8, V3x8, LANES};
use em_scene::Camera;
use std::ops::Range;

/// Beyond so many radii of the pupil no light gets to the film, even that of a
/// colour that goes astray.
const RIM: f32 = 1.3;
/// How much further apart than without errors the lens may take two places of the
/// film to two of the pupil.
const APART: f32 = 2.5;

/// What a row shows together of one thing.
pub(super) struct Disc<'a> {
    pub all: &'a [Spot],
    glass: Glass<'a>,
    /// Rows of the picture that may show it.
    pub rows: Range<usize>,
    /// Nothing stands between it and the lens.
    pub open: bool,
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

    /// Which rows show it, if not all: see `When`.
    pub fn turn(&self) -> Option<usize> {
        self.all[0].when.turn
    }

    /// Is this one of the rows that show it?
    pub fn has(&self, row: usize) -> bool {
        self.rows.contains(&row) && self.turn().is_none_or(|turn| row % OF_ROW == turn)
    }

    /// Columns that may show it in a row of a picture of `w` by `h` pixels.
    pub fn columns(&self, row: usize, (w, h): (usize, usize)) -> Range<usize> {
        let pixel = 2.0 / w as f32;
        let column = |x: f32| (((x + 1.0) / pixel).max(0.0) as usize).min(w);
        let all = self.all.iter().filter_map(|s| s.across(up(s, row, (w, h)), &self.glass, pixel));
        all.fold(w..0, |c, x| c.start.min(column(x.start))..c.end.max(column(x.end + pixel)))
    }

    /// What eight pixels of a row from column `x` on, so many `apart`, see of it at its
    /// instants, and all together.
    pub fn look(&self, cam: &Camera, (row, x): (usize, usize), apart: usize, (w, h): (usize, usize), seen: &mut Vec<Seen>) -> V3x8 {
        let pixel = 2.0 / w as f32;
        let look = |s: &Spot| {
            let steps = Fx8::from_array(std::array::from_fn(|l| (x + l * apart) as f32 + s.when.at.0));
            s.shine(&self.glass, cam, steps * pixel - 1.0, Fx8::splat(up(s, row, (w, h))), pixel)
        };
        seen.clear();
        if !self.still.as_ref().is_some_and(|s| s.seen(look(&s.middle), seen)) {
            seen.extend(self.all.iter().map(look));
        }
        seen.iter().fold(V3x8::zero(), |a, c| a + c.share)
    }

    /// Lay it over one row of a picture that is `h` rows high, where not all of it can be
    /// seen as much as is not `hidden`.
    pub fn draw(&self, cam: &Camera, row: usize, line: &mut [Overlay], h: usize, hidden: Option<&Hidden>) {
        if !self.has(row) {
            return;
        }
        let w = line.len();
        let mut seen: Vec<Seen> = Vec::with_capacity(self.all.len());
        for x in self.columns(row, (w, h)).step_by(LANES) {
            if !self.look(cam, (row, x), 1, (w, h), &mut seen).max_comp().gt(Fx8::zero()).any() {
                continue;
            }
            let left = hidden.map_or(V3x8::one(), |h| h.left(row, x));
            for (s, c) in self.all.iter().zip(&seen) {
                let seen = c.share * left;
                let (light, hides) = ((seen * V3x8::splat(s.light)).to_lanes(), seen.to_lanes());
                for (l, o) in line[x..].iter_mut().take(LANES).enumerate() {
                    o.light += light[l];
                    o.left *= (1.0 - s.cover * hides[l].y).max(0.0);
                }
            }
        }
    }
}

/// How high above the middle of the picture a row is, where a thing is looked at.
fn up(s: &Spot, row: usize, (w, h): (usize, usize)) -> f32 {
    h as f32 / w as f32 - (row as f32 + s.when.at.1) * 2.0 / w as f32
}
