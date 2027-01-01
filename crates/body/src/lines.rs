//! Lines through a closed surface, side by side along one axis: where each goes in
//! and out of it.

use crate::wide::W3;
use std::ops::Range;

/// Where a row leaves a triangle is worked out only if so many lines may meet it.
const FEW: usize = 4;
/// A side that is as level as this does not say where a row leaves it.
const LEVEL: f64 = 1e-3;
/// Less than this may be rounding.
const ROUNDED: f64 = 1e-6;

/// Where a line goes through a triangle: how far along, whether it comes out of
/// the solid there, and the number of the triangle.
#[derive(Copy, Clone)]
pub struct Crossing {
    pub far: f64,
    pub out: bool,
    pub of: u32,
}

/// All of them, in the order in which each line comes to them. The lines go through
/// the middles of squares, one long, that begin at 0.
pub struct Lines {
    all: Vec<Crossing>,
    /// Where in `all` those of each line begin.
    from: Vec<usize>,
}

impl Lines {
    /// Those along one axis, `wide` of them side by side along the next and `deep`
    /// along the last. The triangles go by the numbers of their corners in `p`.
    pub fn of(p: &[W3], tri: &[[u32; 3]], along: usize, [wide, deep]: [usize; 2]) -> Lines {
        Lines::among(p, tri, along, [wide, deep], wide * deep, |_, _| true, |y, x| x.map(move |x| (x, x + wide * y)))
    }

    /// Only `count` of them: `any` says whether there may be some in these columns and rows, and
    /// `laid` which of a part of a row there are, and their numbers.
    pub fn among<I: Iterator<Item = (usize, usize)>>(
        p: &[W3],
        tri: &[[u32; 3]],
        along: usize,
        [wide, deep]: [usize; 2],
        count: usize,
        any: impl Fn(&Range<usize>, &Range<usize>) -> bool,
        laid: impl Fn(usize, Range<usize>) -> I,
    ) -> Lines {
        let [u, v] = [(along + 1) % 3, (along + 2) % 3];
        let mut found: Vec<(usize, Crossing)> = vec![];
        let mut from = vec![0; count + 1];
        for (of, t) in (0..).zip(tri) {
            let [a, b, c] = t.map(|i| p[i as usize]).map(|p| [p[u], p[v], p[along]]);
            let reach = |k: usize| (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
            let (all, rows) = (middles(reach(0), wide), middles(reach(1), deep));
            if all.is_empty() || rows.is_empty() || !any(&all, &rows) {
                continue;
            }
            for y in rows {
                if laid(y, all.clone()).next().is_none() {
                    continue;
                }
                let row = y as f64 + 0.5;
                let part = if all.len() > FEW { middles(within([a, b, c], row, reach(0)), wide) } else { all.clone() };
                for (x, line) in laid(y, part) {
                    let p = [x as f64 + 0.5, row];
                    let (k, out) = left_of(&a, &b, p);
                    let (i, left) = left_of(&b, &c, p);
                    if left != out {
                        continue;
                    }
                    let (j, left) = left_of(&c, &a, p);
                    if left != out {
                        continue;
                    }
                    let far = if i + j + k == 0.0 { a[2] } else { (i * a[2] + j * b[2] + k * c[2]) / (i + j + k) };
                    found.push((line, Crossing { far, out, of }));
                    from[line + 1] += 1;
                }
            }
        }
        (0..count).for_each(|k| from[k + 1] += from[k]);
        let mut all = vec![Crossing { far: 0.0, out: false, of: 0 }; found.len()];
        let mut to = from.clone();
        for (line, c) in found {
            all[to[line]] = c;
            to[line] += 1;
        }
        from.windows(2).for_each(|w| all[w[0]..w[1]].sort_by(|a, b| a.far.total_cmp(&b.far)));
        Lines { all, from }
    }

    /// What each line meets, one row after the other.
    pub fn each(&self) -> impl Iterator<Item = &[Crossing]> {
        self.from.windows(2).map(|w| &self.all[w[0]..w[1]])
    }
}

/// Those of `most` squares whose middles are from `lo` to `hi`.
pub(crate) fn middles((lo, hi): (f64, f64), most: usize) -> Range<usize> {
    let (lo, hi) = (lo - 0.5, hi - 0.5);
    // The first is rounded up and the last down.
    let first = lo as usize + usize::from(lo > (lo as usize) as f64);
    first..if hi < 0.0 { 0 } else { most.min(hi as usize + 1) }
}

/// From where to where a row is within a triangle that reaches from `lo` to `hi`.
pub(crate) fn within([a, b, c]: [W3; 3], row: f64, (mut lo, mut hi): (f64, f64)) -> (f64, f64) {
    let left = turn(&a, &b, [c[0], c[1]]) > 0.0;
    for (a, b) in [(a, b), (b, c), (c, a)].into_iter().filter(|(a, b)| (b[1] - a[1]).abs() > LEVEL) {
        let x = a[0] + (row - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
        if (b[1] > a[1]) == left {
            hi = hi.min(x + ROUNDED);
        } else {
            lo = lo.max(x - ROUNDED);
        }
    }
    (lo, hi)
}

/// Twice the area between `p` and the line from `a` to `b`, and which side of it
/// that is on. Of a side that two triangles share each gets the opposite of the
/// other's answer, so no line slips through between them.
fn left_of(a: &W3, b: &W3, p: [f64; 2]) -> (f64, bool) {
    let area = turn(a, b, p);
    // Close to it rounding decides, and has to do so alike for both.
    let left = if area.abs() > ROUNDED { area > 0.0 } else if (a[0], a[1], a[2]) < (b[0], b[1], b[2]) { area >= 0.0 } else { turn(b, a, p) < 0.0 };
    (area, left)
}

/// Twice the area between `p` and the line from `a` to `b`, seen from above.
fn turn(a: &W3, b: &W3, p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_geo::shapes;

    /// Splinters at a slant, wide faces, and corners in the middle of squares.
    #[test]
    fn every_line_comes_out_of_a_solid_as_often_as_it_goes_in() {
        let star: Vec<(f32, f32)> = (0..60).map(|k| (k as f32 * std::f32::consts::TAU / 60.0).sin_cos()).zip([6.0f32, 3.5].into_iter().cycle()).map(|((s, c), r)| (r * c, r * s)).collect();
        let m = shapes::extrude(&star, &[], 2.0, 0.0);
        for lean in [0.0, 0.236] {
            let p: Vec<W3> = m.p.iter().map(|p| [p.x as f64 + lean * p.z as f64 + 10.5, p.z as f64 - lean * p.x as f64 + 10.5, p.y as f64].map(|c| 4.0 * c)).collect();
            let lines = Lines::of(&p, &m.tri, 2, [84, 84]);
            let mut long = 0.0;
            for line in lines.each() {
                let steps: Vec<i32> = line.iter().map(|c| if c.out { 1 } else { -1 }).collect();
                assert_eq!(steps.iter().sum::<i32>(), 0, "{steps:?}");
                long += line.iter().zip(&steps).map(|(c, s)| c.far * *s as f64).sum::<f64>();
            }
            // As many times 8 as squares are within the star, which is as large as it is.
            let area = 30.0 * 6.0 * 3.5 * (std::f64::consts::TAU / 60.0).sin() * 16.0 * (1.0 + lean * lean);
            assert!((long.abs() / 8.0 / area - 1.0).abs() < 3e-2, "{long} {area}");
        }
    }
}
