//! How the sides of nets go on at their ends, and on their way where what is beyond them
//! changes. Two nets that have a part of a side in common have the same line there only if
//! they agree on that.

use super::grid::Steps;
use super::line::is_straight;
use super::net::Field;
use super::pieces::next;
use super::smooth::{Held, Smooth};
use crate::sides::LONE;
use crate::wide::{dot, far, sub, unit, W3};
use em_base::par;
use std::array::from_fn;
use std::collections::HashMap;

/// So often those that ask each other do so: with each time what they say is ten times nearer
/// to what all of them want.
const ROUNDS: usize = 8;
/// So much, as a part of how fast a line goes at the end of a step, it is off half way.
const HALF_WAY: f64 = 0.125;

/// A side of a field.
struct Side {
    along: Vec<u32>,
    steps: Vec<f64>,
    points: Vec<W3>,
    around: bool,
    /// At its ends and wherever else it does not go as it would by itself.
    held: Held,
}

/// What there is beyond a side of a triangle: a side of a field, at which of its steps, or
/// something that is told, with its number.
#[derive(Copy, Clone, PartialEq)]
enum Beyond {
    Side([usize; 2]),
    Told(u32),
    Nothing,
}

impl Side {
    fn of(steps: &Steps, along: Vec<u32>, long: Vec<f64>, around: bool) -> Side {
        let last = along[along.len() - 1];
        let points = along.iter().copied().chain((!around).then(|| next(last))).map(|s| steps.skin.at(s)).collect();
        let held = if around { vec![] } else { vec![(0, steps.speed(along[0], 0)), (along.len(), steps.speed(last, 1))] };
        Side { along, steps: long, points, around, held }
    }

    fn line(&self) -> Smooth {
        Smooth::through(self.points.clone(), self.steps.clone(), &self.held)
    }

    /// Does it go on at this place?
    fn passes(&self, place: usize) -> bool {
        self.around || (1..self.along.len()).contains(&place)
    }

    /// The sides of triangles that end and begin at a place of it.
    fn at(&self, place: usize) -> [Option<u32>; 2] {
        let many = self.along.len();
        [(place > 0 || self.around).then(|| self.along[(place + many - 1) % many]), (place < many || self.around).then(|| self.along[place % many])]
    }
}

/// The sides of all fields. `told` has a number for what is flat or round beyond them, and
/// which way that looks where a side of one of its triangles begins or, if that is asked for,
/// where it ends.
struct Border<'a, F> {
    steps: &'a Steps<'a>,
    sides: Vec<Side>,
    on: HashMap<u32, [usize; 2]>,
    told: F,
}

