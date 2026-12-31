//! Lamps behind leaves: how much of one every pixel of its disc can see.
//!
//! What stands before a lamp is looked for along lines from the pupil to it. Some
//! two hundred for a pixel say how much shows, but not so well that the next pixel
//! would come to the same, and the disc of a lamp behind needles was grainy. Yet what
//! two places next to each other see of it is almost the same, unless the edge of
//! something close to where the lens is focused runs between them. So where nothing
//! stands there a few pixels are asked, and all in between get what lies between
//! theirs. Then each takes the mean of those around that found as much as it did, as
//! far as two hundred lines can tell.

use super::bent::Bend;
use super::disc::Disc;
use super::spot::{Seen, Spot};
use super::{When, OF_ROW};
use crate::matter::{Between, Goal};
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::{par, Fx8, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::Lines;
use std::collections::HashSet;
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
/// Less of a lamp than the first would be found by some pixels and not by others, so
/// it counts as nothing. From there on more and more of it does, all from the second.
const SLIVER: [f32; 2] = [0.003, 0.012];
/// Shares of light that differ by less are the same.
const ALIKE: f32 = 0.02;
/// More than a picture has.
const MOST_COLUMNS: usize = 1 << 14;
/// How far around it a pixel looks for others that see as much of the lamp, and by how
/// much they may differ, in terms of what so many lines anywhere would be wrong by.
const AROUND: usize = 3;
const WRONG: f32 = 1.2;
/// Side of the parts of a picture that are asked alike, pixels, and how far apart those
/// may be that are asked themselves, if every edge blurs over twice that to either side.
/// Where they are few they get more lines, and where only little of a lamp shows there
/// are not so few.
const BLOCK: usize = 16;
const APART: [usize; 4] = [16, 8, CAREFUL, 2];
const CAREFUL: usize = 4;
/// Holes may be some blocks wide. What is asked again on one side of them raises doubts
/// further in.
const ROUNDS: usize = 4;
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
        let blocks = |rows: &Range<usize>| rows.start / BLOCK..rows.end.div_ceil(BLOCK);
        let each: Vec<(usize, usize)> = of.iter().enumerate().flat_map(|(i, rows)| blocks(rows).map(move |k| (i, k * BLOCK))).collect();
        let mut asked = par::map(each.len(), |k| ask(lamps[each[k].0], r, each[k].1, size)).into_iter();
        let mut asked: Vec<Hidden> = of.iter().map(|rows| Hidden { first: blocks(rows).start * BLOCK, rows: asked.by_ref().take(blocks(rows).len()).flatten().collect() }).collect();
        let mut again = HashSet::new();
        for _ in 0..ROUNDS {
            let doubts = par::map(asked.len(), |i| asked[i].doubts()).into_iter().enumerate().flat_map(|(i, all)| all.into_iter().map(move |at| (i, at)));
            let doubts: Vec<(usize, (usize, usize))> = doubts.filter(|at| again.insert(*at)).collect();
            if doubts.is_empty() {
                break;
            }
            let found = par::map(doubts.len(), |k| block(lamps[doubts[k].0], r, doubts[k].1, size, true, &mut (Machine::default(), vec![])));
            doubts.iter().zip(found).for_each(|(&(i, at), found)| asked[i].put(at, &found));
        }
        let each: Vec<(usize, usize)> = of.iter().enumerate().flat_map(|(i, rows)| rows.clone().map(move |row| (i, row))).collect();
        let mut evened = par::map(each.len(), |k| {
            let (i, row) = each[k];
            asked[i].evened(row)
        })
        .into_iter();
        let mut all: Vec<Option<Hidden>> = of.iter().map(|rows| (!rows.is_empty()).then(|| Hidden { first: rows.start, rows: evened.by_ref().take(rows.len()).collect() })).collect();
        par::chunks_mut(&mut all, 1, |i, one| {
            if let (Some(hidden), Some(bend)) = (&mut one[0], Bend::of(&lamps[i][0].all[0], r, 2.0 / size.0 as f32)) {
                bend.light(&mut hidden.rows);
            }
        });
        all
    }

    /// What eight pixels of a row from column `x` on get.
    pub fn left(&self, row: usize, x: usize) -> V3x8 {
        V3x8::from_lanes(|l| self.at(row as isize, (x + l) as isize).filter(|v| v.y >= 0.0).unwrap_or(V3::ZERO))
    }

    fn at(&self, row: isize, x: isize) -> Option<V3> {
        let (from, line) = self.rows.get(usize::try_from(row - self.first as isize).ok()?)?;
        line.get(usize::try_from(x - *from as isize).ok()?).copied()
    }

    /// The blocks that have seen nothing beside one that has: where a lamp shows a little
    /// everywhere, the few lines of a block may all have missed it, and that would leave a
    /// hole in its disc.
    fn doubts(&self) -> Vec<(usize, usize)> {
        let most = |rows: &[(usize, Vec<V3>)]| -> (usize, Vec<f32>) {
            let of = |k: usize| rows.iter().flat_map(|(_, line)| &line[k * BLOCK..][..BLOCK]).fold(UNASKED.y, |most, v| most.max(v.y));
            (rows[0].0, (0..rows[0].1.len() / BLOCK).map(of).collect())
        };
        let most: Vec<(usize, Vec<f32>)> = self.rows.chunks(BLOCK).map(most).collect();
        let of = |j: usize, x: usize| most.get(j).and_then(|(from, all)| all.get(x.checked_sub(*from)? / BLOCK));
        let shows = |(j, x): (usize, usize)| of(j, x).is_some_and(|most| *most > SLIVER[0]);
        let beside = |j: usize, x: usize| [(j, x + BLOCK), (j + 1, x), (j, x.wrapping_sub(BLOCK)), (j.wrapping_sub(1), x)].into_iter().any(shows);
        let blocks = most.iter().enumerate().flat_map(|(j, (from, all))| all.iter().enumerate().map(move |(k, most)| (j, from + k * BLOCK, *most)));
        blocks.filter(|&(j, x, most)| most == 0.0 && beside(j, x)).map(|(j, x, _)| (self.first + j * BLOCK, x)).collect()
    }

    fn put(&mut self, (row, x): (usize, usize), found: &[V3]) {
        for ((from, line), found) in self.rows[row - self.first..].iter_mut().zip(found.chunks(BLOCK)) {
            line[x - *from..][..BLOCK].copy_from_slice(found);
        }
    }

    /// One row, each pixel with the mean of those around that found as much. Who asked
    /// along few lines and found nothing cannot tell that from very little.
    fn evened(&self, row: usize) -> (usize, Vec<V3>) {
        let (from, line) = &self.rows[row - self.first];
        let near = (row.max(self.first + AROUND) - AROUND..=row + AROUND).filter_map(|row| self.rows.get(row - self.first));
        if near.flat_map(|(_, line)| line).all(|v| v.y <= 0.0) {
            return (*from, line.clone());
        }
        let even = |(k, own): (usize, &V3)| {
            let y = own.y;
            if !(0.0..0.999).contains(&y) {
                return *own;
            }
            let lines = RAYS + MORE + if y < LITTLE { MOST } else { 0 };
            let wrong = WRONG * (y * (1.0 - y) / lines as f32).sqrt();
            let same = |v: &V3| (v.y - y).abs() <= wrong || (v.y.min(y) == 0.0 && v.y.max(y) <= ALIKE);
            let (mut sum, mut count) = (V3::ZERO, 0.0);
            let far = AROUND as isize;
            for (i, j) in (-far..=far).flat_map(|j| (-far..=far).map(move |i| (i, j))).filter(|(i, j)| i * i + j * j <= far * far + 1) {
                if let Some(v) = self.at(row as isize + j, (from + k) as isize + i).filter(|v| v.y >= 0.0 && same(v)) {
                    (sum, count) = (sum + v, count + 1.0);
                }
            }
            let mean = sum / count;
            mean * ((mean.y - SLIVER[0]) / (SLIVER[1] - SLIVER[0])).clamp(0.0, 1.0)
        };
        (*from, line.iter().enumerate().map(even).collect())
    }
}

