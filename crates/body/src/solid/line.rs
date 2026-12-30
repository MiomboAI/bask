//! Lines where two surfaces meet: straight ones, parts of circles, and others by
//! as many points as it takes.

use super::surface::{about, across, Round, Surface};
use crate::curve::{nearest, ARC, WIDE};
use crate::wide::{cross, dot, sub, unit, W3};
use std::array::from_fn;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Straight,
    /// Against the clock around an axis.
    Round { middle: W3, axis: W3, radius: f64 },
    /// Straight on from each point to the next.
    Broken(Vec<W3>),
    /// Through points, and which way it goes on at each. In between it is a curve
    /// of the third degree.
    Bent(Vec<(W3, W3)>),
}

impl Line {
    /// The line of `two` surfaces through `points`, which are on both. It goes all
    /// around if the last is the first again. `room` is how narrow the faces beside it
    /// are at both ends: they would not hold a curve that turns away by more than half
    /// of that angle.
    pub fn between(two: [&Surface; 2], points: &[W3], room: [f64; 2], near: f64) -> Line {
        let (from, to) = (points[0], points[points.len() - 1]);
        let on = |p: W3| two.iter().all(|s| s.off(p).abs() <= 2.0 * near);
        let ahead = unit(sub(to, from));
        let beside = |p: &W3| {
            let d = cross(sub(*p, from), ahead);
            dot(d, d).sqrt()
        };
        if from != to && points.iter().all(|p| beside(p) <= near) && points.windows(2).all(|w| on(middle(w))) {
            return Line::Straight;
        }
        let goes = |c: &Line, points: &[W3], wide| c.goes_through(points, wide, near) && points.windows(2).all(|w| on(c.nearest(middle(w))));
        let round = |points: &[W3], wide| circle(points).filter(|c| goes(c, points, wide));
        let found = common(two, points).filter(|c| goes(c, points, PI)).or_else(|| match more(two, points) {
            // The points between stray along both if they hardly cross.
            Some(more) => round(points, PI).or_else(|| round(&more, PI)).or_else(|| bent(two, more, near)),
            // Where they only touch it is known from the points alone.
            None => round(points, WIDE).filter(|_| points.len() >= ARC),
        });
        let steps = [sub(points[1], from), sub(to, points[points.len() - 2])].map(unit);
        let fits = |l: &Line| (0..2).all(|k| dot(l.way([from, to][k], k), steps[k]).clamp(-1.0, 1.0).acos() < 0.5 * room[k]);
        found.filter(fits).unwrap_or_else(|| Line::Broken(points.to_vec()))
    }

    /// Which way a bent one goes on at its end `p`: the first or the last.
    fn way(&self, p: W3, end: usize) -> W3 {
        match self {
            Line::Round { middle, axis, .. } => unit(cross(*axis, sub(p, *middle))),
            Line::Bent(points) => points[end * (points.len() - 1)].1,
            _ => [0.0; 3],
        }
    }

    /// How far it is from `two` surfaces where it is farthest: one that they have not
    /// told, but only its points, is as far from them as the mesh was.
    pub fn off(&self, two: [&Surface; 2]) -> f64 {
        let Line::Broken(points) = self else { return 0.0 };
        points.windows(2).flat_map(|w| two.map(|s| s.off(middle(w)).abs())).fold(0.0, f64::max)
    }

    /// Whether a round one goes through all of `points`, one after the other, in steps of
    /// less than `wide`.
    fn goes_through(&self, points: &[W3], wide: f64, near: f64) -> bool {
        let Line::Round { middle, axis, .. } = self else { return false };
        let on = |p: &W3| {
            let gone = sub(*p, self.nearest(*p));
            dot(gone, gone).sqrt() <= near
        };
        let [x, y] = across(*axis);
        let angle = |p: W3| dot(sub(p, *middle), y).atan2(dot(sub(p, *middle), x));
        let turns = || points.windows(2).map(|w| (angle(w[1]) - angle(w[0])).rem_euclid(TAU));
        points.iter().all(on) && turns().all(|t| t < wide) && turns().sum::<f64>() < TAU + 1e-3
    }

    /// The point of a round one that is nearest to `p`.
    fn nearest(&self, p: W3) -> W3 {
        let Line::Round { middle, axis, radius } = self else { return p };
        let q = sub(p, *middle);
        let along = dot(q, *axis);
        let out = unit(from_fn(|k| q[k] - along * axis[k]));
        from_fn(|k| middle[k] + radius * out[k])
    }
}

