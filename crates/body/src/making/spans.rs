//! A form along lines that go through it side by side: where there is matter, and between
//! which of its faces. What solids share counts once, and what touches is one.

use super::cells::{Cells, Marks};
use super::form::Form;
use super::thick::AROUND;
use crate::lines::{middles, Lines};
use crate::wide::{dot, wide, W3};
use em_base::par;
use std::array::from_fn;
use std::collections::BTreeSet;
use std::ops::Range;

/// Matter from one face to another, by the numbers of the triangles.
#[derive(Copy, Clone, Debug)]
pub struct Span {
    pub lo: f64,
    pub hi: f64,
    pub from: u32,
    pub to: u32,
}

/// Lines that go by so close, in steps from one to the next, are laid as well: that is far more
/// than rounding.
pub const BESIDE: f64 = 1e-2;

/// Where lines may go through a form.
pub struct Grid {
    /// Two ways across them, and the one along them.
    pub ways: [W3; 3],
    pub grain: f64,
    pub many: [usize; 2],
    /// Where the first one is.
    corner: [f64; 2],
    /// The corners of the form as they see it, with every line in the middle of a square, one
    /// long, that begins at 0.
    pub p: Vec<W3>,
}

impl Grid {
    pub fn of(form: &Form, ways: [W3; 3], grain: f64) -> Grid {
        let mut p: Vec<W3> = form.body.p.iter().map(|p| ways.map(|w| dot(wide(*p), w) / grain)).collect();
        let lo: W3 = p.iter().fold([f64::INFINITY; 3], |a, p| from_fn(|k| a[k].min(p[k])));
        let hi: W3 = p.iter().fold([f64::NEG_INFINITY; 3], |a, p| from_fn(|k| a[k].max(p[k])));
        let only = form.only.map(|b| b.map(|p| ways.map(|w| dot(p, w) / grain)));
        let [lo, hi] = only.unwrap_or([lo, hi]);
        let many = [0, 1].map(|k| (hi[k] - lo[k]).ceil().max(1.0) as usize);
        // As much is left over on one side as on the other.
        let start: [f64; 2] = from_fn(|k| 0.5 * (lo[k] + hi[k] - many[k] as f64));
        p.iter_mut().for_each(|p| *p = [p[0] - start[0], p[1] - start[1], p[2]]);
        Grid { ways, grain, many, corner: start.map(|c| (c + 0.5) * grain), p }
    }

    /// Those along the axes.
    pub fn all(form: &Form) -> [Grid; 3] {
        axes().map(|ways| Grid::of(form, ways, form.grain))
    }

    /// How many steps of the first or the second way a point is from where the squares begin.
    fn at(&self, p: W3, way: usize) -> f64 {
        (dot(p, self.ways[way]) - self.corner[way]) / self.grain + 0.5
    }

    /// Mark the lines through a box, or only about `some` each way, if the box is upright as
    /// seen along them. These are not quite as far from each other everywhere, or they might all
    /// go between the fins of something, or all through them.
    pub fn through(&self, [lo, hi]: [W3; 2], some: usize, marks: &mut Marks) {
        let [x, y]: [Range<usize>; 2] = from_fn(|k| {
            middles((self.at(lo, k) - BESIDE, self.at(hi, k) + BESIDE), self.many[k])
        });
        let few = |r: &Range<usize>, own: usize| {
            let (r, step) = (r.clone(), (r.len() / some).max(1));
            (0..r.len().div_ceil(step)).map(move |k| r.start + k * step + (k * 40_503 + own * 30_103) / 97 % step).filter(move |x| *x < r.end)
        };
        for y in few(&y, 0) {
            if x.len() / some < 2 {
                marks.lay(y, x.clone());
            } else {
                few(&x, y).for_each(|x| marks.lay(y, x..x + 1));
            }
        }
    }
}

pub struct Spans<'a> {
    pub grid: &'a Grid,
    laid: &'a Cells,
    /// Those of the first line, from its foot up, then those of the next.
    pub all: Vec<Span>,
    first: Vec<u32>,
    /// Pairs of solids that have matter in common.
    pub joined: Vec<[u32; 2]>,
}

/// The numbers of the lines below, at and above one.
#[derive(Default)]
pub struct Rows {
    at: Option<[usize; 2]>,
    first: [Option<usize>; 3],
}

