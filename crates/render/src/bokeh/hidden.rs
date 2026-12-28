//! Lamps behind leaves: how much of one every pixel of its disc can see.
//!
//! What stands before a lamp is looked for along lines from the pupil to it. Some
//! two hundred for a pixel say how much shows, but not so well that the next pixel
//! would come to the same, and the disc of a lamp behind needles was grainy. Yet what
//! two places next to each other see of it is almost the same, unless the edge of
//! something close to the lens runs between them. So all pixels are asked first, and
//! then each takes the mean of those around that found as much as it did, as far as
//! two hundred lines can tell.

use super::disc::Disc;
use super::spot::{Seen, Spot};
use super::When;
use crate::matter::{Between, Goal};
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::{par, Fx8, Mx8, V3x8, LANES, V3};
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
/// More than a picture has.
const MOST_COLUMNS: usize = 1 << 14;
/// How far around it a pixel looks for others that see as much of the lamp, and by how
/// much they may differ, in terms of what so many lines anywhere would be wrong by.
const AROUND: isize = 3;
const WRONG: f32 = 1.2;
/// Where nobody has asked.
const UNASKED: V3 = V3::splat(-1.0);

/// The share of a lamp's light that gets to each place of its disc.
pub(super) struct Hidden {
    first: usize,
    /// From which column on, for every row.
    rows: Vec<(usize, Vec<V3>)>,
}

impl Hidden {
    /// Those of lamps that something may stand before. Each has one disc, or some that
    /// have the rows in turns.
    pub fn all(lamps: &[&[Disc]], r: &Prepared, size: (usize, usize)) -> Vec<Option<Hidden>> {
        let is_open = |discs: &[Disc]| discs.iter().all(|d| d.open);
        let rows = |discs: &[Disc]| discs.iter().map(|d| d.rows.clone()).reduce(|a, b| a.start.min(b.start)..a.end.max(b.end)).unwrap_or(0..0);
        let of: Vec<Range<usize>> = lamps.iter().map(|d| if is_open(d) { 0..0 } else { rows(d) }).collect();
        let each: Vec<(usize, usize)> = of.iter().enumerate().flat_map(|(i, rows)| rows.clone().map(move |row| (i, row))).collect();
        let mut asked = par::map(each.len(), |k| {
            let (i, row) = each[k];
            lamps[i].iter().find(|d| d.has(row)).map_or((0, vec![]), |d| ask(d, r, row, size))
        })
        .into_iter();
        let asked: Vec<Hidden> = of.iter().map(|rows| Hidden { first: rows.start, rows: asked.by_ref().take(rows.len()).collect() }).collect();
        let mut evened = par::map(each.len(), |k| {
            let (i, row) = each[k];
            asked[i].evened(row)
        })
        .into_iter();
        of.iter().map(|rows| (!rows.is_empty()).then(|| Hidden { first: rows.start, rows: evened.by_ref().take(rows.len()).collect() })).collect()
    }

    /// What eight pixels of a row from column `x` on get.
    pub fn left(&self, row: usize, x: usize) -> V3x8 {
        V3x8::from_lanes(|l| self.at(row as isize, (x + l) as isize).filter(|v| v.y >= 0.0).unwrap_or(V3::ZERO))
    }

    fn at(&self, row: isize, x: isize) -> Option<V3> {
        let (from, line) = self.rows.get(usize::try_from(row - self.first as isize).ok()?)?;
        line.get(usize::try_from(x - *from as isize).ok()?).copied()
    }

    /// One row, each pixel with the mean of those around that found as much.
    fn evened(&self, row: usize) -> (usize, Vec<V3>) {
        let (from, line) = &self.rows[row - self.first];
        let even = |(k, own): (usize, &V3)| {
            if !(1e-4..0.999).contains(&own.y) {
                return *own;
            }
            let y = own.y + SLIVER * (1.0 - own.y);
            let lines = RAYS + MORE + if y < LITTLE { MOST } else { 0 };
            let wrong = WRONG * (y * (1.0 - y) / lines as f32).sqrt();
            let (mut sum, mut count) = (V3::ZERO, 0.0);
            for (i, j) in (-AROUND..=AROUND).flat_map(|j| (-AROUND..=AROUND).map(move |i| (i, j))).filter(|(i, j)| i * i + j * j <= AROUND * AROUND + 1) {
                if let Some(v) = self.at(row as isize + j, (from + k) as isize + i).filter(|v| (v.y - own.y).abs() <= wrong) {
                    (sum, count) = (sum + v, count + 1.0);
                }
            }
            sum / count
        };
        (*from, line.iter().enumerate().map(even).collect())
    }
}

