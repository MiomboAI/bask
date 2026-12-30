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
    /// About the axis through a point. What is solid is within it, or around it
    /// if it is `hollow`.
    Round { at: W3, axis: W3, outline: Outline, hollow: bool },
}

/// The outline of what is round, by how far points are out from the axis and how
/// far along it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Outline {
    /// All with `out cos(lean) + along sin(lean) = far`.
    Line { lean: f64, far: f64 },
    Arc { out: f64, along: f64, radius: f64 },
}

impl Outline {
    fn off(&self, [x, y]: P2) -> f64 {
        match self {
            Outline::Line { lean, far } => x * lean.cos() + y * lean.sin() - far,
            Outline::Arc { out, along, radius } => (x - out).hypot(y - along) - radius,
        }
    }

    /// Which way it looks at a point, away from the axis or from its middle.
    fn looks(&self, [x, y]: P2) -> P2 {
        match self {
            Outline::Line { lean, .. } => [lean.cos(), lean.sin()],
            Outline::Arc { out, along, .. } => {
                let long = (x - out).hypot(y - along).max(1e-30);
                [(x - out) / long, (y - along) / long]
            }
        }
    }
}

/// How far a point is out from an axis and along it, and which way out.
pub fn about(at: W3, axis: W3, p: W3) -> (P2, W3) {
    let q = sub(p, at);
    let along = dot(q, axis);
    let out: W3 = from_fn(|k| q[k] - along * axis[k]);
    ([dot(out, out).sqrt(), along], unit(out))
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
            Surface::Round { at, axis, outline, hollow } => outline.off(about(*at, *axis, p).0) * if *hollow { -1.0 } else { 1.0 },
        }
    }

    /// Which way is outside at `p`?
    pub fn up(&self, p: W3) -> W3 {
        match self {
            Surface::Flat { up, .. } => *up,
            Surface::Round { at, axis, outline, hollow } => {
                let (place, out) = about(*at, *axis, p);
                let [x, y] = outline.looks(place).map(|v| if *hollow { -v } else { v });
                from_fn(|k| x * out[k] + y * axis[k])
            }
        }
    }

    /// Does it look about where a corner of a mesh does? The normals of a mesh are
    /// not exact beside its edges, and where a cone ends it looks every way.
    pub fn looks(&self, corner: &(W3, W3), near: f64) -> bool {
        let ends = matches!(*self, Surface::Round { at, axis, outline: Outline::Line { .. }, .. } if about(at, axis, corner.0).0[0] <= near);
        ends || dot(self.up(corner.0), corner.1) > 0.9
    }

    /// Is it no farther around it from `p` to `q` than a mesh goes with one of its
    /// faces? What spans more has its corners on it by chance.
    pub fn is_step(&self, p: W3, q: W3) -> bool {
        let Surface::Round { at, axis, outline, .. } = *self else { return true };
        let [(from, a), (to, b)] = [p, q].map(|p| about(at, axis, p));
        match outline {
            // There is no way around a cone where it ends.
            Outline::Line { .. } => dot(a, b) > 0.9 || to[0] < 1e-2 * from[0],
            // The axis of a ball could be any.
            Outline::Arc { out, .. } => (dot(a, b) > 0.9 || out == 0.0) && dot(self.up(p), self.up(q)) > 0.9,
        }
    }

    /// Round ones that go through all of `corners`, which are places and the way
    /// that a surface looks there, the simplest first. `sides` are the middles of the
    /// faces between them and the ways that these look, and `near` is how far one may
    /// be off.
    pub fn round(corners: &[(W3, W3)], sides: &[(W3, W3)], near: f64) -> Vec<Surface> {
        let (middle, size) = reach(corners.iter().map(|c| c.0));
        let points: Vec<W3> = corners.iter().map(|c| sub(c.0, middle).map(|v| v / size)).collect();
        let (_, ways) = axes(squares(points.iter().copied()));
        let bow = size * points.iter().map(|p| dot(*p, ways[0]).abs()).fold(0.0, f64::max);
        // What is all but flat could be on anything.
        if bow < 8.0 * near {
            return vec![];
        }
        let sides: Vec<(W3, W3)> = sides.iter().map(|s| (sub(s.0, middle).map(|v| v / size), s.1)).collect();
        let places = |(at, axis): (W3, W3)| points.iter().map(|p| about(at, axis, *p).0).collect::<Vec<P2>>();
        let straight = [upright(&points, &sides), leaning(&sides)].into_iter().flatten().filter_map(|a| Some((a, line(&places(a))?)));
        let turned = turned(&points, corners).into_iter().flat_map(|a| {
            let places = places(a);
            let arc = nearest(&places).map(|([out, along], radius)| Outline::Arc { out, along, radius });
            [line(&places), arc].into_iter().flatten().map(move |outline| (a, outline))
        });
        let through = |((at, axis), outline)| {
            let first = Surface::Round { at, axis, outline, hollow: false }.scaled(size, middle);
            let off = corners.iter().map(|c| first.off(c.0).abs()).fold(0.0, f64::max);
            let best = if off <= near { first.facing(corners, near) } else { Some(first).filter(|_| off < 5.0 * near)?.settled(corners, near) };
            Some(best).filter(|s| corners.iter().all(|c| s.off(c.0).abs() <= near && s.looks(c, near)))
        };
        straight.chain(turned).filter_map(through).collect()
    }

    /// The same moved a little, to where it is nearest to all `corners`.
    pub fn settled(self, corners: &[(W3, W3)], near: f64) -> Surface {
        let (middle, size) = reach(corners.iter().map(|c| c.0));
        let Surface::Round { at, axis, outline, .. } = self.scaled(1.0 / size, middle.map(|c| -c / size)) else { return self };
        let points: Vec<W3> = corners.iter().map(|c| sub(c.0, middle).map(|v| v / size)).collect();
        let [a, b, c, arc] = match outline {
            Outline::Line { lean, far } => [lean, far, 0.0, 0.0],
            Outline::Arc { out, along, radius } => [out, along, radius, 1.0],
        };
        let of = |x: &[f64; 9]| Surface::Round {
            at: [x[0], x[1], x[2]],
            axis: unit([x[3], x[4], x[5]]),
            outline: if arc > 0.0 { Outline::Arc { out: x[6], along: x[7], radius: x[8] } } else { Outline::Line { lean: x[6], far: x[7] } },
            hollow: false,
        };
        let first = [at[0], at[1], at[2], axis[0], axis[1], axis[2], a, b, c];
        of(&settled(first, &points, of, |s, p| s.off(*p))).scaled(size, middle).facing(corners, near)
    }

    /// The same with its outside where most of `corners` look, and by simpler
    /// numbers if all of them are on that as well: with an axis along one of the
    /// three, a wall that does not lean, a ball about its middle.
    fn facing(self, corners: &[(W3, W3)], near: f64) -> Surface {
        let Surface::Round { at, axis, outline, .. } = self else { return self };
        let hollow = corners.iter().map(|c| dot(self.up(c.0), c.1)).sum::<f64>() < 0.0;
        let best = Surface::Round { at, axis, outline, hollow };
        let axis = plain(axis);
        let places = || corners.iter().map(|c| about(at, axis, c.0).0);
        let simple = match outline {
            Outline::Line { .. } => {
                let far = places().map(|p| p[0]).sum::<f64>() / corners.len() as f64;
                Surface::Round { at, axis, outline: Outline::Line { lean: 0.0, far }, hollow }
            }
            Outline::Arc { along, radius, .. } => {
                let middle = from_fn(|k| at[k] + along * axis[k]);
                Surface::Round { at: middle, axis: [0.0, 1.0, 0.0], outline: Outline::Arc { out: 0.0, along: 0.0, radius }, hollow }
            }
        };
        let straight = Surface::Round { at, axis, outline, hollow };
        [simple, straight].into_iter().find(|s| corners.iter().all(|c| s.off(c.0).abs() <= near)).unwrap_or(best)
    }

    /// A point on it: a pole, if it has one.
    pub fn some(&self) -> W3 {
        match *self {
            Surface::Flat { at, .. } => at,
            Surface::Round { at, axis, outline, .. } => {
                let [out, along] = match outline {
                    Outline::Line { lean, far } => [far / lean.cos(), 0.0],
                    Outline::Arc { out: 0.0, along, radius } => [0.0, along + radius],
                    Outline::Arc { out, along, radius } => [out + radius, along],
                };
                let way = across(axis)[0];
                from_fn(|k| at[k] + out * way[k] + along * axis[k])
            }
        }
    }

    /// So many times as large, and then moved.
    pub fn scaled(self, size: f64, by: W3) -> Surface {
        let place = |p: W3| from_fn(|k| size * p[k] + by[k]);
        match self {
            Surface::Flat { at, up } => Surface::Flat { at: place(at), up },
            Surface::Round { at, axis, outline, hollow } => {
                let outline = match outline {
                    Outline::Line { lean, far } => Outline::Line { lean, far: size * far },
                    Outline::Arc { out, along, radius } => Outline::Arc { out: size * out, along: size * along, radius: size * radius },
                };
                Surface::Round { at: place(at), axis, outline, hollow }
            }
        }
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
    (c > 1e-3).then(|| Outline::Line { lean: s.atan2(c), far: mean[0] * c + mean[1] * s })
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
        let all = Surface::round(corners, sides, NEAR);
        if let Some(Surface::Round { outline, hollow: false, .. }) = all.first() { *outline } else { panic!("{all:?}") }
    }

    #[test]
    fn what_is_round_is_found_from_a_small_patch() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-4;
        let leans = |o: Outline, angle: f64| matches!(o, Outline::Line { lean, .. } if close(lean.abs(), angle));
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
        assert!(matches!(found(&strip, &sides), Outline::Line { lean: 0.0, far } if (far - 2.0).abs() < 1e-5));
        // So is one that is so narrow that its corners all but look away from one point.
        let narrow = patch(&[[2.0, 0.0, 1.0, 0.2], [1.999, 0.002, 1.0, 0.7]], 0.4, 0.1, 4);
        let sides = patch(&[[1.9995 * 0.05f64.cos(), 0.001, 2.0, 1.0]], 0.45, 0.1, 3);
        assert!(matches!(found(&narrow, &sides), Outline::Line { lean, .. } if (lean.abs() - 0.5f64.atan()).abs() < 1e-4));
    }

    #[test]
    fn a_saddle_is_not_round() {
        let corners: Vec<(W3, W3)> = (0..16).map(|k| [(k % 4) as f64 * 0.2, (k / 4) as f64 * 0.2]).map(|[x, y]| ([x, x * x - y * y * y, y], unit([-2.0 * x, 1.0, 3.0 * y * y]))).collect();
        assert_eq!(Surface::round(&corners, &[], NEAR), []);
    }
}