impl Spans<'_> {
    /// Along these lines of a grid.
    pub fn of<'a>(form: &Form, grid: &'a Grid, laid: &'a Cells) -> Spans<'a> {
        let faces = if laid.count > 0 { &form.body.tri[..] } else { &[] };
        let lines = Lines::among(&grid.p, faces, 2, grid.many, laid.count, |x, y| laid.any(x, y), |y, x| laid.among(y, x));
        let grain = grid.grain;
        let mut spans = Spans { grid, laid, all: vec![], first: vec![0], joined: vec![] };
        let mut met = Met::default();
        for line in lines.each() {
            let begun = spans.all.len();
            // How many solids there are around, and where this began.
            let mut times = 0;
            let mut last = 0;
            for c in line {
                let solid = form.solid[c.of as usize];
                let far = c.far * grain;
                times += if c.out { -1 } else { 1 };
                match (times, c.out) {
                    (1, false) => match spans.all[begun..].last_mut() {
                        Some(below) if far - below.hi <= form.touch => {
                            met.add([last, solid]);
                            below.hi = f64::INFINITY;
                        }
                        _ => spans.all.push(Span { lo: far, hi: f64::INFINITY, from: c.of, to: c.of }),
                    },
                    _ => {
                        if solid != last {
                            met.add([last, solid]);
                        }
                        if let Some(s) = spans.all[begun..].last_mut().filter(|_| times == 0 && c.out) {
                            (s.hi, s.to) = (far, c.of);
                        }
                    }
                }
                last = solid;
            }
            // What never ends was no matter.
            while spans.all[begun..].last().is_some_and(|s| s.hi == f64::INFINITY) {
                spans.all.pop();
            }
            spans.first.push(spans.all.len() as u32);
        }
        spans.joined = met.all.into_iter().collect();
        spans
    }

    /// The numbers of the spans of the line at `x`, `y`.
    pub fn line(&self, at: [usize; 2]) -> std::ops::Range<usize> {
        self.laid.number(at).map_or(0..0, |k| self.first[k] as usize..self.first[k + 1] as usize)
    }

    /// Those of the line that is so many steps from there, if there is one.
    pub fn beside(&self, at: [usize; 2], step: [isize; 2]) -> std::ops::Range<usize> {
        match (at[0].checked_add_signed(step[0]), at[1].checked_add_signed(step[1])) {
            (Some(x), Some(y)) if x < self.grid.many[0] && y < self.grid.many[1] => self.line([x, y]),
            _ => 0..0,
        }
    }

    /// Those of all lines around one, by the steps `AROUND`. All of these are laid. `rows` is
    /// what was found out for the one before.
    pub fn around(&self, [x, y]: [usize; 2], rows: &mut Rows) -> [Range<usize>; 8] {
        let [wide, deep] = self.grid.many;
        rows.first = match rows.at {
            Some(at) if at == [x, y] => rows.first,
            // One after the other in a row have numbers one after the other.
            Some(at) if [at[0] + 1, at[1]] == [x, y] => rows.first.map(|k| k.map(|k| k + 1)),
            _ => [y.checked_sub(1), Some(y), Some(y + 1)].map(|y| y.filter(|y| *y < deep).and_then(|y| self.laid.number([x, y]))),
        };
        rows.at = Some([x, y]);
        AROUND.map(|[a, b]| {
            let within = x.checked_add_signed(a).is_some_and(|x| x < wide);
            rows.first[(b + 1) as usize].filter(|_| within).map_or(0..0, |k| {
                let k = k.wrapping_add_signed(a);
                self.first[k] as usize..self.first[k + 1] as usize
            })
        })
    }

    /// Where every span is: the line that it is on.
    pub fn places(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        self.first.windows(2).zip(self.laid.places()).flat_map(|(w, at)| (w[0]..w[1]).map(move |_| at))
    }

    /// The point of a line that is so high.
    pub fn point(&self, at: [usize; 2], high: f64) -> W3 {
        let Grid { corner, ways, grain, .. } = self.grid;
        let [x, y]: [f64; 2] = from_fn(|k| corner[k] + at[k] as f64 * grain);
        from_fn(|k| x * ways[0][k] + y * ways[1][k] + high * ways[2][k])
    }
}

/// Pairs of solids that have matter in common.
#[derive(Default)]
struct Met {
    all: BTreeSet<[u32; 2]>,
    /// Some that were met lately, each at a place of its own: mostly it is one of these again.
    lately: [Option<[u32; 2]>; 32],
}

impl Met {
    fn add(&mut self, two: [u32; 2]) {
        let lately = &mut self.lately[(5 * two[0] as usize + two[1] as usize) % 32];
        if *lately != Some(two) {
            *lately = Some(two);
            self.all.insert([two[0].min(two[1]), two[0].max(two[1])]);
        }
    }
}

/// The two ways across each axis, and that.
pub fn axes() -> [[W3; 3]; 3] {
    from_fn(|a| from_fn(|k| from_fn(|c| if c == (a + 1 + k) % 3 { 1.0 } else { 0.0 })))
}

/// Lines that lean more than this against a wall or a gap, as a cosine, go along it: one along
/// another axis sees it better.
pub const ALONG: f64 = 0.5;

/// Which way matter, or a gap, goes from a face to the one across it that looks the other
/// way, and by how much the line between them leans against that, as a cosine; and whether
/// the two are all but level with each other.
pub fn across(looks: [W3; 2], along: W3) -> (W3, f64, bool) {
    let way = crate::wide::unit(from_fn(|k| looks[1][k] - looks[0][k]));
    (way, dot(way, along).abs(), dot(looks[0], looks[1]) < -LEVEL)
}

/// The cosine of twelve degrees.
const LEVEL: f64 = 0.978;

/// So few lines are laid by one alone: to call others takes longer.
const FEW: usize = 20_000;

/// What `judge` finds along the lines of each axis that are laid.
pub fn laid<T: Send>(form: &Form, grids: &[Grid; 3], marks: [Marks; 3], judge: impl Fn(&Spans) -> T + Sync) -> [T; 3] {
    let cells = marks.map(Cells::from);
    let many: usize = cells.iter().map(|c| c.count).sum();
    let one = |k: usize| judge(&Spans::of(form, &grids[k], &cells[k]));
    if many < FEW { from_fn(one) } else { par::array(one) }
}