/// Where the curve is half way between two of its points.
fn half_way([(a, x), (b, y)]: [(W3, W3); 2]) -> W3 {
    let d = sub(b, a);
    let long = dot(d, d).sqrt();
    from_fn(|k| 0.5 * (a[k] + b[k]) + long * (x[k] - y[k]) / 8.0)
}

fn middle(w: &[W3]) -> W3 {
    from_fn(|k| 0.5 * (w[0][k] + w[1][k]))
}

/// Which way both surfaces go on at `p`, as long as the sine of the angle between
/// them.
fn along([a, b]: [&Surface; 2], p: W3) -> W3 {
    cross(a.up(p), b.up(p))
}

/// The points and one between each two of them, if the surfaces cross all the way.
fn more(two: [&Surface; 2], points: &[W3]) -> Option<Vec<W3>> {
    let crossed = |p: W3| dot(along(two, p), along(two, p)) > 1e-4;
    let mut all = vec![points[0]];
    for w in points.windows(2) {
        let m = meet(two, middle(w));
        // It is not far from where it is looked for.
        let (gone, long) = (sub(m, middle(w)), sub(w[1], w[0]));
        if !crossed(w[0]) || !crossed(w[1]) || !crossed(m) || dot(gone, gone) > 0.1 * dot(long, long) {
            return None;
        }
        all.extend([m, w[1]]);
    }
    Some(all)
}

/// Where both surfaces are, near `p`.
fn meet([a, b]: [&Surface; 2], mut p: W3) -> W3 {
    for _ in 0..8 {
        let (u, v) = (a.up(p), b.up(p));
        let c = dot(u, v);
        let whole = (1.0 - c * c).max(1e-9);
        let (x, y) = (a.off(p), b.off(p));
        let (s, t) = ((x - c * y) / whole, (y - c * x) / whole);
        p = from_fn(|k| p[k] - s * u[k] - t * v[k]);
    }
    p
}

/// The circle nearest to `points` about the axis that both surfaces have, if they have
/// one. A ball has all through its middle, and what is flat all that go straight
/// through it.
fn common(mut two: [&Surface; 2], points: &[W3]) -> Option<Line> {
    two.sort_by_key(|s| matches!(s, Surface::Flat { .. }));
    let Surface::Round(Round { at, .. }) = *two[0] else { return None };
    let axis = two.iter().find_map(|s| match s {
        Surface::Round(r) => Some(r.axis).filter(|_| !r.is_ball()),
        Surface::Flat { up, .. } => Some(*up),
    })?;
    let many = points.len() as f64;
    let [out, along] = points.iter().map(|p| about(at, axis, *p).0).fold([0.0; 2], |m, p| [m[0] + p[0] / many, m[1] + p[1] / many]);
    let turn: f64 = points.windows(2).map(|w| dot(cross(sub(w[0], at), sub(w[1], at)), axis)).sum();
    Some(Line::Round { middle: from_fn(|k| at[k] + along * axis[k]), axis: axis.map(|c| turn.signum() * c), radius: out })
}

/// The circle nearest to `points`, which go around it.
fn circle(points: &[W3]) -> Option<Line> {
    let mean: W3 = from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64);
    // As long as twice the area that they go around.
    let sides = points.iter().zip(points.iter().cycle().skip(1));
    let axis = unit(sides.map(|(a, b)| cross(sub(*a, mean), sub(*b, mean))).fold([0.0; 3], |s, c| from_fn(|k| s[k] + c[k])));
    let [x, y] = across(axis);
    let flat: Vec<[f64; 2]> = points.iter().map(|p| sub(*p, mean)).map(|d| [dot(d, x), dot(d, y)]).collect();
    let (c, radius) = nearest(&flat)?;
    Some(Line::Round { middle: from_fn(|k| mean[k] + c[0] * x[k] + c[1] * y[k]), axis, radius })
}

