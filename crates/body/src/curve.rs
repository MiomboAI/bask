//! Lines in the plane: of the many points of an outline as few steps as tell it,
//! straight ones and parts of circles.

use std::f64::consts::{PI, TAU};

pub type P2 = [f64; 2];

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    Circle { middle: P2, radius: f64 },
    Path { from: P2, steps: Vec<Step>, closed: bool },
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Step {
    pub to: P2,
    /// So far it goes around the middle of its circle, radians, against the clock
    /// if above 0; a straight one does not.
    pub turn: f64,
}

/// So far may a point be from the line that stands for it, cm: a thousandth of a
/// millimetre.
pub const NEAR: f64 = 1e-4;
/// Single precision tells a place on a thing to this part of its size.
const SINGLE: f64 = 2e-7;

/// The same for a straight line, for one on a thing that is so large. Of what is
/// larger than a room nobody can say as much as a thousandth of a millimetre.
pub fn near(size: f64) -> f64 {
    (1e-6 * size).clamp(1e-5, NEAR.max(SINGLE * size))
}

/// Corners that make an arc of what lies between them. Fewer are on one circle
/// by chance: those of a flat hump are.
pub const ARC: usize = 5;
/// Two neighbours on a circle are not further apart than this, as seen from its
/// middle. So a nut stays a nut.
pub const WIDE: f64 = PI / 6.0 + 1e-3;
/// Nor is one step of an arc a larger part of it than this. A long straight side
/// behind a few short ones would be on a circle with them by its two ends.
const SHARE: f64 = 0.4;

impl Curve {
    /// The one that goes through `points`, which are `near` to where they should be,
    /// and back to the first if it is `closed`. None if there is nothing between them.
    pub fn through(points: &[P2], closed: bool, near: f64) -> Option<Curve> {
        let corners = corners(points, closed, near);
        let near = near.max(NEAR);
        if corners.len() < 2 + closed as usize || closed && thickness(&corners).abs() < near {
            return None;
        }
        if closed {
            if let Some((middle, radius)) = circle(&corners, near).filter(|c| around(&corners, c.0).is_some_and(|t| (TAU - t.abs()) < WIDE)) {
                return Some(Curve::Circle { middle, radius });
            }
        }
        let mut all = corners;
        if closed {
            // It begins anywhere, maybe within an arc. Behind an arc, or a few
            // straight steps on, is the end of one.
            let twice = [&all[..], &all[..]].concat();
            let (mut at, mut straight) = (0, 0);
            while straight + 1 < ARC && at < all.len() {
                let (next, turn) = step(&twice[at..at + all.len()], near);
                at += next;
                straight = if turn == 0.0 { straight + 1 } else { ARC };
            }
            let n = all.len();
            all.rotate_left(at % n);
            all.push(all[0]);
        }
        let (mut at, mut steps) = (0, vec![]);
        while at + 1 < all.len() {
            let (next, turn) = step(&all[at..], near);
            at += next;
            steps.push(Step { to: all[at], turn });
        }
        Some(Curve::Path { from: all[0], steps, closed })
    }

    /// Points that a box around it has to hold.
    pub fn reach(&self) -> Vec<P2> {
        match self {
            Curve::Circle { middle: [x, y], radius: r } => vec![[x - r, y - r], [x + r, y + r]],
            Curve::Path { from, steps, .. } => {
                let mut out = vec![*from];
                let mut at = *from;
                for s in steps {
                    if let Some((middle, radius)) = s.circle(at) {
                        // Where it runs along one of the two directions.
                        let begin = angle(middle, at);
                        let (lo, hi) = (begin.min(begin + s.turn), begin.max(begin + s.turn));
                        let quarters = (lo / (PI / 2.0)).ceil() as i32..=(hi / (PI / 2.0)).floor() as i32;
                        out.extend(quarters.map(|k| k as f64 * PI / 2.0).map(|a| [middle[0] + radius * a.cos(), middle[1] + radius * a.sin()]));
                    }
                    out.push(s.to);
                    at = s.to;
                }
                out
            }
        }
    }
}

impl Step {
    /// Middle and radius of the circle that a step from `from` is a part of.
    pub fn circle(&self, from: P2) -> Option<(P2, f64)> {
        if self.turn == 0.0 {
            return None;
        }
        let (x, y) = (self.to[0] - from[0], self.to[1] - from[1]);
        // The middle is to the left of a step that turns to the left.
        let far = 0.5 / (0.5 * self.turn).tan();
        let middle = [from[0] + 0.5 * x - y * far, from[1] + 0.5 * y + x * far];
        Some((middle, distance(middle, from)))
    }
}

