//! Faces that are neither flat nor round about an axis, but smooth all over: a thread, a
//! bent wire, the skin of a fruit. Their places lie in a grid, and there is one face
//! through all of them.

use super::grid::{Grid, Steps, UNEVEN};
use super::smooth::{Held, Smooth, AWAY};
use super::surface::{about, Round};
use crate::wide::{cross, dot, far, sub, unit, W3};
use em_base::par;
use std::array::from_fn;
use std::iter::repeat_n;
use std::ops::Range;

/// A grid has so many steps at least: fewer are not worth it.
const LEAST: usize = 12;
/// And so many all around, or a smooth line does not go through them as it was meant.
const AROUND: usize = 5;
/// So many steps to each side tell whether something is flat or round there, or only one
/// where that is all there is of it.
const BESIDE: usize = 2;
/// It is looked for at so many steps at least and at most, one for so many that there are.
const SOME: usize = 6;
const LOOKS: usize = 48;
const EACH: usize = 16;
/// What was meant to be flat or round is so much nearer to that than anything has to be,
/// and does not go on little by little if so much more is let go.
const MEANT: f64 = 1.0 / 3.0;
const MORE: f64 = 16.0;
/// So many places are enough to tell an axis by.
const TOLD: usize = 100;
/// So many steps beyond its ends are enough to see whether a line swings.
const NEARBY: usize = 4;
/// The cosine of the angle between where it looks at a place and where the mesh does.
const ALIKE: f64 = 0.9;
/// Of so many places along a smooth line one tells it, or more where that is not enough.
const EVERY: usize = 16;

/// A flat face with its edges takes as much as so many poles do.
const PLANE: usize = 16;

/// A smooth face with four sides, or three if the uppermost is only a corner.
#[derive(Debug, PartialEq)]
pub struct Net {
    /// The points that pull it into its shape: rows of them as those of a smooth line are.
    /// Seen from outside the rows follow each other to the right, and each of them goes up.
    pub poles: Vec<Vec<W3>>,
    /// Where the rows are, and where the places in each of them, each as often as it counts.
    pub knots: [Vec<f64>; 2],
    /// One after the other against the clock: below, on the right, above and on the left.
    pub sides: Vec<Smooth>,
}

/// A net and what of a mesh it stands for: triangles, and the sides of these that lie along
/// each of its own.
pub struct Found {
    pub net: Net,
    pub tri: Vec<u32>,
    pub sides: Vec<Vec<u32>>,
}

impl Net {
    /// The one of these `columns` of poles between two of the `rings` through places that
    /// they pull into their shape.
    fn of(columns: &[Smooth], below: &Smooth, above: &Smooth) -> Net {
        let poles = Smooth::all_poles(columns);
        Net {
            knots: [below.marks(poles.len() == 2), columns[0].marks(poles[0].len() == 2)],
            poles,
            sides: vec![below.clone(), columns[columns.len() - 1].clone(), above.back(), columns[0].back()],
        }
    }

    /// The one between sides of one step each, of which there are four or three
    /// [Coons 1967].
    pub fn between(mut sides: Vec<Smooth>) -> Net {
        // Straight ones go up, as far as that can be had: it takes fewer points then.
        let n = sides.len();
        let straight = |sides: &[Smooth]| sides[1].is_straight() && sides[n - 1].is_straight();
        if let Some(first) = (0..n).find(|k| [k + 1, k + n - 1].iter().all(|o| sides[o % n].is_straight())) {
            sides.rotate_left(first);
        }
        let below = sides[0].four();
        let right = sides[1].four();
        let left = sides[n - 1].back().four();
        let above = if n == 4 { sides[2].back().four() } else { [right[3]; 4] };
        let part = |k: usize| k as f64 / 3.0;
        let mix = |a: W3, b: W3, t: f64| -> W3 { from_fn(|k| (1.0 - t) * a[k] + t * b[k]) };
        let pole = |i: usize, j: usize| {
            let (up, across) = (mix(below[i], above[i], part(j)), mix(left[j], right[j], part(i)));
            let flat = mix(mix(below[0], below[3], part(i)), mix(above[0], above[3], part(i)), part(j));
            from_fn(|k| up[k] + across[k] - flat[k])
        };
        let some = |straight: bool| if straight { &[0, 3][..] } else { &[0, 1, 2, 3] };
        let (across, up) = (some(sides[0].is_straight() && (n == 3 || sides[2].is_straight())), some(straight(&sides)));
        let knots = |some: &[usize]| [0.0, 1.0].iter().flat_map(|&at| repeat_n(at, some.len())).collect();
        Net { poles: across.iter().map(|&i| up.iter().map(|&j| pole(i, j)).collect()).collect(), knots: [knots(across), knots(up)], sides }
    }
}

