//! Smooth lines through points: from each to the next a curve of the third degree,
//! which goes and bends at every point as the one before it does [de Boor 1978].

use crate::wide::{dot, far, sub, unit, W3};
use std::array::from_fn;

/// What a line does so many steps away does not matter: with each it counts for a quarter
/// or less.
pub const AWAY: usize = 12;
/// A line that is half way farther from the straight one than this part of its step
/// swings to and fro; and one that begins or ends a step so many times as fast as it goes
/// all in all turns back on the way.
const SWING: f64 = 0.25;
const FAST: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Smooth {
    pub points: Vec<W3>,
    /// How fast it goes at each, for the steps between them.
    speeds: Vec<W3>,
    pub steps: Vec<f64>,
    /// How often each of the points counts: twice where the line is held, once where the
    /// others tell how it goes on, and not at all where it only lies on the line.
    told: Vec<usize>,
}

/// Places of a line at which it is held, one after the other, and how fast it goes there.
pub type Held = Vec<(usize, W3)>;

impl Smooth {
    /// The one through `points`. It takes so many steps, one more than there are places
    /// between the points if it goes on from the last to the first. An end at which it is not
    /// `held` bends as it does a step on.
    pub fn through(points: Vec<W3>, steps: Vec<f64>, held: &[(usize, W3)]) -> Smooth {
        let n = points.len();
        let mut fixed = vec![None; n];
        held.iter().for_each(|&(i, v)| fixed[i] = Some(v));
        let open = steps.len() < n;
        let speeds = if open {
            speeds(&points, &steps, &fixed)
        } else {
            let around = |k: usize| (k + n * AWAY - AWAY) % n;
            let all: Vec<W3> = (0..n + 2 * AWAY).map(|k| points[around(k)]).collect();
            let steps: Vec<f64> = (0..all.len() - 1).map(|k| steps[around(k)]).collect();
            let fixed: Vec<Option<W3>> = (0..all.len()).map(|k| fixed[around(k)]).collect();
            speeds(&all, &steps, &fixed)[AWAY..AWAY + n].to_vec()
        };
        let line = Smooth { told: vec![1; n], points, speeds, steps };
        line.counting(held.iter().map(|h| h.0).filter(|&i| !open || i > 0 && i + 1 < n))
    }

    /// The same if these of its points count twice.
    pub fn counting(mut self, twice: impl Iterator<Item = usize>) -> Smooth {
        twice.for_each(|i| self.told[i] = 2);
        self
    }

    /// One straight step that is so `long`.
    pub fn straight(from: W3, to: W3, long: f64) -> Smooth {
        Smooth { points: vec![from, to], speeds: vec![sub(to, from).map(|c| c / long); 2], steps: vec![long], told: vec![1; 2] }
    }

    /// One step over a surface that looks `up` at both of its ends: a part of a circle, if
    /// that is there.
    pub fn over(ends: [W3; 2], up: [W3; 2]) -> Smooth {
        let (way, long) = (sub(ends[1], ends[0]), far(ends[0], ends[1]));
        let speed = |up: W3| -> W3 {
            let on: W3 = from_fn(|k| way[k] - dot(way, up) * up[k]);
            let part = dot(on, on).sqrt() / long;
            unit(on).map(|c| 2.0 * long / (1.0 + part) * c)
        };
        Smooth { points: ends.to_vec(), speeds: up.map(speed).to_vec(), steps: vec![1.0], told: vec![1; 2] }
    }

    /// The same with places in between, where its steps are cut into these: at `told` ones
    /// of them its own points are.
    pub fn cut(&self, steps: &[f64], told: &[usize]) -> Smooth {
        let count = steps.len() + (self.points.len() > self.steps.len()) as usize;
        let mut all = Smooth { points: vec![[0.0; 3]; count], speeds: vec![[0.0; 3]; count], steps: steps.to_vec(), told: vec![0; count] };
        for (k, &from) in told.iter().enumerate() {
            (all.points[from], all.speeds[from], all.told[from]) = (self.points[k], self.speeds[k], self.told[k]);
            let Some(&step) = self.steps.get(k) else { continue };
            let (a, b) = (k, (k + 1) % self.points.len());
            let mut gone = 0.0;
            for i in from + 1..told.get(k + 1).copied().unwrap_or(steps.len()) {
                gone += steps[i - 1] / step;
                let (t, s) = (gone, 1.0 - gone);
                let (p, q, v, w) = (self.points[a], self.points[b], self.speeds[a], self.speeds[b]);
                all.points[i] = from_fn(|k| s * s * (1.0 + 2.0 * t) * p[k] + t * t * (1.0 + 2.0 * s) * q[k] + step * t * s * (s * v[k] - t * w[k]));
                all.speeds[i] = from_fn(|k| 6.0 * s * t * (q[k] - p[k]) / step + s * (1.0 - 3.0 * t) * v[k] + t * (1.0 - 3.0 * s) * w[k]);
            }
        }
        all
    }