/// How thick what lies within `corners` is, on the mean along it; below 0 if they go
/// around it with the clock.
pub fn thickness(corners: &[P2]) -> f64 {
    let sides = || corners.iter().zip(corners.iter().cycle().skip(1));
    let twice = sides().map(|(a, b)| (a[0] - corners[0][0]) * (b[1] - corners[0][1]) - (a[1] - corners[0][1]) * (b[0] - corners[0][0])).sum::<f64>();
    2.0 * twice / sides().map(|(a, b)| distance(*a, *b)).sum::<f64>()
}

fn distance(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn angle(middle: P2, p: P2) -> f64 {
    (p[1] - middle[1]).atan2(p[0] - middle[0])
}

/// The next step from the first of `corners`: how many of them it takes, and how
/// far it turns.
fn step(corners: &[P2], near: f64) -> (usize, f64) {
    arc(corners, 0, near).or_else(|| arc(corners, 1, near)).unwrap_or((1, 0.0))
}

/// The arc that has all corners from `first` on, as far as it goes. Where a
/// line cuts it off between two corners, that point is not on the circle but on
/// the side between them: one such may stand before `first`, and one at the end.
fn arc(corners: &[P2], first: usize, near: f64) -> Option<(usize, f64)> {
    let run = |end: usize| {
        let of = &corners[first..end];
        let (middle, radius) = circle(of, near)?;
        let turn = around(of, middle)?;
        let widest = of.windows(2).filter_map(|w| around(w, middle)).fold(0.0, |m: f64, t| m.max(t.abs()));
        (widest <= SHARE * turn.abs()).then_some((end, middle, radius, turn, widest))
    };
    let (end, middle, radius, turn, widest) = (first + ARC..=corners.len()).map_while(run).last()?;
    let deep = radius * (1.0 - (0.5 * widest).cos()) + near;
    // How much further it goes with one more on this side of it.
    let more = |side: &[P2], off: P2| around(side, middle).filter(|t| t * turn > 0.0 && t.abs() < 1.01 * widest && (radius - distance(off, middle)).abs() <= deep);
    let before = if first == 1 { more(&corners[..2], corners[0])? } else { 0.0 };
    let behind = corners.get(end).and_then(|p| more(&corners[end - 1..=end], *p));
    let turn = before + turn + behind.unwrap_or(0.0);
    (turn.abs() < TAU - WIDE).then_some((end - 1 + behind.is_some() as usize, turn))
}

/// The circle through `points`, if all of them are on one.
fn circle(points: &[P2], near: f64) -> Option<(P2, f64)> {
    let (middle, radius) = nearest(points).filter(|_| points.len() >= ARC)?;
    points.iter().all(|p| (distance(*p, middle) - radius).abs() <= near).then_some((middle, radius))
}

/// The circle that is nearest to `points`, by the least squares [Kasa 1976].
pub fn nearest(points: &[P2]) -> Option<(P2, f64)> {
    let n = points.len() as f64;
    let mean = points.iter().fold([0.0; 2], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n]);
    let (mut xx, mut xy, mut yy, mut xr, mut yr, mut rr) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
        let r = x * x + y * y;
        (xx, xy, yy) = (xx + x * x, xy + x * y, yy + y * y);
        (xr, yr, rr) = (xr + x * r, yr + y * r, rr + r);
    }
    let whole = xx * yy - xy * xy;
    if whole <= 1e-18 * rr * rr {
        return None;
    }
    let (x, y) = (0.5 * (xr * yy - yr * xy) / whole, 0.5 * (yr * xx - xr * xy) / whole);
    Some(([mean[0] + x, mean[1] + y], (x * x + y * y + rr / n).sqrt()))
}

/// How far `points` go around `middle` from the first to the last, if they do
/// that in one direction and in steps that are small enough.
fn around(points: &[P2], middle: P2) -> Option<f64> {
    let mut whole = 0.0;
    for w in points.windows(2) {
        let turn = (angle(middle, w[1]) - angle(middle, w[0]) + PI).rem_euclid(TAU) - PI;
        if turn == 0.0 || turn * whole < 0.0 || turn.abs() > WIDE {
            return None;
        }
        whole += turn;
    }
    Some(whole)
}

