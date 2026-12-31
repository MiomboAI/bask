//! Surfaces that a few numbers tell: flat ones, and those that are round about an
//! axis with a line or a part of a circle for their outline. Which is it that goes
//! through some corners of a mesh?

use super::solve::{axes, settled, squares};
use crate::curve::{nearest, P2};
use crate::wide::{cross, dot, plain, sub, unit, W3};
use std::array::from_fn;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Surface {
    /// Through a point, and which way is outside.
    Flat { at: W3, up: W3 },
    Round(Round),
}

/// What is round about the axis through a point. What is solid is within it, or
/// around it if it is `hollow`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Round {
    pub at: W3,
    pub axis: W3,
    pub outline: Outline,
    pub hollow: bool,
}

/// The outline of what is round, by how far points are out from the axis and how
/// far along it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Outline {
    /// All that is so far away, seen the way that it looks: [1, 0] is out from the
    /// axis, and then it is a cylinder.
    Line { up: P2, far: f64 },
    Arc { out: f64, along: f64, radius: f64 },
}

impl Outline {
    /// Those nearest to `places`: a line, if that is not level, and an arc.
    fn through(places: &[P2]) -> impl Iterator<Item = Outline> {
        let arc = nearest(places).map(|([out, along], radius)| Outline::Arc { out, along, radius });
        [line(places), arc].into_iter().flatten()
    }

    /// How far a point is off, and which way it looks there: away from the axis or
    /// from its middle.
    fn seen(&self, [x, y]: P2) -> (f64, P2) {
        match self {
            Outline::Line { up, far } => (x * up[0] + y * up[1] - far, *up),
            Outline::Arc { out, along, radius } => {
                let (x, y) = (x - out, y - along);
                let long = (x * x + y * y).sqrt();
                (long - radius, [x, y].map(|c| c / long.max(1e-30)))
            }
        }
    }
}

/// How far a point is out from an axis and along it, and which way out.
pub fn about(at: W3, axis: W3, p: W3) -> (P2, W3) {
    let q = sub(p, at);
    let along = dot(q, axis);
    let out: W3 = from_fn(|k| q[k] - along * axis[k]);
    let far = dot(out, out).sqrt();
    ([far, along], if far > 0.0 { out.map(|c| c / far) } else { out })
}

