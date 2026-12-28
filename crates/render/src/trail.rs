//! Streaks that things leave in a picture when they fly through it while the
//! shutter is open.
//!
//! What lies behind shows through a streak, and a pixel of few samples would
//! have one or the other as luck will have it. The first paths do not tell:
//! where a streak is thin most of them miss it. But it is known what flies and
//! how far it gets, so all pixels on its way look more often at what is there.

use crate::bokeh::Image;
use crate::plan::SIDE;
use em_base::par;
use em_scene::{Camera, Item};

/// Looks that make a streak smooth. A shorter one in a film needs only one for
/// every pixel of its length: other frames show the same.
const SMOOTH: f32 = 16.0;
/// Shortest streak that counts, pixels.
const SHORT: f32 = 2.0;
/// Most looks for all streaks together, by pixel of the picture.
const MOST: f32 = 2.0;

/// The way of one thing over the picture, in pixels: a line, and how far from
/// it the thing and its blur reach.
pub struct Trail {
    ends: [(f32, f32); 2],
    pub reach: f32,
    looks: f32,
    /// How far its middle is from the lens, cm.
    away: f32,
    /// Radius of its blur disc, pixels.
    pub blur: f32,
}

impl Trail {
    /// Nothing for what stays where it is or is hardly smeared, as far as it is
    /// in the picture: a thing beside the lens gets far with every move of that.
    pub fn new(item: &Item, cam: &Camera, w: usize, h: usize) -> Option<Trail> {
        if item.off_camera || item.xf[0] == item.xf[1] || item.shape.bounds().is_empty() || cam.panorama {
            return None;
        }
        let half = 0.5 * w as f32;
        let b = item.shape.bounds();
        let corners: [_; 8] = std::array::from_fn(|k| b.lo + (b.hi - b.lo) * em_base::v3((k & 1) as f32, (k >> 1 & 1) as f32, (k >> 2) as f32));
        let at = |k: usize, p| Image::of(cam, item.xf[k].point(p), k as f32);
        let mids = [at(0, b.center())?, at(1, b.center())?];
        let high = h as f32 / w as f32;
        let held = |i: &Image| (i.x.clamp(-1.0, 1.0), i.y.clamp(-high, high));
        let (mut reach, mut way) = (0.0f32, 0.0f32);
        for c in corners {
            let ends = [at(0, c)?, at(1, c)?];
            let [a, b] = ends.each_ref().map(held);
            way = way.max((a.0 - b.0).hypot(a.1 - b.1));
            reach = ends.iter().zip(&mids).fold(reach, |r, (c, mid)| r.max(c.way(mid)));
        }
        if way * half < SHORT {
            return None;
        }
        let blur = half * mids.iter().map(|m| m.blur.0.abs().max(m.blur.1.abs())).fold(0.0, f32::max);
        let away = 0.5 * (mids[0].away() + mids[1].away());
        let ends = mids.map(|m| (half + m.x * half, 0.5 * h as f32 - m.y * half));
        Some(Trail { ends, reach: reach * half + blur + 1.0, looks: (way * half).min(SMOOTH), away, blur })
    }

    /// That of a thing which no other frame shows like this: it gets all the
    /// looks that make it smooth, however short its way.
    pub fn alone(self) -> Trail {
        Trail { looks: SMOOTH, ..self }
    }

    /// Left and upper border of all that it covers, and right and lower, if its
    /// ends spill over by a share of the way.
    pub fn around(&self, spill: f32) -> [f32; 4] {
        let ([a, b], r) = (self.ends, self.reach);
        let (dx, dy) = (spill * (a.0 - b.0).abs(), spill * (a.1 - b.1).abs());
        [a.0.min(b.0) - r - dx, a.1.min(b.1) - r - dy, a.0.max(b.0) + r + dx, a.1.max(b.1) + r + dy]
    }

    /// What it covers of the line at height `y`: a round end, the other, and
    /// all in between, which has a straight edge to each side.
    fn across(&self, y: f32) -> Option<(f32, f32)> {
        let ([a, b], r) = (self.ends, self.reach);
        if y <= a.1.min(b.1) - r || y >= a.1.max(b.1) + r {
            return None;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy).max(1e-6);
        let (mut from, mut to) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut meet = |x: f32| (from, to) = (from.min(x), to.max(x));
        for (x, high) in [a, b].map(|e| (e.0, y - e.1)) {
            if high.abs() < r {
                let half = (r * r - high * high).sqrt();
                [x - half, x + half].into_iter().for_each(&mut meet);
            }
        }
        for side in [r, -r] {
            let along = (y - a.1 - dx / len * side) / dy;
            if (0.0..=1.0).contains(&along) {
                meet(a.0 - dy / len * side + along * dx);
            }
        }
        (from < to).then_some((from, to))
    }
}

/// The least number of samples that pixels need, and how far from the lens the
/// nearest thing is that comes by, by squares `SIDE` pixels wide.
#[derive(Default)]
pub struct Streaks {
    w: usize,
    squares: Vec<(u32, f32)>,
}