/// All parts of the grids in a skin that are smooth, and nothing simpler.
pub fn fields<'a>(steps: &'a Steps) -> Vec<Field<'a>> {
    let grids = steps.grids(LEAST);
    let parts = |k: usize| Field::of(steps, &grids[k]).parts().into_iter().map(|f| (f.has_walls(), f)).collect::<Vec<_>>();
    let (walls, mut all): (Vec<_>, Vec<_>) = par::map(grids.len(), parts).into_iter().flatten().partition(|f| f.0);
    if !walls.is_empty() {
        let mut others = vec![true; steps.skin.tri.len()];
        walls.iter().flat_map(|f| f.1.tri()).for_each(|t| others[t as usize] = false);
        let planes = steps.skin.planes(&others);
        all.extend(walls.into_iter().filter(|f| f.1.is_worth(&planes)));
    }
    all.into_iter().map(|f| f.1).collect()
}

/// The nets through all of them.
pub fn nets(fields: &[Field]) -> Vec<Found> {
    par::map(fields.len(), |k| fields[k].nets()).into_iter().flatten().collect()
}

/// A grid, or a part of one.
#[derive(Clone)]
pub struct Field<'a> {
    steps: &'a Steps<'a>,
    /// Rows of steps, each by its side on the right.
    cells: Vec<Vec<u32>>,
    /// How long they are along the rows, and from row to row.
    long: [Vec<f64>; 2],
    around: [bool; 2],
    /// Where its sides are held, one after the other against the clock: below, on the right,
    /// above and on the left. It is known once those beside it have been asked.
    pub held: [Held; 4],
}

impl<'a> Field<'a> {
    fn of(steps: &'a Steps, grid: &Grid) -> Field<'a> {
        Field {
            steps,
            cells: grid.rows.clone(),
            long: [grid.rows[0].iter().map(|&s| steps.long[steps.turn(s) as usize]).collect(), grid.rows.iter().map(|r| steps.long[r[0] as usize]).collect()],
            around: grid.around,
            held: Default::default(),
        }
    }

    /// How many rows it has, and how many steps in each.
    fn size(&self) -> [usize; 2] {
        [self.cells.len(), self.cells[0].len()]
    }

    /// A side that begins at the corner where a row and a column do, or the last ones end.
    fn corner(&self, i: usize, j: usize) -> u32 {
        let [m, n] = self.size();
        let s = self.cells[i.min(m - 1)][j.min(n - 1)];
        match (i == m, j == n) {
            (false, false) => self.steps.turn(self.steps.opposite(s)),
            (false, true) => s,
            (true, true) => self.steps.turn(s),
            (true, false) => self.steps.opposite(s),
        }
    }

    fn at(&self, i: usize, j: usize) -> W3 {
        self.steps.skin.at(self.corner(i, j))
    }

    /// The part with these rows and columns.
    fn part(&self, rows: Range<usize>, columns: Range<usize>) -> Field<'a> {
        let [m, n] = self.size();
        Field {
            steps: self.steps,
            cells: self.cells[rows.clone()].iter().map(|r| r[columns.clone()].to_vec()).collect(),
            long: [self.long[0][columns.clone()].to_vec(), self.long[1][rows.clone()].to_vec()],
            around: [self.around[0] && columns.len() == n, self.around[1] && rows.len() == m],
            held: Default::default(),
        }
    }

    /// Do nearly all of its steps lie in one plane with that before them, or below?
    fn has_walls(&self) -> bool {
        let ([m, n], near) = (self.size(), self.steps.skin.near);
        let corners = |i: usize, j: usize| [(i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j)].map(|(i, j)| self.at(i, j));
        let on = |[a, b, c, d]: [W3; 4], others: [W3; 2]| {
            let up = unit(cross(sub(c, a), sub(d, b)));
            others.iter().chain([&b, &d]).all(|p| dot(sub(*p, a), up).abs() <= near)
        };
        let goes_on = |&(i, j): &(usize, usize)| {
            let own = corners(i, j);
            j > 0 && on(own, [self.at(i, j - 1), self.at(i + 1, j - 1)]) || i > 0 && on(own, [self.at(i - 1, j), self.at(i - 1, j + 1)])
        };
        let ends = (0..m).flat_map(|i| (0..n).map(move |j| (i, j))).filter(|c| !goes_on(c)).count();
        PLANE * ends < 2 * m * n
    }

    /// Does it take less than flat faces do for the same? `planes` has which of them each
    /// triangle is in.
    fn is_worth(&self, planes: &[u32]) -> bool {
        let mut all: Vec<u32> = self.tri().map(|t| planes[t as usize]).collect();
        all.sort_unstable();
        all.dedup();
        let poles = || {
            let mut alone = self.clone();
            self.sides().iter().filter(|side| !side.3).for_each(|side| alone.held[side.0] = self.steps.ends(&side.1));
            alone.nets().iter().map(|f| f.net.poles.len() * f.net.poles[0].len()).sum::<usize>()
        };
        let [m, n] = self.size();
        m * n <= PLANE * all.len() || poles() <= PLANE * all.len()
    }