/// The curve through `points` that stays on both surfaces between them.
fn bent(two: [&Surface; 2], mut points: Vec<W3>, near: f64) -> Option<Line> {
    // It goes ahead at each if it does so at the first.
    let back = dot(along(two, points[0]), sub(points[1], points[0])) < 0.0;
    for _ in 0..6 {
        let all: Vec<(W3, W3)> = points.iter().map(|p| (*p, unit(along(two, *p).map(|c| if back { -c } else { c })))).collect();
        let off = |m: W3| two.iter().any(|s| s.off(m).abs() > near);
        let between: Vec<Option<W3>> = all.windows(2).map(|w| Some(half_way([w[0], w[1]])).filter(|m| off(*m))).collect();
        if between.iter().all(Option::is_none) {
            return Some(Line::Bent(all));
        }
        points = points.iter().zip(between.into_iter().chain([None])).flat_map(|(p, m)| [Some(*p), m.map(|m| meet(two, m))]).flatten().collect();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::surface::{Outline, Round};

    const NEAR: f64 = 1e-5;
    const WIDE: [f64; 2] = [PI, PI];

    fn tube(axis: W3, radius: f64) -> Surface {
        Surface::Round(Round { at: [0.0; 3], axis, outline: Outline::Line { up: [1.0, 0.0], far: radius }, hollow: false })
    }

    fn flat(up: W3) -> Surface {
        Surface::Flat { at: [0.0, 1.0, 0.0], up: unit(up) }
    }

    /// Points around the y axis, as high as `up` has them there.
    fn ring(many: usize, up: impl Fn(f64, f64) -> f64) -> Vec<W3> {
        (0..=many).map(|k| (TAU * (k % many) as f64 / many as f64).sin_cos()).map(|(s, c)| [2.0 * c, up(2.0 * c, 2.0 * s), 2.0 * s]).collect()
    }

    #[test]
    fn a_tube_is_cut_straight_round_and_aslant() {
        let tube = tube([0.0, 1.0, 0.0], 2.0);
        // Straight across there is a circle, against the clock as seen from its axis.
        let Line::Round { middle, axis, radius } = Line::between([&tube, &flat([0.0, 1.0, 0.0])], &ring(12, |_, _| 1.0), WIDE, NEAR) else { panic!("no circle") };
        assert!((middle[1] - 1.0).abs() < 1e-9 && (axis[1] + 1.0).abs() < 1e-9 && (radius - 2.0).abs() < 1e-9);
        // Aslant it is an ellipse, on both all the way.
        let slope = flat([-0.5, 1.0, 0.0]);
        let aslant = ring(12, |x, _| 1.0 + 0.5 * x);
        let Line::Bent(all) = Line::between([&tube, &slope], &aslant, WIDE, NEAR) else { panic!("no curve") };
        for w in all.windows(2) {
            let m = half_way([w[0], w[1]]);
            assert!(tube.off(m).abs() <= NEAR && slope.off(m).abs() <= NEAR);
            assert!(dot(w[0].1, sub(w[1].0, w[0].0)) > 0.0, "it goes ahead");
        }
        // Where it goes over into a soft edge both are round about one axis, and few points are enough.
        let soft = Surface::Round(Round { at: [0.0; 3], axis: [0.0, 1.0, 0.0], outline: Outline::Arc { out: 1.5, along: 1.0, radius: 0.5 }, hollow: false });
        assert_eq!(Line::between([&tube, &soft], &[[2.0, 1.0, 0.0], [0.0, 1.0, -2.0]], WIDE, NEAR), Line::Round { middle: [0.0, 1.0, 0.0], axis: [0.0, 1.0, 0.0], radius: 2.0 });
        // In a face that is a splinter there it has no room.
        assert_eq!(Line::between([&tube, &slope], &aslant[..3], [PI, 0.1], NEAR), Line::Broken(aslant[..3].to_vec()));
        // Along it there is a straight line, whatever is in between.
        let side = Surface::Flat { at: [2.0, 0.0, 0.0], up: [1.0, 0.0, 0.0] };
        assert_eq!(Line::between([&tube, &side], &[[2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [2.0, 5.0, 0.0]], WIDE, NEAR), Line::Straight);
    }

    /// An inlay lies in one plane with what is around it.
    #[test]
    fn a_border_within_a_plane_keeps_its_corners() {
        let plane = flat([0.0, 1.0, 0.0]);
        let square = [[0.0, 1.0, 0.0], [3.0, 1.0, 0.0], [3.0, 1.0, 2.0], [0.0, 1.0, 2.0], [0.0, 1.0, 0.0]];
        let broken = Line::between([&plane, &plane], &square, WIDE, NEAR);
        assert_eq!(broken, Line::Broken(square.to_vec()));
        assert_eq!(broken.off([&plane, &plane]), 0.0);
        assert!(matches!(Line::between([&plane, &plane], &ring(24, |_, _| 1.0), WIDE, NEAR), Line::Round { .. }));
        // A straight step across a tube is within it.
        let (tube, z) = (tube([0.0, 1.0, 0.0], 2.0), 3.75f64.sqrt());
        assert!((Line::Broken(vec![[0.5, 0.0, z], [-0.5, 0.0, z]]).off([&tube, &tube]) - (2.0 - z)).abs() < 1e-9);
    }
}