    /// From one of its points to a later one, which may be behind the last if it goes
    /// around.
    pub fn part(&self, from: usize, to: usize) -> Smooth {
        let n = self.points.len();
        let all = |v: &[W3]| (from..=to).map(|i| v[i % n]).collect();
        let told = (from..=to).map(|i| if i == from || i == to { 1 } else { self.told[i % n] }).collect();
        Smooth { points: all(&self.points), speeds: all(&self.speeds), steps: self.steps[from..to].to_vec(), told }
    }

    /// The same from its last point to its first.
    pub fn back(&self) -> Smooth {
        Smooth {
            points: self.points.iter().rev().copied().collect(),
            speeds: self.speeds.iter().rev().map(|v| v.map(|c| -c)).collect(),
            steps: self.steps.iter().rev().copied().collect(),
            told: self.told.iter().rev().copied().collect(),
        }
    }

    pub fn is_straight(&self) -> bool {
        self.told.iter().sum::<usize>() == 2 && self.speeds.iter().all(|v| *v == self.speeds[0])
    }

    /// Where it is half way from one of its points to the next.
    pub fn half_way(&self, i: usize) -> W3 {
        let o = (i + 1) % self.points.len();
        from_fn(|k| 0.5 * (self.points[i][k] + self.points[o][k]) + self.steps[i] * (self.speeds[i][k] - self.speeds[o][k]) / 8.0)
    }

    /// At which of its steps it does more than to round off what the points tell.
    pub fn swings(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.steps.len()).filter(|&i| {
            let o = (i + 1) % self.points.len();
            let (a, b) = (self.points[i], self.points[o]);
            let step = sub(b, a);
            let goes = |v: W3| self.steps[i] * dot(v, step) / dot(step, step);
            far(self.half_way(i), from_fn(|k| 0.5 * (a[k] + b[k]))) > SWING * far(a, b) || [i, o].iter().any(|&i| !(0.0..=FAST).contains(&goes(self.speeds[i])))
        })
    }

    /// How often does this one of its points count?
    pub fn tells(&self, i: usize) -> usize {
        self.told[i % self.told.len()]
    }

    /// How fast it goes at one of its points.
    pub fn speed(&self, i: usize) -> W3 {
        self.speeds[i]
    }

    /// The points that pull it into its shape. A line of that kind is told by these and by
    /// `knots`.
    pub fn poles(&self) -> Vec<W3> {
        self.pulled(self.is_straight())
    }

    /// Those of lines side by side, as many for each.
    pub fn all_poles(lines: &[Smooth]) -> Vec<Vec<W3>> {
        let straight = lines.iter().all(Smooth::is_straight);
        lines.iter().map(|l| l.pulled(straight)).collect()
    }

    /// The same as if it were a straight step or not.
    pub fn pulled(&self, straight: bool) -> Vec<W3> {
        let own = self.own();
        if straight {
            return own.iter().map(|&(i, _)| self.points[i]).collect();
        }
        let from = |i: usize, by: f64| -> W3 { from_fn(|k| self.points[own[i].0][k] + by * self.speeds[own[i].0][k] / 3.0) };
        let last = own.len() - 1;
        let step = |i: usize| own[i + 1].1 - own[i].1;
        let inner = (1..last).flat_map(|i| {
            let (r, q, long) = (from(i, step(i)), from(i + 1, -step(i)), step(i - 1) / step(i));
            // One that counts twice has the way into it and that out of it.
            let two = [from(i, -step(i - 1)), r];
            let one = from_fn(|k| r[k] - long * (q[k] - r[k]));
            if self.told[own[i].0] == 2 { two.to_vec() } else { vec![one] }
        });
        [from(0, 0.0), from(0, step(0))].into_iter().chain(inner).chain([from(last, -step(last - 1)), from(last, 0.0)]).collect()
    }

    /// The four that pull a single step.
    pub fn four(&self) -> [W3; 4] {
        let all = self.pulled(false);
        from_fn(|k| all[k])
    }

    /// The points that tell it, and where they are along it.
    fn own(&self) -> Vec<(usize, f64)> {
        let mut gone = 0.0;
        let along = self.steps.iter().map(|h| {
            gone += h;
            gone
        });
        [0.0].into_iter().chain(along).enumerate().take(self.points.len()).filter(|&(i, _)| self.told[i] > 0).collect()
    }

    /// Where these are, each as often as it counts for what pulls it: its ends do so for all
    /// that there is.
    pub fn knots(&self) -> Vec<f64> {
        self.marks(self.is_straight())
    }

    /// The same as if it were a straight step or not.
    pub fn marks(&self, straight: bool) -> Vec<f64> {
        let ends = if straight { 2 } else { 4 };
        self.own().iter().flat_map(|&(i, at)| std::iter::repeat_n(at, if i == 0 || i + 1 == self.points.len() { ends } else { self.told[i] })).collect()
    }
}