    /// All of its triangles.
    pub fn tri(&self) -> impl Iterator<Item = u32> + '_ {
        self.cells.iter().flatten().flat_map(|&s| self.steps.both(s))
    }

    /// The sides of triangles below these rows and columns, on their right, above and on their
    /// left, one after the other against the clock.
    fn edges(&self, rows: Range<usize>, columns: Range<usize>) -> [Vec<u32>; 4] {
        let steps = self.steps;
        let row = |i: usize| self.cells[i][columns.clone()].iter();
        let column = |j: usize| self.cells[rows.clone()].iter().map(move |r| r[j]);
        [
            row(rows.start).map(|&s| steps.turn(steps.opposite(s))).collect(),
            column(columns.end - 1).collect(),
            row(rows.end - 1).rev().map(|&s| steps.turn(s)).collect(),
            column(columns.start).rev().map(|s| steps.opposite(s)).collect(),
        ]
    }

    /// Those of its four sides that it has, by which they are, with how long the steps along
    /// them are and whether they go around.
    pub fn sides(&self) -> Vec<(usize, Vec<u32>, Vec<f64>, bool)> {
        let [m, n] = self.size();
        let long = |k: usize| if k < 2 { self.long[k].clone() } else { self.long[k % 2].iter().rev().copied().collect() };
        self.edges(0..m, 0..n).into_iter().enumerate().filter(|(k, _)| !self.around[1 - k % 2]).map(|(k, all)| (k, all, long(k), self.around[k % 2])).collect()
    }

    /// The same if it begins at this row and this column, as it may where it goes around.
    fn from(&self, row: usize, column: usize) -> Field<'a> {
        let mut f = self.clone();
        f.cells.rotate_left(row);
        f.long[1].rotate_left(row);
        f.cells.iter_mut().for_each(|r| r.rotate_left(column));
        f.long[0].rotate_left(column);
        f
    }

    /// Those parts of it that are one smooth face each, and nothing simpler.
    fn parts(self) -> Vec<Field<'a>> {
        let [m, n] = self.size();
        if m * n < LEAST || self.around[0] && n < AROUND || self.around[1] && m < AROUND {
            return vec![];
        }
        // Where steps are much longer than those before them, it is cut.
        for (k, along) in [n, m].into_iter().enumerate() {
            let long = &self.long[k];
            let first = !self.around[k] as usize;
            let cut = (first..along).find(|&i| {
                let (a, b) = (long[(i + along - 1) % along], long[i]);
                a.max(b) > UNEVEN * a.min(b)
            });
            let Some(at) = cut else { continue };
            let two = match (k, self.around[k]) {
                (0, true) => vec![Field { around: [false, self.around[1]], ..self.from(0, at) }],
                (_, true) => vec![Field { around: [self.around[0], false], ..self.from(at, 0) }],
                (0, _) => vec![self.part(0..m, 0..at), self.part(0..m, at..n)],
                _ => vec![self.part(0..at, 0..n), self.part(at..m, 0..n)],
            };
            return two.into_iter().flat_map(Field::parts).collect();
        }
        let mut told = self.told();
        self.crumbs(&mut told);
        self.strays(&mut told);
        let count = |r: &Vec<bool>| r.iter().filter(|t| **t).count();
        if told.iter().all(|r| count(r) == 0) {
            return vec![self];
        }
        // It begins where most is taken, if it goes around.
        let row = if self.around[1] { (0..m).max_by_key(|&i| (count(&told[i]), m - i)).unwrap_or(0) } else { 0 };
        let taken = |j: usize| told.iter().filter(|r| r[j]).count();
        let column = if self.around[0] && told.iter().any(|r| (1..n).contains(&count(r))) { (0..n).max_by_key(|&j| (taken(j), n - j)).unwrap_or(0) } else { 0 };
        let free = |i: usize, j: usize| !told[(i + row) % m][(j + column) % n];
        let field = self.from(row, column);
        rectangles(m, n, free).into_iter().flat_map(|(rows, columns)| field.part(rows, columns).parts()).collect()
    }

    /// Which of its steps are on something that is flat or round, and meant to be.
    fn told(&self) -> Vec<Vec<bool>> {
        let ([m, n], skin) = (self.size(), self.steps.skin);
        let corners: Vec<Vec<(W3, W3)>> = (0..=m).map(|i| (0..=n).map(|j| self.corner(i, j)).map(|s| (skin.at(s), skin.up(s))).collect()).collect();
        let corner = |i: usize, j: usize| corners[i][j];
        let mut told = vec![vec![false; n]; m];
        // What was turned about an axis has each of its rows, or of its columns, all around
        // that: as far out and as far along everywhere.
        let some = || (0..=m).flat_map(|i| (0..=n).map(move |j| (i, j)));
        let few: Vec<(W3, W3)> = some().step_by(((m + 1) * (n + 1)).div_ceil(TOLD)).map(|(i, j)| corner(i, j)).collect();
        let rows = |i: usize| (0..=n).map(|j| corner(i, j).0).collect::<Vec<W3>>();
        let columns = |j: usize| (0..=m).map(|i| corner(i, j).0).collect::<Vec<W3>>();
        let widest = self.around[0].then(|| ring_axis((0..=m).map(rows))).flatten().into_iter().chain(self.around[1].then(|| ring_axis((0..=n).map(columns))).flatten());
        for (at, axis) in widest.chain(Round::axes(&few)) {
            let level = |line: Vec<W3>| {
                let first = about(at, axis, line[0]).0;
                line.iter().map(|p| about(at, axis, *p).0).all(|p| (0..2).all(|k| (p[k] - first[k]).abs() <= skin.near))
            };
            let flat: Vec<bool> = (0..=m).map(|i| level(rows(i))).collect();
            let upright: Vec<bool> = (0..=n).map(|j| level(columns(j))).collect();
            for (i, r) in told.iter_mut().enumerate() {
                for (j, t) in r.iter_mut().enumerate() {
                    *t |= flat[i] && flat[i + 1] || upright[j] && upright[j + 1];
                }
            }
        }
        let looks = (m * n / EACH).clamp(SOME.min(m * n), LOOKS);
        // As many along each side as this is long, and not at the very end.
        let across = ((looks as f64 * m as f64 / n as f64).sqrt().ceil() as usize).clamp(1, m.min(looks));
        let spread = |k: usize, of: usize, all: usize| {
            let end = BESIDE.min((all - 1) / 4);
            if of == 1 { all / 2 } else { end + k * (all - 1 - 2 * end) / (of - 1) }
        };
        let along = looks.div_ceil(across).min(n);
        for (i, j) in (0..across).flat_map(|a| (0..along).map(move |b| (a, b))).map(|(a, b)| (spread(a, across, m), spread(b, along, n))) {
            for beside in (1..=BESIDE).rev() {
                if !told[i][j] {
                    self.look((i, j), beside, &corner, &mut told);
                }
            }
        }
        told
    }

    /// Is what so many steps to each side of one lie on flat or round? Then all that goes on
    /// from there is.
    fn look(&self, (i, j): (usize, usize), beside: usize, corner: &dyn Fn(usize, usize) -> (W3, W3), told: &mut [Vec<bool>]) {
        let ([m, n], near) = (self.size(), MEANT * self.steps.skin.near);
        let beside = |k: usize, all: usize| k.saturating_sub(beside)..(k + beside + 1).min(all);
        let (rows, columns) = (beside(i, m), beside(j, n));
        let corners: Vec<(W3, W3)> = (rows.start..=rows.end).flat_map(|i| (columns.start..=columns.end).map(move |j| (i, j))).map(|(i, j)| corner(i, j)).collect();
        let of = |(i, j): (usize, usize)| [(i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j)].map(|(i, j)| corner(i, j));
        let block = rows.flat_map(|i| columns.clone().map(move |j| (i, j)));
        let sides: Vec<(W3, W3)> = block.map(|c| of(c).map(|c| c.0)).map(|[a, b, c, d]| (from_fn(|k| 0.25 * (a[k] + b[k] + c[k] + d[k])), unit(cross(sub(c, a), sub(d, b))))).collect();
        let mut take = |on: &dyn Fn(&(W3, W3), f64) -> bool| {
            let grown = |far: f64| self.grown((i, j), |c| of(c).iter().all(|c| on(c, far)));
            let all = grown(near);
            if all.len() >= sides.len() && 5 * grown(MORE * near).len() <= 6 * all.len() {
                all.into_iter().for_each(|(i, j)| told[i][j] = true);
            }
        };
        match Round::through(&corners, &sides, near) {
            None => {
                let up = unit(sides.iter().fold([0.0; 3], |s, c| from_fn(|k| s[k] + c.1[k])));
                let at: W3 = from_fn(|k| corners.iter().map(|c| c.0[k]).sum::<f64>() / corners.len() as f64);
                take(&|c, far| dot(sub(c.0, at), up).abs() <= far);
            }
            Some(found) => {
                for s in found {
                    take(&|c, far| {
                        let seen = s.seen(c.0);
                        seen.off.abs() <= far && s.looks(&seen, c.1, far)
                    });
                }
            }
        }
    }

    /// Take away steps of which a side is all but nothing, though others of the same row are
    /// not: a smooth line would turn back there.
    fn crumbs(&self, taken: &mut [Vec<bool>]) {
        let [m, n] = self.size();
        let places: Vec<Vec<W3>> = (0..=m).map(|i| (0..=n).map(|j| self.at(i, j)).collect()).collect();
        // How long each side is as a part of what it is on average.
        let part = |a: W3, b: W3, long: f64| far(a, b) / long;
        let short = |line: Vec<f64>| -> Vec<usize> { (0..line.len()).filter(|&k| line[k.saturating_sub(1)..(k + 2).min(line.len())].iter().any(|o| *o > UNEVEN * line[k])).collect() };
        for i in 0..=m {
            for j in short((0..n).map(|j| part(places[i][j], places[i][j + 1], self.long[0][j])).collect()) {
                (i.saturating_sub(1)..=i.min(m - 1)).for_each(|i| taken[i][j] = true);
            }
        }
        for j in 0..=n {
            for i in short((0..m).map(|i| part(places[i][j], places[i + 1][j], self.long[1][i])).collect()) {
                (j.saturating_sub(1)..=j.min(n - 1)).for_each(|j| taken[i][j] = true);
            }
        }
    }

    /// Take away steps beside which a smooth line swings, or around a place where it looks
    /// another way than the mesh does, as at the edge of a wall: they were not meant for that.
    fn strays(&self, taken: &mut [Vec<bool>]) {
        let [m, n] = self.size();
        let beside = |k: usize, all: usize| k.saturating_sub(1)..=k.min(all - 1);
        // Lines along which all is taken say nothing.
        let left: Vec<Vec<bool>> = (0..=m).map(|i| (0..=n).map(|j| beside(i, m).any(|i| taken[i][beside(j, n)].contains(&false))).collect()).collect();
        let row = |i: usize| Smooth::through((0..=n).map(|j| self.at(i, j)).collect(), self.long[0].clone(), &[0, n].map(|j| (j, self.along(i, j, NEARBY))));
        let column = |j: usize| Smooth::through((0..=m).map(|i| self.at(i, j)).collect(), self.long[1].clone(), &[0, m].map(|i| (i, self.up(i, j, NEARBY))));
        let rows: Vec<Option<Smooth>> = (0..=m).map(|i| left[i].contains(&true).then(|| row(i))).collect();
        let columns: Vec<Option<Smooth>> = (0..=n).map(|j| left.iter().any(|r| r[j]).then(|| column(j))).collect();
        for (i, line) in rows.iter().enumerate() {
            for j in line.iter().flat_map(Smooth::swings) {
                beside(i, m).for_each(|i| taken[i][j] = true);
            }
        }
        for (j, line) in columns.iter().enumerate() {
            for i in line.iter().flat_map(Smooth::swings) {
                beside(j, n).for_each(|j| taken[i][j] = true);
            }
        }
        for (i, j) in (0..=m).flat_map(|i| (0..=n).map(move |j| (i, j))) {
            let (Some(row), Some(column)) = (&rows[i], &columns[j]) else { continue };
            if dot(unit(cross(row.speed(j), column.speed(i))), self.steps.skin.up(self.corner(i, j))) < ALIKE {
                beside(i, m).for_each(|i| taken[i][beside(j, n)].fill(true));
            }
        }
    }

    /// The steps from one on that hang together and of which `with` is true.
    fn grown(&self, first: (usize, usize), with: impl Fn((usize, usize)) -> bool) -> Vec<(usize, usize)> {
        let [m, n] = self.size();
        let mut seen = vec![false; m * n];
        let mut all = vec![];
        let mut next = vec![first];
        while let Some((i, j)) = next.pop() {
            if std::mem::replace(&mut seen[i * n + j], true) || !with((i, j)) {
                continue;
            }
            all.push((i, j));
            let step = |k: usize, of: usize, around: bool| [(k > 0 || around).then(|| (k + of - 1) % of), (k + 1 < of || around).then(|| (k + 1) % of)].into_iter().flatten();
            next.extend(step(i, m, self.around[1]).map(|i| (i, j)).chain(step(j, n, self.around[0]).map(|j| (i, j))));
        }
        all
    }

    /// How fast the smooth line along places `i` goes at column `j`, by the steps nearest to
    /// that.
    fn along(&self, i: usize, j: usize, away: usize) -> W3 {
        let ([m, n], steps) = (self.size(), self.steps);
        let (row, k) = (i.min(m - 1), j.min(n - 1));
        // Below a step the side goes ahead, above it back.
        let (up, last) = (steps.turn(self.cells[row][k]), (j > k) as usize);
        if i == row { steps.speed(steps.opposite(up), last, away) } else { steps.speed(up, 1 - last, away).map(|c| -c) }
    }

    /// And the one along column `j` at places `i`.
    fn up(&self, i: usize, j: usize, away: usize) -> W3 {
        let ([m, _], steps) = (self.size(), self.steps);
        let k = i.min(m - 1);
        let last = (i > k) as usize;
        if j > 0 { steps.speed(self.cells[k][j - 1], last, away) } else { steps.speed(steps.opposite(self.cells[k][0]), 1 - last, away).map(|c| -c) }
    }

    /// Where one of its sides is held, seen as the rows and columns go: that above and that on
    /// the left go back.
    fn held(&self, side: usize) -> Held {
        let count = self.size()[1 - side % 2];
        let back = |&(i, v): &(usize, W3)| ((count - i) % (count + !self.around[side % 2] as usize), v.map(|c| -c));
        if side < 2 { self.held[side].clone() } else { self.held[side].iter().rev().map(back).collect() }
    }

    /// Its faces: one, or as many as it takes so that each has four sides.
    fn nets(&self) -> Vec<Found> {
        let ([m, n], near) = (self.size(), self.steps.skin.near);
        // It is cut in two where it comes back to where it began.
        let halves = |n: usize, back: bool| if back { vec![[0, n / 2], [n / 2, n]] } else { vec![[0, n]] };
        let [across, up] = [halves(n, (0..=m).all(|i| self.at(i, 0) == self.at(i, n))), halves(m, (0..=n).all(|j| self.at(0, j) == self.at(m, j)))];
        let row = |i: usize| {
            let points = (0..n + !self.around[0] as usize).map(|j| self.at(i, j)).collect();
            let held = match i {
                0 if !self.around[1] => self.held(0),
                _ if i == m => self.held(2),
                _ if self.around[0] => vec![],
                _ => [0, n].map(|j| (j, self.along(i, j, AWAY))).to_vec(),
            };
            (points, held)
        };
        let rings = telling((0..m + !self.around[1] as usize).map(row).collect(), &self.long[0], n / 2, near);
        let parts: Vec<(Vec<Smooth>, Vec<Vec<W3>>)> = across.iter().map(|&[from, to]| rings.iter().map(|r| r.part(from, to)).collect::<Vec<Smooth>>()).map(|own| (Smooth::all_poles(&own), own)).map(|(poles, own)| (own, poles)).collect();
        let columns = parts.iter().zip(&across).flat_map(|((own, poles), &[from, to])| {
            // How fast the places at both ends go is a smooth line as well.
            let told: Vec<usize> = (from..=to).filter(|&j| own[0].tells(j - from) > 0).collect();
            let sides = [self.held(3), self.held(1)];
            let speeds = (!self.around[1]).then(|| [0, m].map(|i| {
                let one = |j: usize| match j {
                    _ if self.around[0] => self.up(i, j, AWAY),
                    0 => sides[0][(i > 0) as usize * (sides[0].len() - 1)].1,
                    _ if j == n => sides[1][(i > 0) as usize * (sides[1].len() - 1)].1,
                    _ => self.up(i, j, AWAY),
                };
                let line = Smooth::through(told.iter().map(|&j| one(j)).collect(), told.windows(2).map(|w| self.long[0][w[0]..w[1]].iter().sum()).collect(), &[]);
                line.counting((0..told.len()).filter(|&k| own[0].tells(told[k] - from) == 2)).pulled(poles[0].len() == 2)
            }));
            let last = poles[0].len() - 1;
            (0..=last).map(|k| {
                let held = match (&speeds, k) {
                    (_, 0) if from == 0 && !self.around[0] => sides[0].clone(),
                    (_, _) if k == last && to == n && !self.around[0] => sides[1].clone(),
                    (Some(s), _) => vec![(0, s[0][k]), (m, s[1][k])],
                    (None, _) => vec![],
                };
                (poles.iter().map(|r| r[k]).collect(), held)
            }).collect::<Vec<_>>()
        });
        let mut columns = telling(columns.collect(), &self.long[1], m / 2, near).into_iter();
        let mut found = vec![];
        for ((own, poles), &[left, right]) in parts.iter().zip(&across) {
            let columns: Vec<Smooth> = columns.by_ref().take(poles[0].len()).collect();
            for &[from, to] in &up {
                found.push(Found {
                    net: Net::of(&columns.iter().map(|c| c.part(from, to)).collect::<Vec<_>>(), &own[from], &own[to % own.len()]),
                    tri: self.part(from..to, left..right).tri().collect(),
                    sides: self.edges(from..to, left..right).into(),
                });
            }
        }
        found
    }
}