impl<F: Fn(u32, bool) -> Option<(u32, W3)>> Border<'_, F> {
    fn beyond(&self, s: u32) -> Beyond {
        let m = self.steps.skin.mate[s as usize];
        match self.on.get(&m) {
            Some(at) => Beyond::Side(*at),
            None => Some(m).filter(|m| *m != LONE).and_then(|m| (self.told)(m, false)).map_or(Beyond::Nothing, |t| Beyond::Told(t.0)),
        }
    }

    /// Which way what is told beyond a side looks where that begins, or at its end.
    fn looks(&self, s: u32, end: bool) -> Option<W3> {
        let m = Some(self.steps.skin.mate[s as usize]).filter(|m| *m != LONE && !self.on.contains_key(m))?;
        (self.told)(m, !end).map(|t| t.1)
    }

    /// Which side goes on beyond the end of this side of a triangle, or its beginning, and at
    /// which of its places that is: it comes from there.
    fn passes(&self, s: u32, end: bool) -> Option<[usize; 2]> {
        let Beyond::Side([o, i]) = self.beyond(s) else { return None };
        let (i, other) = (i + !end as usize, &self.sides[o]);
        other.passes(i).then(|| [o, i % other.points.len()])
    }

    /// Is there something else beyond a side from this place on?
    fn changes(&self, side: &Side, place: usize) -> bool {
        let [Some(a), Some(b)] = side.at(place) else { return true };
        match (self.beyond(a), self.beyond(b)) {
            (Beyond::Side([o, i]), Beyond::Side([p, j])) => o != p || (j + 1) % self.sides[o].along.len() != i,
            (a, b) => a != b,
        }
    }

    /// Where a side is held if all go like that by themselves: at both ends, and on its way
    /// where it would leave what is told, or where another one parts from it that goes on as
    /// well.
    fn held(&self, k: usize, free: &[Smooth]) -> Held {
        let side = &self.sides[k];
        let places: Vec<usize> = (0..side.points.len()).filter(|&i| self.changes(side, i)).collect();
        // What goes straight along something told stays so.
        let along = places.windows(2).filter(|w| w[1] > w[0] + 1 && matches!(self.beyond(side.along[w[0]]), Beyond::Told(_)));
        let straight = along.map(|w| (w, &side.points[w[0]..=w[1]])).filter(|(_, p)| is_straight(p, self.steps.skin.near));
        let ways: HashMap<usize, W3> = straight.flat_map(|(w, p)| [w[0], w[1]].map(|i| (i, unit(sub(p[p.len() - 1], p[0]))))).collect();
        let speed = |&i: &usize| {
            let [a, b] = side.at(i);
            let natural = free[k].speed(i);
            let others = [a.and_then(|s| self.passes(s, true)), b.and_then(|s| self.passes(s, false))].into_iter().flatten().map(|[o, i]| free[o].speed(i).map(|c| -c));
            let all: Vec<W3> = [natural].into_iter().chain(others).collect();
            let mean = from_fn(|c| all.iter().map(|v| v[c]).sum::<f64>() / all.len() as f64);
            let ups = [a.and_then(|s| self.looks(s, true)), b.and_then(|s| self.looks(s, false))];
            let up = unit(ups.into_iter().flatten().fold([0.0; 3], |s, u| from_fn(|k| s[k] + u[k])));
            let speed = ways.get(&i).map_or_else(|| from_fn(|k| mean[k] - dot(mean, up) * up[k]), |way| way.map(|c| dot(mean, *way) * c));
            let long = a.map_or(0.0, |_| side.steps[(i + side.steps.len() - 1) % side.steps.len()]).max(b.map_or(0.0, |_| side.steps[i]));
            (!side.passes(i) || HALF_WAY * long * far(natural, speed) > self.steps.skin.near).then_some((i, speed))
        };
        places.iter().filter_map(speed).collect()
    }
}

/// Let the sides of all fields go on as others do that end or pass there, and stay on what is
/// told beside them.
pub fn agree(steps: &Steps, fields: &mut [Field], told: impl Fn(u32, bool) -> Option<(u32, W3)> + Sync) {
    let own = fields.iter().flat_map(|f| f.sides());
    let sides: Vec<Side> = own.map(|(_, along, long, around)| Side::of(steps, along, long, around)).collect();
    let on = sides.iter().enumerate().flat_map(|(k, side)| side.along.iter().enumerate().map(move |(i, &s)| (s, [k, i]))).collect();
    let border = Border { steps, sides, on, told };
    let free = par::map(border.sides.len(), |k| border.sides[k].line());
    let held = par::map(border.sides.len(), |k| border.held(k, &free));
    // Which end of which side goes on as which other one does at which of its places.
    let ends = border.sides.iter().enumerate().filter(|(_, side)| !side.around);
    let asks: Vec<([usize; 2], [usize; 2])> = ends.flat_map(|(k, side)| {
        let [first, last] = [side.along[0], side.along[side.along.len() - 1]];
        [border.passes(first, false).map(|o| ([k, 0], o)), border.passes(last, true).map(|o| ([k, 1], o))]
    }).flatten().collect();
    let mut asked: Vec<usize> = asks.iter().map(|(_, [o, _])| *o).collect();
    asked.sort_unstable();
    asked.dedup();
    let mut sides = border.sides;
    sides.iter_mut().zip(held).for_each(|(side, held)| side.held = held);
    for _ in 0..ROUNDS {
        let lines: HashMap<usize, Smooth> = asked.iter().copied().zip(par::map(asked.len(), |k| sides[asked[k]].line())).collect();
        for ([k, end], [o, i]) in &asks {
            let held = &mut sides[*k].held;
            let at = end * (held.len() - 1);
            held[at].1 = lines[o].speed(*i).map(|c| -c);
        }
    }
    let mut held = sides.into_iter().map(|s| s.held);
    for f in fields {
        for (which, ..) in f.sides() {
            f.held[which] = held.next().unwrap_or_default();
        }
    }
}

