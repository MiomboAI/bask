//! A form along lines that go through it side by side: where there is matter, and between
//! which of its faces. What solids share counts once, and what touches is one.

use super::form::Form;
use crate::lines::Lines;
use crate::wide::{dot, wide, W3};
use std::array::from_fn;

/// Matter from one face to another, by the numbers of the triangles.
#[derive(Copy, Clone, Debug)]
pub struct Span {
    pub lo: f64,
    pub hi: f64,
    pub from: u32,
    pub to: u32,
}

pub struct Spans {
    /// Two ways across the lines, and the one along them.
    pub ways: [W3; 3],
    pub grain: f64,
    pub many: [usize; 2],
    /// Those of the first line, from its foot up, then those of the next.
    pub all: Vec<Span>,
    first: Vec<u32>,
    /// Where the first line is.
    corner: [f64; 2],
    /// Pairs of solids that have matter in common.
    pub joined: Vec<[u32; 2]>,
}

impl Spans {
    pub fn of(form: &Form, ways: [W3; 3]) -> Spans {
        let grain = form.grain;
        let mut p: Vec<W3> = form.body.p.iter().map(|p| ways.map(|w| dot(wide(*p), w) / grain)).collect();
        let lo: W3 = p.iter().fold([f64::INFINITY; 3], |a, p| from_fn(|k| a[k].min(p[k])));
        let hi: W3 = p.iter().fold([f64::NEG_INFINITY; 3], |a, p| from_fn(|k| a[k].max(p[k])));
        let only = form.only.map(|b| b.map(|p| ways.map(|w| dot(p, w) / grain)));
        let [lo, hi] = only.unwrap_or([lo, hi]);
        let many = [0, 1].map(|k| (hi[k] - lo[k]).ceil().max(1.0) as usize);
        // As much is left over on one side as on the other.
        let start: [f64; 2] = from_fn(|k| 0.5 * (lo[k] + hi[k] - many[k] as f64));
        p.iter_mut().for_each(|p| *p = [p[0] - start[0], p[1] - start[1], p[2]]);
        let lines = Lines::of(&p, &form.body.tri, 2, many);
        let mut spans = Spans { ways, grain, many, all: vec![], first: vec![0], corner: start.map(|c| (c + 0.5) * grain), joined: vec![] };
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
                            spans.joined.push([last, solid]);
                            below.hi = f64::INFINITY;
                        }
                        _ => spans.all.push(Span { lo: far, hi: f64::INFINITY, from: c.of, to: c.of }),
                    },
                    _ => {
                        if solid != last {
                            spans.joined.push([last, solid]);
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
            if spans.joined.len() > 4096 {
                spans.tidy();
            }
            spans.first.push(spans.all.len() as u32);
        }
        spans.tidy();
        spans
    }

    fn tidy(&mut self) {
        self.joined.iter_mut().for_each(|j| j.sort_unstable());
        self.joined.sort_unstable();
        self.joined.dedup();
    }

    /// The numbers of the spans of the line at `x`, `y`.
    pub fn line(&self, [x, y]: [usize; 2]) -> std::ops::Range<usize> {
        let k = x + self.many[0] * y;
        self.first[k] as usize..self.first[k + 1] as usize
    }

    /// Those of the line that is so many steps from there, if there is one.
    pub fn beside(&self, at: [usize; 2], step: [isize; 2]) -> std::ops::Range<usize> {
        match (at[0].checked_add_signed(step[0]), at[1].checked_add_signed(step[1])) {
            (Some(x), Some(y)) if x < self.many[0] && y < self.many[1] => self.line([x, y]),
            _ => 0..0,
        }
    }

    /// Where every span is: the line that it is on.
    pub fn places(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        let wide = self.many[0];
        self.first.windows(2).enumerate().flat_map(move |(k, w)| (w[0]..w[1]).map(move |_| [k % wide, k / wide]))
    }

    /// The point of a line that is so high.
    pub fn point(&self, at: [usize; 2], high: f64) -> W3 {
        let [x, y]: [f64; 2] = from_fn(|k| self.corner[k] + at[k] as f64 * self.grain);
        from_fn(|k| x * self.ways[0][k] + y * self.ways[1][k] + high * self.ways[2][k])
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