/// The places of a line, and where it is held.
type Course = (Vec<W3>, Held);

/// The smooth lines side by side that go so many `steps`, each told by as few of its places
/// as are enough for all to be `near` it: the same for all of them, with `middle` and those
/// at which one is held.
fn telling(lines: Vec<Course>, steps: &[f64], middle: usize, near: f64) -> Vec<Smooth> {
    let count = lines[0].0.len();
    let around = count == steps.len();
    let mut twice: Vec<usize> = lines.iter().flat_map(|l| &l.1).map(|h| h.0).filter(|&i| around || i > 0 && i + 1 < count).collect();
    twice.sort_unstable();
    twice.dedup();
    // Straight ones need only their ends.
    let long: f64 = steps.iter().sum();
    let straight = |(points, held): &Course| {
        let line = Smooth::straight(points[0], points[count - 1], long).cut(steps, &[0, count - 1]);
        let bent = (count == 2 && !held.is_empty()).then(|| Smooth::through(points.clone(), steps.to_vec(), held));
        let fits = !around && twice.is_empty() && points.iter().zip(&line.points).all(|(p, q)| far(*p, *q) <= near) && bent.is_none_or(|b| far(b.half_way(0), line.half_way(0)) <= near);
        fits.then_some(line)
    };
    if let Some(all) = lines.iter().map(straight).collect() {
        return all;
    }
    let mut told: Vec<usize> = (0..count).filter(|k| k % EVERY == 0 || *k == middle || !around && k + 1 == count || twice.contains(k)).collect();
    loop {
        let ends = told.iter().skip(1).copied().chain(around.then_some(count));
        let own: Vec<f64> = told.iter().zip(ends).map(|(&a, b)| steps[a..b].iter().sum()).collect();
        let place = |i: &usize| told.binary_search(i).unwrap_or(0);
        let all: Vec<Smooth> = lines.iter().map(|(points, held)| {
            let held: Held = held.iter().map(|(i, v)| (place(i), *v)).collect();
            Smooth::through(told.iter().map(|&k| points[k]).collect(), own.clone(), &held).counting(twice.iter().map(place)).cut(steps, &told)
        }).collect();
        let off = |k: usize| lines.iter().zip(&all).any(|(l, s)| far(l.0[k], s.points[k]) > near);
        // Where they are not, one more in between.
        let ends = told.iter().skip(1).copied().chain(around.then_some(count));
        let more: Vec<usize> = told.iter().zip(ends).filter(|&(&a, b)| (a + 1..b).any(off)).map(|(&a, b)| (a + b) / 2).collect();
        if more.is_empty() {
            return all;
        }
        told.extend(more);
        told.sort_unstable();
    }
}

