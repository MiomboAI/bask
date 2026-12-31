//! Grids in a mesh. What is swept along a way, bent or draped is made of steps with four
//! corners, which lie in rows and columns.

use super::pieces::{every, next, Skin};
use super::smooth::{Held, Smooth, AWAY};
use crate::sides::LONE;
use crate::wide::{cross, dot, far, sub, unit, W3};
use std::array::from_fn;
use std::collections::VecDeque;
use std::iter::successors;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The cosine of the angles in a step at most: what leans more is none.
const LEAN: f64 = 0.9;
/// How much that counts against a step that goes on straight.
const LEANS: f64 = 0.3;
/// Steps that are so many times as long as those beside them are of something else, as the
/// walls of a rail between its soft edges are; and those that are so many times shorter
/// than others of their row are crumbs.
pub const UNEVEN: f64 = 4.0;

/// Triangles in twos. Each step is known by one of its four sides: from there `turn` goes
/// around it against the clock, and `beyond` to the next one.
pub struct Steps<'a> {
    pub skin: &'a Skin,
    /// The side that each triangle has in common with the other one of its step.
    within: Vec<u32>,
    /// How long each side is, on average with all to which one gets by going straight on.
    pub long: Vec<f64>,
    /// Which side goes straight on from each, as far as that has been asked: lines from all
    /// around go the same ways.
    ahead: Vec<AtomicU32>,
}

/// A side of which nobody has asked yet what goes on from it.
const UNASKED: u32 = LONE - 1;

/// Rows of steps, each above the one before it. Every step is told by its side on the
/// right.
#[derive(Clone)]
pub struct Grid {
    pub rows: Vec<Vec<u32>>,
    /// Whether the rows go around, and whether the columns do: after the last comes the
    /// first again.
    pub around: [bool; 2],
}