/// What the pixels of some rows from `first` on get, from which column on.
fn ask(discs: &[Disc], r: &Prepared, first: usize, size: (usize, usize)) -> Vec<(usize, Vec<V3>)> {
    let of = |row: usize| discs.iter().find(|d| d.turn().is_none_or(|turn| row % OF_ROW == turn));
    let rows = first..(first + BLOCK).min(size.1);
    let some = rows.clone().filter_map(|row| Some(of(row)?.columns(row, size))).filter(|c| !c.is_empty());
    let Some(columns) = some.reduce(|a, b| a.start.min(b.start)..a.end.max(b.end)) else {
        return rows.map(|_| (0, vec![])).collect();
    };
    let columns = columns.start / BLOCK * BLOCK..columns.end.next_multiple_of(BLOCK);
    let mut out: Vec<(usize, Vec<V3>)> = rows.map(|_| (columns.start, Vec::with_capacity(columns.len()))).collect();
    let mut work = (Machine::default(), vec![]);
    for x in columns.step_by(BLOCK) {
        let found = block(discs, r, (first, x), size, false, &mut work);
        out.iter_mut().zip(found.chunks(BLOCK)).for_each(|((_, line), found)| line.extend_from_slice(found));
    }
    out
}

/// What the pixels of a block get, row by row, whose first is this one. If they have to be
/// `sure`, a few lines that all say the same are not enough, and a block of which so many
/// pixels are asked that there is no doubt gets nothing.
fn block(discs: &[Disc], r: &Prepared, (first, x): (usize, usize), size: (usize, usize), sure: bool, (machine, seen): &mut (Machine, Vec<Seen>)) -> Vec<V3> {
    let of = |row: usize| discs.iter().find(|d| d.turn().is_none_or(|turn| row % OF_ROW == turn));
    let (rows, pixel) = (first..(first + BLOCK).min(size.1), 2.0 / size.0 as f32);
    let apart = of(first).map_or(1, |d| apart(d, r, (first, x), size, seen));
    if sure && apart <= CAREFUL {
        return vec![];
    }
    // A lamp that only some of the rows show has none.
    let mut corners = |apart: usize| {
        let (many, mut all) = (BLOCK / apart + 1, vec![]);
        let mut line = |k: usize, sure: bool| {
            let (row, mut out) = (first + k * apart, vec![]);
            let disc = of(row)?;
            for k in (0..many).step_by(LANES) {
                let (x, n) = (x + k * apart, (many - k).min(LANES));
                disc.look(&r.scene.camera, (row, x), apart, size, seen);
                out.extend_from_slice(&unblocked(disc.all, r, seen, (row, x, apart), Mx8::first(n), sure, pixel, machine)[..n]);
            }
            Some(out)
        };
        for k in 0..many {
            all.push(line(k, sure)?);
        }
        // A row that has seen nothing beside one that has may only have missed it.
        let blind: Vec<bool> = all.iter().map(|row| row.iter().all(|v| v.y <= 0.0)).collect();
        for k in (0..many).filter(|&k| !sure && blind[k] && !(blind[k.saturating_sub(1)] && blind[(k + 1).min(many - 1)])) {
            all[k] = line(k, true)?;
        }
        Some(Corners { apart, all: all.concat() })
    };
    let mut squares = if apart > 1 { corners(apart) } else { None };
    if apart > CAREFUL && squares.as_ref().is_some_and(Corners::have_the_last_of_it) {
        squares = corners(CAREFUL);
    }
    if let Some(squares) = squares {
        return (0..rows.len() * BLOCK).map(|k| squares.at(k % BLOCK, k / BLOCK)).collect();
    }
    let mut out = Vec::with_capacity(rows.len() * BLOCK);
    for (row, x) in rows.flat_map(|row| [(row, x), (row, x + LANES)]) {
        let Some(disc) = of(row) else {
            out.extend([UNASKED; LANES]);
            continue;
        };
        let lit = disc.look(&r.scene.camera, (row, x), 1, size, seen).max_comp().gt(Fx8::zero());
        let inside = Fx8::from_array(std::array::from_fn(|l| l as f32)).lt(Fx8::splat(size.0.saturating_sub(x) as f32));
        out.extend(unblocked(disc.all, r, seen, (row, x, 1), lit & inside, false, pixel, machine));
    }
    out
}