impl Streaks {
    /// For a picture of `w` by `h` pixels, through which things fly on these
    /// `trails`.
    pub fn new(trails: &[Trail], w: usize, h: usize) -> Streaks {
        if trails.is_empty() {
            return Streaks::default();
        }
        let (cols, rows) = (w.div_ceil(SIDE), h.div_ceil(SIDE));
        let mut squares = vec![(0.0f32, f32::INFINITY); cols * rows];
        par::chunks_mut(&mut squares, cols, |y, row| {
            for t in trails {
                let Some((from, to)) = t.across((y as f32 + 0.5) * SIDE as f32) else { continue };
                // The first square with its middle beyond `x`.
                let first = |x: f32| (x / SIDE as f32 - 0.5).ceil().clamp(0.0, cols as f32) as usize;
                row[first(from)..first(to)].iter_mut().for_each(|s| *s = (s.0.max(t.looks), s.1.min(t.away)));
            }
        });
        // A storm of leaves must not cost more than the picture behind it.
        let share = (MOST * squares.len() as f32 / squares.iter().map(|s| s.0).sum::<f32>().max(1.0)).min(1.0);
        Streaks { w: cols, squares: squares.iter().map(|s| ((s.0 * share).ceil() as u32, s.1)).collect() }
    }

    /// Least number of samples that a pixel needs.
    pub fn samples(&self, x: usize, y: usize) -> u32 {
        self.at(x, y).map_or(0, |s| s.0)
    }

    /// Distance from the lens of the nearest thing that comes by there.
    pub fn away(&self, x: usize, y: usize) -> f32 {
        self.at(x, y).map_or(f32::INFINITY, |s| s.1)
    }

    fn at(&self, x: usize, y: usize) -> Option<&(u32, f32)> {
        self.squares.get(y / SIDE * self.w + x / SIDE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf, V3};
    use em_geo::{shapes, Shape};
    use std::sync::Arc;

    const W: usize = 160;
    const H: usize = 90;

    /// Trails of balls of 1 cm, 100 cm away, that move from one place to another.
    fn balls(ways: &[[V3; 2]]) -> Vec<Trail> {
        let shape = Arc::new(Shape::new(shapes::sphere(1.0, 12)));
        let item = |way: &[V3; 2]| Item { shape: shape.clone(), xf: way.map(Xf::translate), materials: vec![], id: 0, light: None, no_shadow: false, off_camera: false };
        let camera = Camera { xf: [Xf::look_at(v3(0.0, 0.0, 100.0), V3::ZERO, V3::Y); 2], focus: [100.0; 2], ..Camera::default() };
        ways.iter().filter_map(|w| Trail::new(&item(w), &camera, W, H)).collect()
    }

    #[test]
    fn what_flies_is_looked_at_all_along_its_way() {
        assert!(balls(&[[V3::ZERO; 2]]).is_empty(), "a thing at rest");
        let far = 10.0;
        let s = Streaks::new(&balls(&[[v3(-far, 0.0, 0.0), v3(far, 0.0, 0.0)]]), W, H);
        let cam = Camera::default();
        let pixels = |cm: f32| cm / (100.0 * cam.half_width()) * 0.5 * W as f32;
        let at = |x: f32, y: f32| s.samples((80.0 + pixels(x)) as usize, (45.0 - pixels(y)) as usize);
        for x in [-far, -0.5 * far, 0.0, far] {
            assert_eq!(at(x, 0.0), SMOOTH as u32, "{x} cm");
        }
        assert_eq!([at(far + 5.0, 0.0), at(0.0, 5.0)], [0; 2], "beside its way");
        assert!((s.away(80, 45) - 100.0).abs() < 1.0 && s.away(80, 5) == f32::INFINITY, "{} cm away", s.away(80, 45));
    }

    /// A trail covers just what is nearer to its middle line than it reaches.
    #[test]
    fn spans_are_what_is_near() {
        let ends = [(3.0, 4.0), (40.0, 25.0), (3.0, 25.0), (40.0, 4.0), (3.0, 4.0)];
        for (a, b) in ends.iter().zip(&ends[1..]).chain([(&ends[0], &ends[0]), (&ends[0], &ends[3]), (&ends[0], &ends[2])]) {
            let t = Trail { ends: [*a, *b], reach: 6.0, looks: 1.0, away: 1.0, blur: 0.0 };
            let near = |x: f32, y: f32| {
                let (px, py, dx, dy) = (x - a.0, y - a.1, b.0 - a.0, b.1 - a.1);
                let along = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
                (px - along * dx).hypot(py - along * dy) < t.reach
            };
            for y in (-9..40).map(|y| y as f32 + 0.3) {
                let (from, to) = t.across(y).unwrap_or((0.0, 0.0));
                for x in (-9..60).map(|x| x as f32 + 0.6) {
                    assert_eq!((from..to).contains(&x), near(x, y), "{a:?} to {b:?} at {x}, {y}");
                }
            }
        }
    }

    #[test]
    fn a_storm_costs_little_more_than_a_leaf() {
        let place = |k: usize| v3((k % 40) as f32 - 20.0, (k / 40) as f32 - 11.0, 0.0);
        let ways: Vec<_> = (0..900).map(|k| [place(k), place(k) + v3(9.0, 0.0, 0.0)]).collect();
        let s = Streaks::new(&balls(&ways), W, H);
        let all: u32 = s.squares.iter().map(|s| s.0).sum();
        assert!(all > 0 && all <= (MOST as u32 + 1) * s.squares.len() as u32, "{all} looks at {} squares", s.squares.len());
    }
}