/// Those of `points` at which the line through them has a corner. Those between
/// are as good as on it.
fn corners(points: &[P2], closed: bool, near: f64) -> Vec<P2> {
    if !closed {
        return thinned(points, near);
    }
    // The first may be anywhere on a straight line; the second that is found is
    // a corner.
    let once = [points, &points[..1]].concat();
    let Some(second) = thinned(&once, near).get(1).copied().filter(|p| *p != points[0]) else { return vec![] };
    let at = points.iter().position(|p| *p == second).expect("it is one of them");
    let round = [&points[at..], &points[..=at]].concat();
    let mut all = thinned(&round, near);
    all.pop();
    all
}

/// From the first to the last, with as few between as may be: from each as far
/// as a straight line can go that has all it passes near it [Zhao & Saalfeld
/// 1997].
fn thinned(points: &[P2], near: f64) -> Vec<P2> {
    let cross = |a: P2, b: P2| a[0] * b[1] - a[1] * b[0];
    let mut out = vec![points[0]];
    let mut last = points[0];
    // The directions in between which the line may go on.
    let mut sleeve: Option<[P2; 2]> = None;
    for &p in &points[1..] {
        let mut from = *out.last().expect("the first is there");
        let to = |from: P2| [p[0] - from[0], p[1] - from[1]];
        if sleeve.is_some_and(|[right, left]| cross(right, to(from)) < 0.0 || cross(to(from), left) < 0.0) {
            out.push(last);
            from = last;
            sleeve = None;
        }
        let d = to(from);
        let long = d[0].hypot(d[1]);
        if long <= near {
            continue;
        }
        let side = [-d[1] * near / long, d[0] * near / long];
        let own = [[d[0] - side[0], d[1] - side[1]], [d[0] + side[0], d[1] + side[1]]];
        sleeve = Some(sleeve.map_or(own, |[right, left]| [if cross(right, own[0]) > 0.0 { own[0] } else { right }, if cross(own[1], left) > 0.0 { own[1] } else { left }]));
        last = p;
    }
    if out.last() != Some(&last) {
        out.push(last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of the shapes here every corner is where it should be.
    const FINE: f64 = 1e-5;

    /// Corners of a circle or of a part of it.
    fn round(middle: P2, radius: f64, from: f64, turn: f64, steps: usize) -> Vec<P2> {
        (0..=steps).map(|k| from + turn * k as f64 / steps as f64).map(|a| [middle[0] + radius * a.cos(), middle[1] + radius * a.sin()]).collect()
    }

    /// With a point somewhere between any two, as a cut through triangles has them.
    fn halved(points: &[P2]) -> Vec<P2> {
        let n = points.len();
        (0..n).flat_map(|i| [points[i], [0.3 * points[i][0] + 0.7 * points[(i + 1) % n][0], 0.3 * points[i][1] + 0.7 * points[(i + 1) % n][1]]]).collect()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn a_round_hole_is_a_circle_and_a_nut_is_none() {
        let mut hole = round([3.0, -2.0], 0.45, 0.2, -TAU, 24);
        hole.pop();
        let mut points = halved(&hole);
        points.rotate_left(7);
        let Some(Curve::Circle { middle, radius }) = Curve::through(&points, true, FINE) else { panic!("it is round") };
        assert!(close(middle[0], 3.0) && close(middle[1], -2.0) && close(radius, 0.45), "{middle:?} {radius}");
        let mut nut = round([0.0, 0.0], 1.0, 0.0, TAU, 6);
        nut.pop();
        let Some(Curve::Path { steps, closed: true, .. }) = Curve::through(&halved(&nut), true, FINE) else { panic!("it has corners") };
        assert!(steps.len() == 6 && steps.iter().all(|s| s.turn == 0.0), "{steps:?}");
    }

    /// Single precision has no place on it to a thousandth of a millimetre.
    #[test]
    fn a_hole_in_something_as_large_as_a_street_is_a_circle() {
        let hole: Vec<P2> = round([9000.0, -4000.0], 1500.0, 0.0, TAU, 96)[..96].iter().map(|p| p.map(|c| c as f32 as f64)).collect();
        let Some(Curve::Circle { radius, .. }) = Curve::through(&hole, true, near(20_000.0)) else { panic!("it is round") };
        assert!((radius - 1500.0).abs() < 1e-3, "{radius}");
        assert_eq!([1.0, 500.0].map(near), [1e-5, NEAR], "what is no larger than a room is told to a thousandth of a millimetre");
    }

    #[test]
    fn a_rounded_plate_is_four_lines_and_four_arcs_wherever_it_begins() {
        let corner = |x: f64, y: f64, from: f64| round([x, y], 0.5, from, PI / 2.0, 8);
        let plate = [corner(4.0, 2.0, 0.0), corner(-4.0, 2.0, PI / 2.0), corner(-4.0, -2.0, PI), corner(4.0, -2.0, 1.5 * PI)].concat();
        let points = halved(&plate);
        for at in 0..points.len() {
            let mut points = points.clone();
            points.rotate_left(at);
            let curve = Curve::through(&points, true, FINE).unwrap();
            let Curve::Path { from, steps, .. } = &curve else { panic!("it is no circle") };
            let arcs: Vec<&Step> = steps.iter().filter(|s| s.turn != 0.0).collect();
            assert!(steps.len() == 8 && arcs.len() == 4 && arcs.iter().all(|s| close(s.turn, PI / 2.0)), "from {at}: {steps:?}");
            assert_eq!(steps.last().unwrap().to, *from);
            let reach = curve.reach();
            assert!(close(reach.iter().fold(0.0, |m, p| p[0].max(m)), 4.5) && close(reach.iter().fold(0.0, |m, p| p[1].min(m)), -2.5));
        }
    }

    #[test]
    fn an_arc_past_half_the_circle_keeps_its_middle_and_a_hump_its_corners() {
        // A shaft with a flat side.
        let shaft = round([1.0, 0.0], 2.0, 0.7, TAU - 1.4, 40);
        let Some(Curve::Path { from, steps, .. }) = Curve::through(&shaft, true, FINE) else { panic!("it has a flat side") };
        let mut at = from;
        for s in &steps {
            if let Some((middle, radius)) = s.circle(at) {
                assert!(close(s.turn, TAU - 1.4) && close(middle[0], 1.0) && close(middle[1], 0.0) && close(radius, 2.0), "{s:?}: {middle:?} {radius}");
            }
            at = s.to;
        }
        assert_eq!(steps.len(), 2);
        // Four corners that are on one circle.
        let hump = [[-9.0, 0.0], [-3.0, 0.0], [-1.0, 0.4], [1.0, 0.4], [3.0, 0.0], [9.0, 0.0], [9.0, -5.0], [-9.0, -5.0]];
        let straight = |points: &[P2]| matches!(Curve::through(points, true, FINE), Some(Curve::Path { steps, .. }) if steps.iter().all(|s| s.turn == 0.0));
        assert!(straight(&hump));
        // A long side behind three short ones, its end on the circle that they are on.
        let mut plate: Vec<P2> = [0.0f64, 0.015, 0.03, 0.045, 0.5].iter().map(|a| [2.0 * a.cos(), 2.0 * a.sin()]).collect();
        plate.push([-3.0, 0.0]);
        assert!(straight(&plate));
    }

    #[test]
    fn an_arc_goes_on_to_where_a_line_cuts_it_off() {
        // From the middle out, around, and back, but the two sides meet the round
        // one between two of its corners.
        let rim = round([0.0, 0.0], 4.0, 0.0, TAU, 80);
        let between = |k: usize| [0.6 * rim[k][0] + 0.4 * rim[k + 1][0], 0.6 * rim[k][1] + 0.4 * rim[k + 1][1]];
        let slice = [vec![[0.0, 0.0], between(3)], rim[4..=20].to_vec(), vec![between(20)]].concat();
        for at in 0..slice.len() {
            let mut slice = slice.clone();
            slice.rotate_left(at);
            let Some(Curve::Path { steps, .. }) = Curve::through(&slice, true, FINE) else { panic!("it has corners") };
            let turns: Vec<f64> = steps.iter().map(|s| s.turn).filter(|t| *t != 0.0).collect();
            assert!(steps.len() == 3 && turns.len() == 1 && (turns[0] - 17.0 / 80.0 * TAU).abs() < 1e-3, "from {at}: {steps:?}");
        }
    }

    #[test]
    fn an_open_line_ends_where_it_does() {
        let line = [[0.0, 0.0], [1.0, 1e-6], [2.0, 0.0], [2.0, 3.0]];
        assert_eq!(Curve::through(&line, false, FINE), Some(Curve::Path { from: [0.0; 2], steps: vec![Step { to: [2.0, 0.0], turn: 0.0 }, Step { to: [2.0, 3.0], turn: 0.0 }], closed: false }));
        assert_eq!(Curve::through(&[[1.0, 1.0]; 3], true, FINE), None);
        // A crumb between two lines that all but meet.
        assert_eq!(Curve::through(&[[0.0, 0.0], [3e-3, 0.0], [2e-3, 1e-4]], true, FINE), None);
        assert!(Curve::through(&[[0.0, 0.0], [3e-3, 0.0], [2e-3, 1e-3]], true, FINE).is_some());
    }
}