/// What the corners of squares get that are so many pixels `apart`, over a whole block
/// and those along its far sides too.
struct Corners {
    apart: usize,
    all: Vec<V3>,
}

impl Corners {
    /// What a pixel in between gets.
    fn at(&self, dx: usize, dy: usize) -> V3 {
        let many = BLOCK / self.apart + 1;
        let over = |d: usize| (d % self.apart) as f32 / self.apart as f32;
        let along = |row: usize| {
            let k = row * many + dx / self.apart;
            self.all[k].mix(self.all[k + 1], over(dx))
        };
        along(dy / self.apart).mix(along(dy / self.apart + 1), over(dy))
    }

    /// Does a lamp go out of sight here? If it is a bright one that shows.
    fn have_the_last_of_it(&self) -> bool {
        self.all.iter().any(|v| v.y < LITTLE) && self.all.iter().any(|v| v.y > LITTLE / 4.0)
    }
}

/// How many pixels of a block apart it is enough to ask: what hides a lamp near to it
/// takes away from its light slowly from pixel to pixel, but edges that are almost in
/// focus are sharp.
fn apart(disc: &Disc, r: &Prepared, (row, column): (usize, usize), size: (usize, usize), seen: &mut Vec<Seen>) -> usize {
    let (one, pixel) = (&disc.all[0], 2.0 / size.0 as f32);
    if one.goal == Goal::Sun || one.is_point() {
        return 1;
    }
    let mut points = vec![[[f32::INFINITY, f32::NEG_INFINITY]; 2]; disc.all.len()];
    for row in [row, row + BLOCK] {
        disc.look(&r.scene.camera, (row, column), BLOCK, size, seen);
        for (all, (s, c)) in points.iter_mut().zip(disc.all.iter().zip(seen.iter())) {
            let some = s.points(c, Mx8::first(2), pixel);
            all.iter_mut().zip(some).for_each(|(a, b)| *a = [a[0].min(b[0]), a[1].max(b[1])]);
        }
    }
    let is_smooth = |&apart: &usize| {
        let sharp = |(s, points): (&Spot, &[[f32; 2]; 2])| s.sharp(2.0 * apart as f32, pixel).map(|way| way.map(|at| s.section(*points, at)));
        let there = disc.all.iter().zip(&points).filter_map(sharp).reduce(|a, b| [a[0].union(&b[0]), a[1].union(&b[1])]);
        there.is_none_or(|[from, to]| r.matter.between(&Lines::new(from, to), one.goal).is_nothing())
    };
    APART.into_iter().find(is_smooth).unwrap_or(1)
}