/// The axis of the widest of some rings, by its middle and the way across it.
fn ring_axis(rings: impl Iterator<Item = Vec<W3>>) -> Option<(W3, W3)> {
    let one = |r: Vec<W3>| {
        let many = (r.len() - 1) as f64;
        let middle: W3 = from_fn(|k| r[1..].iter().map(|p| p[k]).sum::<f64>() / many);
        let area = r.windows(2).map(|w| cross(sub(w[0], middle), sub(w[1], middle))).fold([0.0; 3], |s, c| from_fn(|k| s[k] + c[k]));
        (middle, area)
    };
    let (middle, area) = rings.map(one).max_by(|a, b| dot(a.1, a.1).total_cmp(&dot(b.1, b.1)))?;
    Some((middle, unit(area)))
}

/// Cut what is free of so many rows and columns into rectangles, the largest first, until
/// they are not worth it.
fn rectangles(rows: usize, columns: usize, free: impl Fn(usize, usize) -> bool) -> Vec<(Range<usize>, Range<usize>)> {
    let mut left: Vec<Vec<bool>> = (0..rows).map(|i| (0..columns).map(|j| free(i, j)).collect()).collect();
    let mut all = vec![];
    loop {
        // How many are free one above the other, up to each row.
        let mut high = vec![0; columns];
        let mut best = (0, 0..0, 0..0);
        for (i, row) in left.iter().enumerate() {
            high.iter_mut().zip(row).for_each(|(h, f)| *h = if *f { *h + 1 } else { 0 });
            // From the left on where one of each height may have begun.
            let mut open: Vec<(usize, usize)> = vec![];
            for j in 0..=columns {
                let now = high.get(j).copied().unwrap_or(0);
                let mut from = j;
                while let Some((at, tall)) = open.pop_if(|o| o.1 > now) {
                    if tall * (j - at) > best.0 {
                        best = (tall * (j - at), i + 1 - tall..i + 1, at..j);
                    }
                    from = at;
                }
                if open.last().is_none_or(|o| o.1 < now) {
                    open.push((from, now));
                }
            }
        }
        if best.0 < LEAST {
            return all;
        }
        left[best.1.clone()].iter_mut().for_each(|r| r[best.2.clone()].fill(false));
        all.push((best.1, best.2));
    }
}