/// What the pixels of one row get, from which column on.
fn ask(disc: &Disc, r: &Prepared, row: usize, size: (usize, usize)) -> (usize, Vec<V3>) {
    let (columns, mut machine, mut seen) = (disc.columns(row, size), Machine::default(), vec![]);
    let mut line = Vec::with_capacity(columns.len() + LANES);
    for x in columns.clone().step_by(LANES) {
        let lit = disc.look(&r.scene.camera, (row, x), size, &mut seen).max_comp().gt(Fx8::zero());
        let inside = Fx8::from_array(std::array::from_fn(|l| l as f32)).lt(Fx8::splat((size.0 - x) as f32));
        line.extend(unblocked(disc.all, r, &seen, (row, x), lit & inside, 2.0 / size.0 as f32, &mut machine));
    }
    (columns.start, line)
}

/// All lines to a thing at the instants `all` from pupil points that are, at number
/// `i` of them, in the ranges `points(i)` along both axes.
pub(super) fn lines(all: &[Spot], points: impl Fn(usize) -> [[f32; 2]; 2]) -> Lines {
    let ends = all.iter().enumerate().map(|(i, s)| s.ends(points(i)));
    let (from, to) = ends.reduce(|a, b| (a.0.union(&b.0), a.1.union(&b.1))).expect("an instant");
    Lines::new(from, to)
}

/// Is a thing in full view along lines that have only this in their way?
pub(super) fn is_free(s: &Spot, r: &Prepared, there: &Between) -> bool {
    there.is_nothing() && r.clouds.is_empty() && s.goal != Goal::Sun
}

/// The share of the thing's light that reaches the pupil points which it was `seen`
/// through at the instants `all`, for the pixels `lit` of eight in that `row` from that
/// `column` on.
/// Instants that a row shows together ask together: each for itself would often miss
/// what shows of a lamp behind a leaf.
fn unblocked(all: &[Spot], r: &Prepared, seen: &[Seen], (row, column): (usize, usize), lit: Mx8, pixel: f32, m: &mut Machine) -> [V3; LANES] {
    let (one, mut out) = (&all[0], [UNASKED; LANES]);
    let lanes: Vec<usize> = lit.each().collect();
    if lanes.is_empty() {
        return out;
    }
    let there = r.matter.between(&lines(all, |i| all[i].points(&seen[i], lit, pixel)), one.goal);
    if is_free(one, r, &there) {
        lanes.iter().for_each(|&l| out[l] = V3::ONE);
        return out;
    }
    let first = (row * MOST_COLUMNS + column) as u32;
    // To a speck every line is the same.
    if one.is_point() {
        let sights = lanes.iter().map(|&l| one.sight_to(&seen[0], l, combine(one.seed, first + l as u32), None, pixel)).collect();
        lanes.iter().zip(one.left(r, &there, sights, m)).for_each(|(&l, left)| out[l] = left);
        return out;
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
        return out;
    }
    // An edge that all lines of one pixel have missed is found by those next to
    // it. How much shows is told by lines to points that all pixels share. What
    // little shows of a lamp is still bright, and takes more of them.
    let (mut torn, mut asked) = (lanes, 0);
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
    out.map(|v| if v == UNASKED { v } else { v * ((1.0 - SLIVER / v.y.max(1e-6)) / (1.0 - SLIVER)).max(0.0) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Pixels that found about the same come to agree, and an edge stays as sharp as it was.
    #[test]
    fn neighbours_even_out_what_chance_made_of_them() {
        let (n, lines) = (64, (RAYS + MORE) as f32);
        let mut r = Rng::new(7);
        // It shows more and more of the lamp to the right, but nothing in the lowest rows.
        let truth = |row: usize, x: usize| if row >= 40 { 0.0 } else { 0.3 + 0.4 * x as f32 / n as f32 };
        let rows = (0..n).map(|row| {
            let one = |x: usize| {
                let y = truth(row, x);
                // Lines that are spread evenly are three times as good as any others.
                V3::splat(y + (y * (1.0 - y) / lines).sqrt() / 3.0 * r.gauss())
            };
            (0, (0..n).map(one).collect())
        });
        let asked = Hidden { first: 0, rows: rows.collect() };
        let wrong = |of: &dyn Fn(usize) -> Vec<V3>, rows: Range<usize>| {
            let all = rows.clone().flat_map(|row| of(row).into_iter().enumerate().map(move |(x, v)| (v.y - truth(row, x)).powi(2)));
            (all.sum::<f32>() / (rows.len() * n) as f32).sqrt()
        };
        let evened = |row: usize| asked.evened(row).1;
        let (before, after) = (wrong(&|row| asked.rows[row].1.clone(), 8..56), wrong(&evened, 8..56));
        assert!(after < 0.4 * before, "{after} of {before}");
        assert!(evened(39).iter().all(|v| v.y > 0.25) && evened(40).iter().all(|v| v.y == 0.0));
    }
}