#[cfg(test)]
pub mod tests {
    use crate::body::Body;
    use crate::solid::line::Line;
    use crate::solid::surface::Surface;
    use crate::solid::{Sheet, Solid};
    use crate::wide::{cross, sub, unit, W3};
    use em_base::v3;
    use em_geo::Mesh;

    /// A sheet of steps, each by its corners, over which places are where `at` says: ahead and
    /// to the left, seen from above.
    pub fn sheet(steps: impl Iterator<Item = [[f64; 2]; 4]>, at: impl Fn(f64, f64) -> W3) -> Mesh {
        let mut mesh = Mesh::default();
        let point = |p: W3| v3(p[0] as f32, p[1] as f32, p[2] as f32);
        for step in steps {
            let first = mesh.p.len() as u32;
            for [u, v] in step {
                mesh.p.push(point(at(u, v)));
                mesh.n.push(point(unit(cross(sub(at(u + 1e-4, v), at(u - 1e-4, v)), sub(at(u, v + 1e-4), at(u, v - 1e-4))))));
            }
            mesh.tri.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
        }
        mesh
    }

    /// How many nets, flat faces and straight edges there are, if every edge is on what is on
    /// both sides of it.
    pub fn exact(mesh: &Mesh) -> [usize; 3] {
        let solid = Solid::of(&Body::new(mesh));
        let near = crate::curve::near(solid.size);
        for e in &solid.edges {
            assert!(e.off <= 2.0 * near, "{:?} {}", e.line, e.off / near);
        }
        let count = |is: fn(&Sheet) -> bool| solid.faces.iter().filter(|f| is(&f.sheet)).count();
        [count(|s| matches!(s, Sheet::Net(_))), count(|s| matches!(s, Sheet::Told(Surface::Flat { .. }))), solid.edges.iter().filter(|e| e.line == Line::Straight).count()]
    }

    #[test]
    fn nets_that_meet_where_five_do_have_the_same_edges() {
        let way = |k: usize| (std::f64::consts::TAU * (k % 5) as f64 / 5.0).sin_cos();
        let at = |k: usize, i: usize, j: usize| {
            let ((s, c), (t, d), [i, j]) = (way(k), way(k + 1), [i, j].map(|i| 0.25 * i as f64));
            [i * c + j * d, i * s + j * t]
        };
        let steps = (0..5 * 8 * 8).map(|n| (n / 64, n / 8 % 8, n % 8)).map(|(k, i, j)| [at(k, i, j), at(k, i + 1, j), at(k, i + 1, j + 1), at(k, i, j + 1)]);
        assert_eq!(exact(&sheet(steps, |x, y| [x, 0.3 * (1.3 * x + 0.4).sin() * (y + 0.2 * x).cos(), -y])), [3, 0, 0]);
    }

    #[test]
    fn a_net_beside_something_flat_does_not_leave_it() {
        let at = |i: usize, j: usize| [i, j].map(|i| 0.25 * i as f64 - 2.0);
        let steps = || (0..16 * 16).map(|n| (n / 16, n % 16)).map(|(i, j)| [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
        // A quarter of it is flat, and from there on it rises.
        let high = |u: f64, v: f64| 0.3 * u.max(0.0).powi(2) + 0.2 * v.max(0.0).powi(2);
        assert_eq!(exact(&sheet(steps(), |u, v| [u, high(u, v), -v - 0.3 * u.max(0.0).powi(2)])), [2, 1, 5]);
        // The border of that need not be straight.
        assert_eq!(exact(&sheet(steps(), |u, v| [u + 0.1 * v * v, high(u, v), -v - 0.05 * u * u])), [2, 1, 0]);
    }
}