/// All lines to a thing at the instants `all` from pupil points that are, at number
/// `i` of them, in the ranges `points(i)` along both axes.
pub(super) fn lines(all: &[Spot], points: impl Fn(usize) -> [[f32; 2]; 2]) -> Lines {
    let ends = all.iter().enumerate().map(|(i, s)| (s.section(points(i), 0.0), s.section(points(i), 1.0)));
    let (from, to) = ends.reduce(|a, b| (a.0.union(&b.0), a.1.union(&b.1))).expect("an instant");
    Lines::new(from, to)
}

/// Is a thing in full view along lines that have only this in their way?
pub(super) fn is_free(s: &Spot, r: &Prepared, there: &Between) -> bool {
    there.is_nothing() && r.clouds.is_empty() && s.goal != Goal::Sun
}

/// The share of the thing's light that reaches the pupil points which it was `seen`
/// through at the instants `all`, for the pixels `lit` of eight in that `row` from that
/// `column` on, so many `apart`.
/// Instants that a row shows together ask together: each for itself would often miss
/// what shows of a lamp behind a leaf. If they have to be `sure`, a few lines that all
/// say the same are not enough.
#[allow(clippy::too_many_arguments)]
fn unblocked(all: &[Spot], r: &Prepared, seen: &[Seen], (row, column, apart): (usize, usize, usize), lit: Mx8, sure: bool, pixel: f32, m: &mut Machine) -> [V3; LANES] {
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
    let number = |l: usize| (row * MOST_COLUMNS + column + l * apart) as u32;
    // To a speck every line is the same.
    if one.is_point() {
        let sights = lanes.iter().map(|&l| one.sight_to(&seen[0], l, combine(one.seed, number(l)), None, pixel)).collect();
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
            let pixel_seed = combine(one.seed, number(l));
            numbers.clone().map(move |i| all[i % all.len()].sight_to(&seen[i % all.len()], l, pixel_seed, Some(i as u32), pixel))
        });
        (each, one.left(r, &there, sights.collect(), m))
    };
    let (each, told) = ask(RAYS, &lanes);
    let of = |f: fn(f32, f32) -> f32| told.iter().map(|v| v.y).reduce(f).unwrap_or(0.0);
    if !sure && of(f32::max) - of(f32::min) <= ALIKE {
        for (&l, told) in lanes.iter().zip(told.chunks(each)) {
            out[l] = told.iter().fold(V3::ZERO, |a, v| a + *v) / each as f32;
        }
        return out;
    }
    // An edge that all lines of one pixel have missed is found by those next to
    // it. How much shows is told by lines to points that all pixels share. What
    // little shows of a lamp is still bright, and takes more of them.
    let (mut torn, mut asked) = (lanes, 0);
    let finer = (apart / CAREFUL).max(1);
    for many in [MORE * finer, MOST * finer] {
        let (more, told) = ask(many, &torn);
        for (&l, told) in torn.iter().zip(told.chunks(more)) {
            out[l] = told.iter().fold(out[l] * asked as f32, |a, v| a + *v) / (asked + more) as f32;
        }
        asked += more;
        // Next to one that sees a little, one that has seen nothing may only have missed it.
        let little = out.map(|v| (1e-4..LITTLE).contains(&v.y));
        let beside = |l: usize| little[l.saturating_sub(1)] || little[(l + 1).min(LANES - 1)];
        torn.retain(|&l| little[l] || (out[l].y < 1e-4 && beside(l)));
        if torn.is_empty() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Pixels between those that are asked get what lies between theirs.
    #[test]
    fn what_changes_evenly_is_found_between_corners() {
        let truth = |x: usize, y: usize| V3::new(0.01 * x as f32, 0.02 * y as f32, 0.1 + 0.001 * (x + y) as f32);
        for apart in APART {
            let corner = |k: usize| truth(k % (BLOCK / apart + 1) * apart, k / (BLOCK / apart + 1) * apart);
            let squares = Corners { apart, all: (0..(BLOCK / apart + 1).pow(2)).map(corner).collect() };
            let wrong = (0..BLOCK * BLOCK).map(|k| (squares.at(k % BLOCK, k / BLOCK) - truth(k % BLOCK, k / BLOCK)).len());
            assert!(wrong.fold(0.0, f32::max) < 1e-5, "{apart}");
        }
    }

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