/// How fast the line through `points` goes at each, so that it bends there from both sides
/// alike, except where that is `fixed`. At an end where it is not it bends as it does a step
/// on.
fn speeds(points: &[W3], steps: &[f64], fixed: &[Option<W3>]) -> Vec<W3> {
    let last = points.len() - 1;
    let ahead = |i: usize| -> W3 { from_fn(|k| (points[i + 1][k] - points[i][k]) / steps[i]) };
    // Each is what stands in `all` less so much of the one after it.
    let (mut all, mut next) = (Vec::with_capacity(last + 1), Vec::with_capacity(last));
    let mut before = ahead(0);
    let (first, less) = fixed[0].map_or((before.map(|c| 2.0 * c), 1.0), |v| (v, 0.0));
    all.push(first);
    next.push(less);
    for i in 1..last {
        let on = ahead(i);
        let (own, less) = fixed[i].map_or_else(
            || {
                let (a, b) = (1.0 / steps[i - 1], 1.0 / steps[i]);
                let whole = 1.0 / (2.0 * (a + b) - a * next[i - 1]);
                (from_fn(|k| (3.0 * (a * before[k] + b * on[k]) - a * all[i - 1][k]) * whole), b * whole)
            },
            |v| (v, 0.0),
        );
        all.push(own);
        next.push(less);
        before = on;
    }
    all.push(match fixed[last] {
        Some(last) => last,
        // Two points alone are a straight step.
        None if last == 1 => before,
        None => from_fn(|k| (2.0 * before[k] - all[last - 1][k]) / (1.0 - next[last - 1])),
    });
    for i in (0..last).rev() {
        all[i] = from_fn(|k| all[i][k] - next[i] * all[i + 1][k]);
    }
    all
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// So many places around a ring, not all as far apart, and their steps.
    fn ring(many: usize) -> (Vec<W3>, Vec<f64>) {
        let turn = |k: usize| TAU / many as f64 * (k as f64 + 0.2 * (k % 2) as f64);
        let at = |k: usize| [2.0 * turn(k % many).cos(), 0.0, 2.0 * turn(k % many).sin()];
        ((0..many).map(at).collect(), (0..many).map(|k| far(at(k), at(k + 1))).collect())
    }

    /// Where the line that `poles` pull into its shape is at one of its knots [de Boor 1978].
    pub fn pulled(poles: &[W3], all: &[f64], at: f64) -> W3 {
        let k = (3..poles.len()).rev().find(|&i| all[i] <= at).unwrap();
        let mut d: Vec<W3> = poles[k - 3..=k].to_vec();
        for r in 1..4 {
            for j in (r..4).rev() {
                let i = j + k - 3;
                let part = (at - all[i]) / (all[i + 4 - r] - all[i]);
                d[j] = from_fn(|c| (1.0 - part) * d[j - 1][c] + part * d[j][c]);
            }
        }
        d[3]
    }

    #[test]
    fn a_line_goes_through_its_points_and_is_round_where_they_are() {
        let (points, steps) = ring(24);
        let line = Smooth::through(points.clone(), steps, &[]);
        assert!((0..24).all(|i| (far(line.half_way(i), [0.0; 3]) - 2.0).abs() < 5e-4));
        // A part of it is pulled into the same shape.
        let part = line.part(5, 24);
        let (poles, knots) = (part.poles(), part.knots());
        assert_eq!((poles.len(), knots.len()), (22, 26));
        assert!(knots[3..23].iter().enumerate().all(|(i, k)| far(pulled(&poles, &knots, *k), points[(5 + i) % 24]) < 1e-8));
        let half = pulled(&poles, &knots, 0.5 * (knots[10] + knots[11]));
        assert!(far(half, line.half_way(12)) < 1e-12);
        assert!(far(part.back().half_way(11), line.half_way(12)) < 1e-12);
    }

    #[test]
    fn a_line_goes_where_it_is_held_as_it_is_told_to() {
        let (points, steps) = ring(24);
        let line = Smooth::through(points.clone(), steps, &[(4, [0.0, 1.0, 0.0])]);
        assert_eq!((line.speed(4), line.tells(4), line.tells(5)), ([0.0, 1.0, 0.0], 2, 1));
        // It counts twice there for what pulls it, and once more for a part that ends there.
        let part = line.part(1, 9);
        let (poles, knots) = (part.poles(), part.knots());
        assert_eq!((poles.len(), knots.len()), (12, 16));
        assert!((1..9).all(|i| far(pulled(&poles, &knots, knots[3..12][i + (i > 3) as usize - 1]), points[i]) < 1e-12 || i == 3));
        let half = pulled(&poles, &knots, 0.5 * (knots[5] + knots[6]));
        assert!(far(half, line.half_way(3)) < 1e-12 && far(half, points[3]) > 0.1);
        assert_eq!(line.part(4, 9).poles().len(), 8);
    }

    #[test]
    fn places_left_out_are_on_the_line_of_the_others() {
        let (points, steps) = ring(24);
        let two: Vec<f64> = steps.chunks(2).map(|s| s[0] + s[1]).collect();
        let told: Vec<usize> = (0..12).map(|k| 2 * k).collect();
        let line = Smooth::through(told.iter().map(|&k| points[k]).collect(), two, &[]).cut(&steps, &told);
        assert!((0..24).all(|k| far(line.points[k], points[k]) < 3e-3 && line.tells(k) == 1 - k % 2));
        // From one that is left out to another it is the same as before.
        let part = line.part(3, 9);
        let (poles, knots) = (part.poles(), part.knots());
        assert_eq!(knots.len(), 11);
        let gone: f64 = steps[3..5].iter().sum();
        assert!(far(pulled(&poles, &knots, gone), line.points[5]) < 1e-12 && far(pulled(&poles, &knots, gone + 0.5 * steps[5]), line.half_way(5)) < 1e-12);
    }

    #[test]
    fn a_line_swings_where_steps_are_not_what_they_should_be() {
        let along = |x: &[f64]| x.iter().map(|x| [*x, 0.1 * x * x, 0.0]).collect::<Vec<W3>>();
        let even = Smooth::through(along(&[0.0, 1.0, 2.0, 3.0, 4.0]), vec![1.0; 4], &[]);
        assert_eq!(even.swings().count(), 0);
        let crumb = Smooth::through(along(&[0.0, 1.0, 1.02, 3.0, 4.0]), vec![1.0; 4], &[]);
        assert!(crumb.swings().any(|i| i == 1));
        // With its ends as they are in a longer one it is a part of that.
        let longer = Smooth::through(along(&[0.0, 1.0, 2.5, 3.0, 4.0, 6.0]), vec![1.0, 1.5, 0.5, 1.0, 2.0], &[]);
        let part = Smooth::through(along(&[1.0, 2.5, 3.0, 4.0]), vec![1.5, 0.5, 1.0], &[(0, longer.speed(1)), (3, longer.speed(4))]);
        assert!((0..3).all(|i| far(part.half_way(i), longer.half_way(i + 1)) < 1e-12));
    }

    #[test]
    fn one_step_over_a_ball_is_a_part_of_a_circle() {
        let ends = [[1.0, 0.0, 0.0], [0.5f64.sqrt(), 0.5, 0.5]];
        assert!((far(Smooth::over(ends, ends).half_way(0), [0.0; 3]) - 1.0).abs() < 1e-4);
        assert!(far(Smooth::over(ends, [[0.0; 3]; 2]).half_way(0), from_fn(|k| 0.5 * (ends[0][k] + ends[1][k]))) < 1e-12);
    }
}