/// Two ways across an axis and each other.
pub fn across(axis: W3) -> [W3; 2] {
    let x = unit(cross(axis, if axis[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    [x, cross(axis, x)]
}

impl Surface {
    /// How far outside of it is `p`? Less than 0 on its other side.
    pub fn off(&self, p: W3) -> f64 {
        match self {
            Surface::Flat { at, up } => dot(sub(p, *at), *up),
            Surface::Round(r) => r.seen(p).off,
        }
    }

    /// Which way is outside at `p`?
    pub fn up(&self, p: W3) -> W3 {
        match self {
            Surface::Flat { up, .. } => *up,
            Surface::Round(r) => r.seen(p).up,
        }
    }

    /// A point on it: a pole, if it has one.
    pub fn some(&self) -> W3 {
        match *self {
            Surface::Flat { at, .. } => at,
            Surface::Round(Round { at, axis, outline, .. }) => {
                let [out, along] = match outline {
                    Outline::Line { up, far } => [far / up[0], 0.0],
                    Outline::Arc { out: 0.0, along, radius } => [0.0, along + radius],
                    Outline::Arc { out, along, radius } => [out + radius, along],
                };
                let way = across(axis)[0];
                from_fn(|k| at[k] + out * way[k] + along * axis[k])
            }
        }
    }
}

/// A point as something round has it.
pub struct Seen {
    /// How far out from its axis and along it, and which way out.
    pub place: P2,
    pub out: W3,
    /// How far outside of it, less than 0 on its other side, and which way is outside
    /// there.
    pub off: f64,
    pub up: W3,
}

impl Round {
    pub fn seen(&self, p: W3) -> Seen {
        let (place, out) = about(self.at, self.axis, p);
        let (off, looks) = self.outline.seen(place);
        let side = if self.hollow { -1.0 } else { 1.0 };
        Seen { place, out, off: side * off, up: from_fn(|k| side * (looks[0] * out[k] + looks[1] * self.axis[k])) }
    }

    /// Does it look about where a mesh does with a corner there? The normals of a mesh
    /// are not exact beside its edges, and where a cone ends it looks every way.
    pub fn looks(&self, corner: &Seen, up: W3, near: f64) -> bool {
        matches!(self.outline, Outline::Line { .. }) && corner.place[0] <= near || dot(corner.up, up) > 0.9
    }

    /// Is it round about every axis through its middle?
    pub fn is_ball(&self) -> bool {
        matches!(self.outline, Outline::Arc { out: 0.0, .. })
    }

    /// Is it no farther around it from one to the other than a mesh goes with one of
    /// its faces? What spans more has its corners on it by chance.
    pub fn is_step(&self, from: &Seen, to: &Seen) -> bool {
        let around = dot(from.out, to.out) > 0.9;
        match self.outline {
            // There is no way around a cone where it ends.
            Outline::Line { .. } => around || to.place[0] < 1e-2 * from.place[0],
            // The axis of a ball could be any.
            Outline::Arc { .. } => (around || self.is_ball()) && dot(from.up, to.up) > 0.9,
        }
    }

    /// Have both a line for their outline, or both a part of a circle?
    pub fn is_like(&self, other: &Round) -> bool {
        matches!((self.outline, other.outline), (Outline::Line { .. }, Outline::Line { .. }) | (Outline::Arc { .. }, Outline::Arc { .. }))
    }

    /// Those that go through all of `corners`, which are places and the way that a
    /// surface looks there, the simplest first; `None` if anything could, since they
    /// are all but flat. `sides` are the middles of the faces between them and the ways
    /// that these look, and `near` is how far one may be off.
    pub fn through(corners: &[(W3, W3)], sides: &[(W3, W3)], near: f64) -> Option<Vec<Round>> {
        let (middle, size) = reach(corners.iter().map(|c| c.0));
        let points: Vec<W3> = corners.iter().map(|c| sub(c.0, middle).map(|v| v / size)).collect();
        let (_, ways) = axes(squares(points.iter().copied()));
        let bow = size * points.iter().map(|p| dot(*p, ways[0]).abs()).fold(0.0, f64::max);
        if bow < 8.0 * near {
            return None;
        }
        let sides: Vec<(W3, W3)> = sides.iter().map(|s| (sub(s.0, middle).map(|v| v / size), s.1)).collect();
        let places = |(at, axis): (W3, W3)| points.iter().map(|p| about(at, axis, *p).0).collect::<Vec<P2>>();
        let straight = [upright(&points, &sides), leaning(&sides)].into_iter().flatten().filter_map(|a| Some((a, line(&places(a))?)));
        let turned = turned(&points, corners).into_iter().flat_map(|a| {
            Outline::through(&places(a)).map(move |outline| (a, outline))
        });
        let through = |((at, axis), outline)| {
            let first = Round { at, axis, outline, hollow: false }.scaled(size, middle);
            let within = |far: f64| corners.iter().all(|c| first.seen(c.0).off.abs() <= far);
            let best = if within(near) { first.facing(corners, near) } else { Some(first).filter(|_| within(5.0 * near))?.settled(corners, near) };
            let on = |c: &(W3, W3)| {
                let s = best.seen(c.0);
                s.off.abs() <= near && best.looks(&s, c.1, near)
            };
            corners.iter().all(on).then_some(best)
        };
        Some(straight.chain(turned).filter_map(through).collect())
    }

    /// Axes about which something with these `corners` may have been turned.
    pub fn axes(corners: &[(W3, W3)]) -> Vec<(W3, W3)> {
        let (middle, size) = reach(corners.iter().map(|c| c.0));
        let points: Vec<W3> = corners.iter().map(|c| sub(c.0, middle).map(|v| v / size)).collect();
        turned(&points, corners).into_iter().map(|(at, axis)| (from_fn(|k| size * at[k] + middle[k]), axis)).collect()
    }

    /// Those about the same axis that are nearest to all `corners`.
    pub fn others(&self, corners: &[(W3, W3)], near: f64) -> Vec<Round> {
        let places: Vec<P2> = corners.iter().map(|c| about(self.at, self.axis, c.0).0).collect();
        Outline::through(&places).map(|outline| Round { outline, ..*self }.facing(corners, near)).collect()
    }

    /// The same about one axis, with which all of them together are nearest to the corners
    /// that each has.
    pub fn about_one(mut all: Vec<(Round, Vec<(W3, W3)>)>, near: f64) -> Vec<Round> {
        let (middle, size) = reach(all.iter().flat_map(|(_, corners)| corners).map(|c| c.0));
        let points: Vec<(usize, W3)> = all.iter().enumerate().flat_map(|(k, (_, corners))| corners.iter().map(move |c| (k, sub(c.0, middle).map(|v| v / size)))).collect();
        let moved = |r: &Round, by: &[f64; 6]| r.moved(&from_fn(|i| by.get(i).copied().unwrap_or(0.0)));
        // About a better axis their outlines are better, and so is the next.
        for _ in 0..2 {
            let own: Vec<Round> = all.iter().map(|(s, _)| s.scaled(1.0 / size, middle.map(|c| -c / size))).collect();
            let off = |r: &Round, (k, p): &(usize, W3)| {
                let (off, slopes) = Round { outline: own[*k].outline, ..*r }.slopes(p);
                (off, from_fn(|i| slopes[i]))
            };
            let best = settled(own[0], &points, off, moved).scaled(size, middle);
            for (s, corners) in &mut all {
                *s = best.others(corners, near).into_iter().find(|o| o.is_like(s)).unwrap_or(*s);
            }
        }
        all.into_iter().map(|(s, _)| s).collect()
    }

    /// The same moved a little, to where it is nearest to all `corners`.
    pub fn settled(self, corners: &[(W3, W3)], near: f64) -> Round {
        let (middle, size) = reach(corners.iter().map(|c| c.0));
        let points: Vec<W3> = corners.iter().map(|c| sub(c.0, middle).map(|v| v / size)).collect();
        let first = self.scaled(1.0 / size, middle.map(|c| -c / size));
        let best = settled(first, &points, Round::slopes, Round::moved);
        // An axis that is all but along one of the three is along it, and all else is where
        // it is best then.
        let straight = Some(plain(best.axis)).filter(|a| *a != best.axis).map(|axis| {
            let held = |r: &Round, p: &W3| {
                let (off, mut slopes) = r.slopes(p);
                slopes[3..6].fill(0.0);
                (off, slopes)
            };
            settled(Round { axis, ..best }, &points, held, Round::moved)
        });
        let within = |s: &Round| points.iter().all(|p| s.seen(*p).off.abs() * size <= near);
        straight.filter(within).unwrap_or(best).scaled(size, middle).facing(corners, near)
    }

    /// How far outside of it `p` is, and how much farther with each number that
    /// `moved` takes.
    fn slopes(&self, p: &W3) -> (f64, [f64; 9]) {
        let ([x, y], out) = about(self.at, self.axis, *p);
        let (off, [a, b]) = self.outline.seen([x, y]);
        let up: W3 = from_fn(|k| a * out[k] + b * self.axis[k]);
        // What the point does if all turns about the place that this is told from.
        let turn = b * x - a * y;
        let own = match self.outline {
            Outline::Line { .. } => [-turn, -1.0, 0.0],
            Outline::Arc { .. } => [-a, -b, -1.0],
        };
        (off, [-up[0], -up[1], -up[2], turn * out[0], turn * out[1], turn * out[2], own[0], own[1], own[2]])
    }

    /// The same with its place, its axis and the numbers of its outline changed by
    /// so much, of which none is more than a little.
    fn moved(&self, by: &[f64; 9]) -> Round {
        let outline = match self.outline {
            Outline::Line { up: [x, y], far } => {
                let [x, y] = [x - by[6] * y, y + by[6] * x];
                let long = (x * x + y * y).sqrt();
                Outline::Line { up: [x / long, y / long], far: far + by[7] }
            }
            Outline::Arc { out, along, radius } => Outline::Arc { out: out + by[6], along: along + by[7], radius: radius + by[8] },
        };
        Round { at: from_fn(|k| self.at[k] + by[k]), axis: unit(from_fn(|k| self.axis[k] + by[3 + k])), outline, hollow: self.hollow }
    }

    /// The same with its outside where most of `corners` look, and by simpler
    /// numbers if all of them are on that as well: with an axis along one of the
    /// three, a wall that does not lean, a ball about its middle.
    fn facing(self, corners: &[(W3, W3)], near: f64) -> Round {
        let within = corners.iter().map(|c| dot(self.seen(c.0).up, c.1)).sum::<f64>() < 0.0;
        let best = Round { hollow: self.hollow != within, ..self };
        let axis = plain(best.axis);
        let simple = match best.outline {
            Outline::Line { .. } => {
                let far = corners.iter().map(|c| about(best.at, axis, c.0).0[0]).sum::<f64>() / corners.len() as f64;
                Round { axis, outline: Outline::Line { up: [1.0, 0.0], far }, ..best }
            }
            Outline::Arc { along, radius, .. } => {
                let middle = from_fn(|k| best.at[k] + along * axis[k]);
                Round { at: middle, axis: [0.0, 1.0, 0.0], outline: Outline::Arc { out: 0.0, along: 0.0, radius }, ..best }
            }
        };
        let straight = Round { axis, ..best };
        [simple, straight].into_iter().find(|s| corners.iter().all(|c| s.seen(c.0).off.abs() <= near)).unwrap_or(best)
    }

    /// So many times as large, and then moved.
    fn scaled(self, size: f64, by: W3) -> Round {
        let outline = match self.outline {
            Outline::Line { up, far } => Outline::Line { up, far: size * far },
            Outline::Arc { out, along, radius } => Outline::Arc { out: size * out, along: size * along, radius: size * radius },
        };
        Round { at: from_fn(|k| size * self.at[k] + by[k]), outline, ..self }
    }
}

/// The middle of `points`, and how far the farthest is from there.
fn reach(points: impl Iterator<Item = W3> + Clone) -> (W3, f64) {
    let (n, sum) = points.clone().fold((0.0, [0.0; 3]), |(n, s), p| (n + 1.0, from_fn(|k| s[k] + p[k])));
    let middle = sum.map(|c| c / n);
    (middle, points.map(|p| sub(p, middle)).fold(0.0, |s: f64, d| s.max(dot(d, d))).sqrt().max(1e-30))
}

/// The axis of something upright, whose faces all look across it.
fn upright(points: &[W3], sides: &[(W3, W3)]) -> Option<(W3, W3)> {
    let (sizes, ways) = axes(squares(sides.iter().map(|s| s.1)));
    let axis = Some(ways[0]).filter(|_| sizes[1] > 1e-6)?;
    let [x, y] = across(axis);
    let (middle, _) = nearest(&points.iter().map(|p| [dot(*p, x), dot(*p, y)]).collect::<Vec<_>>())?;
    Some((from_fn(|k| middle[0] * x[k] + middle[1] * y[k]), axis))
}

/// The axis of something whose faces all lean alike, and look away from it out of
/// their middles.
fn leaning(sides: &[(W3, W3)]) -> Option<(W3, W3)> {
    let mean: W3 = from_fn(|k| sides.iter().map(|s| s.1[k]).sum::<f64>() / sides.len() as f64);
    let (sizes, ways) = axes(squares(sides.iter().map(|s| sub(s.1, mean))));
    // Hardly any of a turn is seen from the side if it is all but level.
    let axis = Some(ways[0]).filter(|_| sizes[1] > 1e-9)?;
    let [x, y] = across(axis);
    // Where the lines meet, seen along the axis: by how far it is beside each.
    let beside = sides.iter().map(|(p, n)| {
        let (c, s) = (dot(*n, y), -dot(*n, x));
        let long = c.hypot(s).max(1e-30);
        [c / long, s / long, (dot(*p, x) * c + dot(*p, y) * s) / long]
    });
    let m = squares(beside);
    let whole = m[0][0] * m[1][1] - m[0][1] * m[0][1];
    let (a, b) = ((m[0][2] * m[1][1] - m[1][2] * m[0][1]) / whole, (m[1][2] * m[0][0] - m[0][2] * m[0][1]) / whole);
    Some((from_fn(|k| a * x[k] + b * y[k]), axis)).filter(|_| whole > 1e-9)
}

/// Axes that the lines on which a surface looks out of its corners all meet, as
/// they do if it is round about that axis [Pottmann and Randrup 1998].
fn turned(points: &[W3], corners: &[(W3, W3)]) -> Vec<(W3, W3)> {
    let lines = points.iter().zip(corners).map(|(p, (_, n))| {
        let m = cross(*p, *n);
        [m[0], m[1], m[2], n[0], n[1], n[2]]
    });
    let (sizes, ways) = axes(squares(lines));
    let free = sizes.iter().take_while(|s| **s < 1e-5 * sizes[5]).count().min(2);
    let axis = |v: &[f64; 6]| {
        let (a, b) = ([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
        let long = dot(a, a);
        // What only shifts has no axis.
        (long > 1e-6).then(|| (cross(a, b).map(|c| c / long), unit(a)))
    };
    ways[..free].iter().filter_map(axis).collect()
}

/// The line nearest to `places`, if it is not level.
fn line(places: &[P2]) -> Option<Outline> {
    let n = places.len() as f64;
    let mean = places.iter().fold([0.0; 2], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n]);
    let (_, ways) = axes(squares(places.iter().map(|p| [p[0] - mean[0], p[1] - mean[1]])));
    let [c, s] = ways[0].map(|v| if ways[0][0] < 0.0 { -v } else { v });
    (c > 1e-3).then(|| Outline::Line { up: [c, s], far: mean[0] * c + mean[1] * s })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEAR: f64 = 1e-6;

    /// A patch of something round about a leaning axis: rows by where they are out
    /// and along, and which way they look.
    fn patch(rows: &[[f64; 4]], from: f64, step: f64, many: usize) -> Vec<(W3, W3)> {
        let axis = unit([0.3, 1.0, -0.2]);
        let [x, y] = across(axis);
        let turn = |k: usize| (from + step * k as f64).sin_cos();
        let one = |[out, along, a, b]: [f64; 4], (s, c): (f64, f64)| {
            let way: W3 = from_fn(|k| c * x[k] + s * y[k]);
            (from_fn(|k| [5.0, -2.0, 1.0][k] + out * way[k] + along * axis[k]), unit(from_fn(|k| a * way[k] + b * axis[k])))
        };
        rows.iter().flat_map(|r| (0..many).map(move |k| one(*r, turn(k)))).collect()
    }

    fn found(corners: &[(W3, W3)], sides: &[(W3, W3)]) -> Outline {
        let all = Round::through(corners, sides, NEAR).unwrap();
        if let Some(Round { outline, hollow: false, .. }) = all.first() { *outline } else { panic!("{all:?}") }
    }

    #[test]
    fn what_is_round_is_found_from_a_small_patch() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-4;
        let leans = |o: Outline, angle: f64| matches!(o, Outline::Line { up, .. } if close(up[1].abs().atan2(up[0]), angle));
        assert!(leans(found(&patch(&[[2.0, 0.0, 1.0, 0.0], [2.0, 3.0, 1.0, 0.0]], 0.4, 0.1, 4), &[]), 0.0));
        assert!(leans(found(&patch(&[[2.0, 0.0, 2.0, 1.0], [1.0, 2.0, 2.0, 1.0]], 0.4, 0.1, 4), &[]), 0.5f64.atan()));
        let rows = |radius: f64, out: f64| [0.2f64, 0.35, 0.5].map(|a| [out + radius * a.cos(), radius * a.sin(), a.cos(), a.sin()]);
        let ball = found(&patch(&rows(3.0, 0.0), 0.4, 0.1, 4), &[]);
        assert!(matches!(ball, Outline::Arc { out: 0.0, radius, .. } if close(radius, 3.0)), "{ball:?}");
        let ring = found(&patch(&rows(0.5, 3.0), 0.4, 0.1, 4), &[]);
        assert!(matches!(ring, Outline::Arc { out, radius, .. } if close(out, 3.0) && close(radius, 0.5)), "{ring:?}");
    }

    /// Strips between two rows, whose corners look a little up and down since the
    /// mesh has made its edges soft.
    #[test]
    fn a_strip_is_told_by_its_faces_where_its_corners_mislead() {
        let strip = patch(&[[2.0, 0.0, 1.0, -0.1], [2.0, 9.0, 1.0, 0.1]], 0.4, 0.2, 4);
        let sides = patch(&[[2.0 * 0.1f64.cos(), 4.5, 1.0, 0.0]], 0.5, 0.2, 3);
        assert!(matches!(found(&strip, &sides), Outline::Line { up: [1.0, 0.0], far } if (far - 2.0).abs() < 1e-5));
        // So is one that is so narrow that its corners all but look away from one point.
        let narrow = patch(&[[2.0, 0.0, 1.0, 0.2], [1.999, 0.002, 1.0, 0.7]], 0.4, 0.1, 4);
        let sides = patch(&[[1.9995 * 0.05f64.cos(), 0.001, 2.0, 1.0]], 0.45, 0.1, 3);
        assert!(matches!(found(&narrow, &sides), Outline::Line { up, .. } if (up[1].abs().atan2(up[0]) - 0.5f64.atan()).abs() < 1e-4));
    }

    /// Told from a place far up its axis a leaning one still goes through what is upright,
    /// but there is one through the same corners that does not lean.
    #[test]
    fn an_axis_that_hardly_leans_is_straight() {
        let leaning = Round { at: [1e-4, 100.0, 0.0], axis: unit([1e-6, 1.0, 0.0]), outline: Outline::Line { up: [1.0, 0.0], far: 2.0 }, hollow: false };
        let corners: Vec<(W3, W3)> = (0..24).map(|k| (0.5 * k as f64).sin_cos()).map(|(s, c)| ([2.0 * c + 1e-6 * s, s, 2.0 * s], [c, 0.0, s])).collect();
        let found = leaning.settled(&corners, 1e-5);
        assert_eq!(found.axis, [0.0, 1.0, 0.0]);
        assert!(corners.iter().all(|c| found.seen(c.0).off.abs() < 1e-5));
    }

    #[test]
    fn a_saddle_is_not_round() {
        let corners: Vec<(W3, W3)> = (0..16).map(|k| [(k % 4) as f64 * 0.2, (k / 4) as f64 * 0.2]).map(|[x, y]| ([x, x * x - y * y * y, y], unit([-2.0 * x, 1.0, 3.0 * y * y]))).collect();
        assert_eq!(Round::through(&corners, &[], NEAR), Some(vec![]));
    }
}