impl Steps<'_> {
    pub fn of(skin: &Skin) -> Steps<'_> {
        // How much the corners lean that two triangles have together, and how much these two
        // are bent: a thin step of a ring leans more than what the triangles on both sides
        // of its edge would make, but it is flat.
        let sides = every(skin.tri.len(), |t| {
            let p = skin.corners(t as u32);
            let ways: [W3; 3] = from_fn(|k| unit(sub(p[(k + 1) % 3], p[k])));
            (ways, unit(cross(ways[0], ways[1])))
        });
        let leans = |s: u32| {
            let Some(m) = skin.beyond(s).filter(|m| *m > s) else { return f32::INFINITY };
            let ways = [next(m), next(next(m)), next(s), next(next(s))].map(|s| sides[s as usize / 3].0[s as usize % 3]);
            let lean = (0..4).map(|k| dot(ways[k], ways[(k + 1) % 4]).abs()).fold(0.0, f64::max);
            let bent = cross(sides[m as usize / 3].1, sides[s as usize / 3].1);
            if lean < LEAN { (lean + dot(bent, bent).sqrt()) as f32 } else { f32::INFINITY }
        };
        let count = skin.mate.len();
        let leans = every(count, |s| leans(s as u32));
        // Both that have a side in common ask the first of them.
        let lean = |s: u32| leans[s.min(skin.mate[s as usize]) as usize];
        // A grid begins where both make a better step with each other than with any else, at
        // the squarest of these.
        let best = |s: u32| lean(s).is_finite() && [s, skin.mate[s as usize]].iter().all(|s| lean(next(*s)).min(lean(next(next(*s)))) >= lean(*s));
        let mut first: Vec<u32> = (0..count as u32).filter(|&s| skin.mate[s as usize] != LONE && skin.mate[s as usize] > s && best(s)).collect();
        first.sort_by(|a, b| lean(*a).total_cmp(&lean(*b)));
        let mut steps = Steps { skin, within: vec![LONE; skin.tri.len()], long: vec![0.0; count], ahead: (0..count).map(|_| UNASKED.into()).collect() };
        for s in first {
            let mut new: Vec<u32> = steps.join(s).into_iter().collect();
            while let Some(s) = new.pop() {
                for side in [next(s), next(next(s))].into_iter().chain([next(skin.mate[s as usize]), next(next(skin.mate[s as usize]))]) {
                    new.extend(steps.straight_on(side, lean));
                }
            }
        }
        for s in 0..count as u32 {
            if steps.is_step(s / 3) && steps.within[s as usize / 3] != s && steps.long[s as usize] == 0.0 {
                steps.measure(s);
            }
        }
        steps
    }

    /// Two triangles become a step by the side `s` that they have in common, if both are
    /// free.
    fn join(&mut self, s: u32) -> Option<u32> {
        let m = self.skin.mate[s as usize];
        (!self.is_step(s / 3) && !self.is_step(m / 3)).then(|| {
            self.within[s as usize / 3] = s;
            self.within[m as usize / 3] = m;
            s
        })
    }

    /// Make a step beyond this side of another: of two that there may be that which goes on
    /// as this one does, and leans little. Where it is thin and the row turns that is told
    /// by both together.
    fn straight_on(&mut self, side: u32, lean: impl Fn(u32) -> f32) -> Option<u32> {
        let skin = self.skin;
        let both = |a: u32, b: u32| -> W3 { from_fn(|k| skin.at(a)[k] + skin.at(b)[k]) };
        let on = skin.beyond(side).filter(|m| !self.is_step(m / 3))?;
        let back = self.opposite(side);
        let (from, here) = (both(back, next(back)), both(side, next(side)));
        let goes = |c: &u32| dot(unit(sub(here, from)), unit(sub(both(next(next(on)), next(next(skin.mate[*c as usize]))), here))) - LEANS * lean(*c) as f64;
        let c = [next(on), next(next(on))].into_iter().filter(|c| skin.beyond(*c).is_some()).max_by(|a, b| goes(a).total_cmp(&goes(b)))?;
        if lean(c).is_finite() { self.join(c) } else { None }
    }

    pub fn is_step(&self, t: u32) -> bool {
        self.within[t as usize] != LONE
    }

    /// Both triangles of the step with this side.
    pub fn both(&self, s: u32) -> [u32; 2] {
        [s / 3, self.skin.mate[self.within[s as usize / 3] as usize] / 3]
    }

    /// The next side around the same step, against the clock.
    pub fn turn(&self, s: u32) -> u32 {
        let n = next(s);
        if self.within[n as usize / 3] == n { next(self.skin.mate[n as usize]) } else { n }
    }

    pub fn opposite(&self, s: u32) -> u32 {
        self.turn(self.turn(s))
    }

    /// The same side of the step beyond it, if the surface goes on there without an edge.
    fn beyond(&self, s: u32) -> Option<u32> {
        self.skin.beyond(s).filter(|m| self.is_step(m / 3))
    }

    /// Find out how long side `s` is and all those opposite to it, one after the other,
    /// over edges as well: what is the same from one grid to the next goes by the same
    /// measure there.
    fn measure(&mut self, s: u32) {
        let mut all = vec![s, self.opposite(s)];
        for k in 0..2 {
            let mut at = all[k];
            while let Some(m) = Some(self.skin.mate[at as usize]).filter(|m| *m != LONE && self.is_step(m / 3)) {
                if all[..2].contains(&m) {
                    break;
                }
                at = self.opposite(m);
                all.extend([m, at]);
            }
            if all.len() > 2 && self.skin.mate[at as usize] == all[1 - k] {
                break;
            }
        }
        let mean = all.iter().map(|&s| far(self.skin.at(s), self.skin.at(next(s)))).sum::<f64>() / all.len() as f64;
        all.iter().for_each(|&s| self.long[s as usize] = mean);
    }

    /// The side that goes on straight ahead from the end of `s`.
    fn ahead(&self, s: u32) -> Option<u32> {
        let known = &self.ahead[s as usize];
        if known.load(Relaxed) == UNASKED {
            known.store(self.straightest(s).unwrap_or(LONE), Relaxed);
        }
        Some(known.load(Relaxed)).filter(|on| *on != LONE)
    }

    /// What the steps to the left of `s` or those to its right say goes on from its end, the
    /// straighter of both if they do not agree.
    fn straightest(&self, s: u32) -> Option<u32> {
        let mate = |s: u32| Some(self.skin.mate[s as usize]).filter(|m| *m != LONE);
        let step = |s: &u32| self.is_step(s / 3);
        let left = Some(s).filter(step).and_then(|s| self.beyond(self.turn(s))).map(|to| self.turn(to));
        let before = |s: u32| self.turn(self.opposite(s));
        let right = mate(s).filter(step).and_then(|m| self.beyond(before(m))).and_then(|to| mate(before(to)));
        let way = |s: u32| unit(sub(self.skin.at(next(s)), self.skin.at(s)));
        let on = left.into_iter().chain(right).max_by(|a, b| dot(way(s), way(*a)).total_cmp(&dot(way(s), way(*b))))?;
        let even = |a: f64, b: f64| a.max(b) <= UNEVEN * a.min(b);
        let far = |s: u32| far(self.skin.at(s), self.skin.at(next(s)));
        let [a, b] = [s, on].map(|s| self.wide(s));
        (even(a, b) && even(far(s) / a, far(on) / b)).then_some(on)
    }

    /// How long a side is, whether it is that of a step or only beside one.
    fn wide(&self, s: u32) -> f64 {
        let m = self.skin.mate[s as usize];
        if self.long[s as usize] > 0.0 || m == LONE { self.long[s as usize] } else { self.long[m as usize] }
    }

    /// How fast the smooth line that goes straight on along side `s` goes at the beginning of
    /// that or at its end, by so many steps to both sides: the same for all that ask for it.
    pub fn speed(&self, s: u32, end: usize, away: usize) -> W3 {
        let mate = |s: u32| Some(self.skin.mate[s as usize]).filter(|m| *m != LONE);
        let before = successors(Some(s), |&s| mate(s).and_then(|m| self.ahead(m)).and_then(mate)).skip(1).take(away);
        let mut line: Vec<u32> = before.collect();
        line.reverse();
        let at = line.len() + end;
        line.extend(successors(Some(s), |&s| self.ahead(s)).take(away));
        let points = line.iter().map(|&s| self.skin.at(s)).chain([self.skin.at(next(line[line.len() - 1]))]).collect();
        Smooth::through(points, line.iter().map(|&s| self.wide(s)).collect(), &[]).speed(at)
    }

    /// How a line along these sides of triangles is held if nothing else is asked.
    pub fn ends(&self, along: &[u32]) -> Held {
        let last = along.len() - 1;
        vec![(0, self.speed(along[0], 0, AWAY)), (along.len(), self.speed(along[last], 1, AWAY))]
    }

    /// The step beyond one that is told by its side on the right, and told by that as well:
    /// to the right, above, to the left or below.
    fn beside(&self, s: u32, way: usize) -> Option<u32> {
        let turned = |s: u32, often: usize| (0..often).fold(s, |s, _| self.turn(s));
        self.beyond(turned(s, way)).map(|to| turned(to, (6 - way) % 4))
    }

    /// All steps, those first that are farthest from where lines of them end.
    fn deepest(&self) -> Vec<u32> {
        let sides: Vec<u32> = (0..self.within.len() as u32).filter(|&t| self.is_step(t) && self.both(3 * t)[0] < self.both(3 * t)[1]).map(|t| self.turn(self.within[t as usize])).collect();
        // The side of the next step around the corner at which one begins.
        let on = |s: u32| Some(s).filter(|s| self.is_step(s / 3) && self.within[*s as usize / 3] != *s).and_then(|s| self.beyond(s)).map_or(LONE, |s| self.turn(s));
        let on = every(self.skin.mate.len(), |s| on(s as u32));
        // Lines go on past a step if four of them are around each of its corners.
        let goes_on = |s: &u32| {
            let around = |s: u32| (0..4).try_fold(s, |s, _| Some(on[s as usize]).filter(|s| *s != LONE)) == Some(s);
            successors(Some(*s), |s| Some(self.turn(*s))).take(4).all(around)
        };
        let mut near = vec![false; self.within.len()];
        let mut all: Vec<u32> = sides.iter().filter(|s| !goes_on(s)).copied().collect();
        all.iter().flat_map(|&s| self.both(s)).for_each(|t| near[t as usize] = true);
        let mut k = 0;
        while let Some(&s) = all.get(k) {
            for to in (0..4).filter_map(|way| self.beside(s, way)) {
                if !near[to as usize / 3] {
                    self.both(to).iter().for_each(|&t| near[t as usize] = true);
                    all.push(to);
                }
            }
            k += 1;
        }
        // Where none ends it may begin anywhere.
        all.extend(sides.into_iter().filter(|s| !near[*s as usize / 3]));
        all.reverse();
        all
    }

    /// Its grids of at least so many steps.
    pub fn grids(&self, least: usize) -> Vec<Grid> {
        let mut free: Vec<bool> = (0..self.within.len() as u32).map(|t| self.is_step(t)).collect();
        let mut tried = vec![false; free.len()];
        let mut all = vec![];
        for s in self.deepest() {
            if tried[s as usize / 3] {
                continue;
            }
            let grid = self.grown(s, &mut free);
            let enough = grid.rows.len() * grid.rows[0].len() >= least;
            for t in grid.rows.iter().flatten().flat_map(|&s| self.both(s)) {
                tried[t as usize] = true;
                free[t as usize] = !enough;
            }
            all.extend(Some(grid).filter(|_| enough));
        }
        all
    }

    /// The grid around a step, which grows by whole lines of steps that are `free` in all four
    /// ways in turn. Its own are not free then.
    fn grown(&self, first: u32, free: &mut [bool]) -> Grid {
        let mut enter = |line: &[u32]| {
            let new = line.iter().all(|&s| self.both(s).iter().all(|&t| free[t as usize]));
            line.iter().filter(|_| new).flat_map(|&s| self.both(s)).for_each(|t| free[t as usize] = false);
            new
        };
        enter(&[first]);
        let mut rows = VecDeque::from([VecDeque::from([first])]);
        let (mut around, mut open) = ([false; 2], [true; 4]);
        while open.contains(&true) {
            for way in (0..4).filter(|&w| std::mem::take(&mut open[w])).collect::<Vec<_>>() {
                let line = |way: usize| -> Vec<u32> {
                    match way {
                        0 => rows.iter().map(|r| r[r.len() - 1]).collect(),
                        1 => rows[rows.len() - 1].iter().copied().collect(),
                        2 => rows.iter().map(|r| r[0]).collect(),
                        _ => rows[0].iter().copied().collect(),
                    }
                };
                let Some(new) = line(way).into_iter().map(|s| self.beside(s, way)).collect::<Option<Vec<u32>>>() else { continue };
                // They hang together as those before them do.
                let (axis, along) = (way % 2, 1 - way % 2);
                if (0..new.len() - !around[along] as usize).any(|k| self.beside(new[k], along) != Some(new[(k + 1) % new.len()])) {
                    continue;
                }
                if new == line((way + 2) % 4) {
                    around[axis] = true;
                    open[(way + 2) % 4] = false;
                } else if enter(&new) {
                    match way {
                        0 => rows.iter_mut().zip(new).for_each(|(r, s)| r.push_back(s)),
                        1 => rows.push_back(new.into()),
                        2 => rows.iter_mut().zip(new).for_each(|(r, s)| r.push_front(s)),
                        _ => rows.push_front(new.into()),
                    }
                    open[way] = true;
                }
            }
        }
        Grid { rows: rows.into_iter().map(Vec::from).collect(), around }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::Body;
    use em_geo::{shapes, Mesh};

    /// How many rows and columns each grid has, and which of them go around.
    fn grids(mesh: &Mesh) -> Vec<(usize, usize, [bool; 2])> {
        let skin = Skin::of(&Body::new(mesh));
        Steps::of(&skin).grids(4).iter().map(|g| (g.rows.len(), g.rows[0].len(), g.around)).collect()
    }

    #[test]
    fn what_is_turned_has_a_grid_from_edge_to_edge() {
        let bow = |x: f32, y: f32, r: f32, from: f32| (0..=6).map(move |k| (from + std::f32::consts::TAU / 24.0 * k as f32).sin_cos()).map(move |(s, c)| (x + r * c, y + r * s));
        let soft: Vec<(f32, f32)> = Some((0.0, 0.0)).into_iter().chain(bow(2.5, 0.5, 0.5, -std::f32::consts::FRAC_PI_2)).chain(bow(2.5, 3.5, 0.5, 0.0)).chain([(0.0, 4.0)]).collect();
        assert_eq!(grids(&shapes::lathe(&soft, 48)), [(13, 48, [true, false])]);
        // Its soft edges are so thin that steps across the ends of theirs would lean less.
        let thin: Vec<(f32, f32)> = Some((0.0, 0.0)).into_iter().chain(bow(3.6, 0.15, 0.15, -std::f32::consts::FRAC_PI_2)).chain(bow(3.6, 5.7, 0.15, 0.0)).chain([(0.0, 5.85)]).collect();
        assert_eq!(grids(&shapes::lathe(&thin, 18)), [(13, 18, [true, false])]);
    }
}