#[cfg(test)]
mod tests {
    use super::super::ends::agree;
    use super::super::ends::tests::{exact, sheet};
    use super::super::pieces::Skin;
    use super::super::smooth::tests::pulled;
    use super::*;
    use crate::body::Body;
    use em_geo::{shapes, Mesh};

    /// So many steps each way, a quarter as long as they are.
    fn steps(many: usize) -> impl Iterator<Item = [[f64; 2]; 4]> {
        let at = |i: usize, j: usize| [0.25 * i as f64, 0.25 * j as f64];
        (0..many * many).map(move |n| (n / many, n % many)).map(move |(i, j)| [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)])
    }

    fn wave(u: f64, v: f64) -> W3 {
        [u, 0.3 * (0.8 * u).sin() * (0.7 * v + 0.2 * u).cos(), -v]
    }

    /// How many triangles nets take, and how many rows and columns of poles each has, once all
    /// places have been seen to lie on them.
    fn found(mesh: &Mesh) -> (usize, Vec<[usize; 2]>) {
        let skin = Skin::of(&Body::new(mesh));
        let steps = Steps::of(&skin);
        let mut all = vec![];
        let mut many = 0;
        let mut fields = fields(&steps);
        agree(&steps, &mut fields, |_, _| None);
        for f in fields {
            let [m, n] = f.size();
            let nets = f.nets();
            for (i, j) in (0..=m).flat_map(|i| (0..=n).map(move |j| (i, j))).filter(|_| nets.len() == 1) {
                let net = &nets[0].net;
                let along: Vec<W3> = net.poles.iter().map(|column| pulled(column, &net.knots[1], f.long[1][..i].iter().sum())).collect();
                assert!(far(pulled(&along, &net.knots[0], f.long[0][..j].iter().sum()), f.at(i, j)) <= 2.0 * skin.near);
            }
            many += nets.iter().map(|n| n.tri.len()).sum::<usize>();
            all.extend(nets.iter().map(|n| [n.net.poles[0].len(), n.net.poles.len()]));
        }
        (many, all)
    }

    #[test]
    fn what_goes_up_and_down_is_one_net_through_all_of_its_places() {
        assert_eq!(found(&sheet(steps(40), wave)), (3200, vec![[43, 43]]));
        // A part of them is enough where it hardly bends.
        let (many, nets) = found(&sheet(steps(40), |u, v| [u, 4.0 * wave(0.2 * u, 0.2 * v)[1], -v]));
        assert!(many == 3200 && nets.len() == 1 && nets[0].iter().all(|n| *n < 30), "{nets:?}");
    }

    #[test]
    fn what_is_flat_or_round_is_no_net() {
        assert_eq!(found(&sheet(steps(4), |u, v| [u, 0.0, -v])).0, 0);
        assert_eq!(found(&sheet(steps(8), |u, v| [0.7 * u.sin(), 0.7 * u.cos(), -v])).0, 0);
        assert_eq!(found(&shapes::lathe(&[(1.0, 0.0), (1.2, 0.3), (1.3, 0.7), (1.1, 1.2), (1.4, 1.5)], 24)).0, 0);
        let ring: Vec<(f32, f32)> = (0..=16).map(|k| (std::f32::consts::TAU * (k % 16) as f32 / 16.0).sin_cos()).map(|(s, c)| (1.0 + 0.2 * c, 0.2 * s)).collect();
        assert_eq!(found(&shapes::lathe(&ring, 24)).0, 0);
    }

    /// Eight walls whose edges have places all along, but no two of these on a level, are told
    /// by their planes with less.
    #[test]
    fn a_few_flat_walls_are_no_net() {
        let rough = |u: f64, v: f64| v + 0.05 * (7.3 * u + 5.1 * v).sin();
        let around = |u: f64| ((u / 0.25).round() * std::f64::consts::FRAC_PI_4).sin_cos();
        let wall = |u: f64, v: f64| [1.5 * around(u).1, rough(u, v), 0.8 * around(u).0];
        let steps = (0..8 * 30).map(|n| [n / 30, n % 30].map(|i| 0.25 * i as f64)).map(|[u, v]| [[u, v], [u, v + 0.25], [u + 0.25, v + 0.25], [u + 0.25, v]]);
        let mut mesh = sheet(steps, wall);
        mesh.n = mesh.p.iter().map(|p| em_base::v3(p.x / 1.5, 0.0, p.z / 0.8).norm()).collect();
        assert_eq!(found(&mesh).0, 0);
        assert_eq!(exact(&mesh), [0, 8, 25]);
    }

    /// The mesh looks up at the foot of a wall and not half way between that and the wall.
    #[test]
    fn a_floor_does_not_go_up_a_wall() {
        let up = |u: f64| (u - 3.001).max(0.0);
        let wall = |u: f64, v: f64| [u - 0.7 * up(u), wave(u, v)[1] + 0.95 * up(u), -v];
        let (many, nets) = found(&sheet(steps(24), wall));
        assert_eq!((many, nets.len()), (2 * 22 * 24, 2));
    }

    /// The wall of a leaf has an edge at its tip. One face all around would have no side there.
    #[test]
    fn what_comes_back_to_an_edge_is_cut_in_two() {
        let leaf = |u: f64, v: f64| {
            let (s, c) = (std::f64::consts::PI * u / 8.0).sin_cos();
            [1.0 + 2.0 * s / (1.0 + c * c), v, 1.0 + 2.0 * s * c / (1.0 + c * c)]
        };
        let steps = (0..32 * 4).map(|n| [n / 4, n % 4].map(|i| 0.25 * i as f64)).map(|[u, v]| [[u, v], [u + 0.25, v], [u + 0.25, v + 0.25], [u, v + 0.25]]);
        let mesh = sheet(steps, leaf);
        let (many, nets) = found(&mesh);
        assert_eq!((many, nets.len()), (2 * 32 * 4, 2));
        assert_eq!(exact(&mesh), [2, 0, 2]);
    }

    /// In all rows but the first one step is short. The line there would swing for that.
    #[test]
    fn a_row_that_would_swing_is_left_out() {
        let short = |u: f64, v: f64| u - 0.17 * v.min(1.0) * ((u - 3.0) / 0.25).clamp(0.0, 1.0);
        let (many, nets) = found(&sheet(steps(24), |u, v| wave((0.1 + 0.15 * v) * short(u, v), v)));
        assert_eq!((many, nets.len()), (2 * 23 * 24, 1));
    }
}
