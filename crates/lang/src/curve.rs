//! Curves given by a formula in `u`, which runs from 0 to 1: a spring is
//! `tube cos(u*50),u*9,sin(u*50) radius .2`.

use crate::args::mentions;
use crate::ast::{Expr, Span};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::sizes::told;
use em_field::Input;
use std::array::from_fn;

/// Points looked at along the curve.
const FINE: usize = 4096;
/// The turn, in radians, that one straight piece may hide.
const BEND: f32 = 0.1;
/// How far a straight piece may lie off the curve, as a share of how far the
/// whole of it reaches. What stands on a curve is put where the formula says,
/// so that a coarser one lets dew float above its blade of grass.
const OFF: f32 = 1.2e-4;

impl Builder<'_> {
    pub(crate) fn is_curve(&self, e: &Expr) -> bool {
        mentions(e, "u") && self.env.get("u").is_none()
    }

    /// Points along a curve, close together where it bends.
    pub(crate) fn curve(&mut self, e: &Expr, at: Span) -> Result<Vec<Vec<f32>>> {
        let p = self.at_once(|b| b.field(e, at, 2..=4))?;
        let v = p.eval(FINE + 1, |i, k| if i == Input::U { k as f32 / FINE as f32 } else { 0.0 });
        if let Some(k) = (0..=FINE).find(|k| v.iter().any(|c| !c[*k].is_finite())) {
            return err(at, format!("{e} is at no place where u is {}: what it is divided by has to be more than 0 there, like max(u,.01)", told(k as f32 / FINE as f32)));
        }
        let all = (0..=FINE).map(|k| from_fn(|c| v.get(c).map_or(0.0, |c| c[k]))).collect();
        Ok(thin(all).iter().map(|q| q[..v.len()].to_vec()).collect())
    }
}

/// A point of a curve, 0 in what it has no coordinates for.
type Point = [f32; 4];

/// Leave out points on nearly straight pieces, and repeated ones.
fn thin(mut all: Vec<Point>) -> Vec<Point> {
    all.dedup();
    if all.len() < 3 {
        return all;
    }
    let reach = |c: usize| {
        let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[c]), hi.max(p[c])));
        hi - lo
    };
    let off = OFF * (0..4).map(|c| reach(c).powi(2)).sum::<f32>().sqrt();
    // From one point towards another: the way, and how far it is.
    let way = |a: usize, b: usize| -> (Point, f32) {
        let d: Point = from_fn(|c| all[b][c] - all[a][c]);
        let l = dot(&d, &d).sqrt().max(1e-12);
        (d.map(|x| x / l), l)
    };
    // Whether the straight piece from `a` to `b` can stand for the curve.
    let close = |a: usize, b: usize| {
        let along = way(a, b).0;
        (1..4).map(|k| way(a, a + (b - a) * k / 4)).all(|(w, l)| {
            let ahead = dot(&w, &along);
            l * (1.0 - ahead * ahead).max(0.0).sqrt() <= off || ahead > 1.0 - 1e-7
        })
    };
    let last = all.len() - 1;
    let straight = BEND.cos();
    let (mut out, mut from, mut ahead) = (vec![all[0]], 0, way(0, 1).0);
    for i in 1..last {
        let next = way(i, i + 1).0;
        if dot(&ahead, &next) < straight || !close(from, i + 1) {
            out.push(all[i]);
            (from, ahead) = (i, next);
        }
    }
    out.push(all[last]);
    out
}

fn dot(a: &Point, b: &Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

#[cfg(test)]
mod tests {
    use super::{thin, Point, FINE};
    use crate::{Cache, Film};

    fn size(src: &str) -> ([f32; 3], usize) {
        let film = Film::compile(src).unwrap();
        let s = film.stage(0, Cache::default()).and_then(|mut s| s.scene(0)).unwrap_or_else(|e| panic!("{src}: {e:?}"));
        let b = s.items[0].shape.bounds().size();
        ([b.x, b.y, b.z].map(|v| (v * 10.0).round() / 10.0), s.items[0].shape.mesh.tri.len())
    }

    #[test]
    fn a_spring_is_one_line() {
        let (s, n) = size("tube cos(u*50)*4,u*9,sin(u*50)*4 radius .2");
        assert!((s[0] - 8.4).abs() < 0.2 && (s[1] - 9.0).abs() < 0.7 && (s[2] - 8.4).abs() < 0.2, "{s:?}");
        assert!((5_000..60_000).contains(&n), "{n} triangles");
        // A straight piece needs no points in between.
        assert_eq!(size("tube 0,u*9,0 radius .2").1, size("tube 0,0,0 0,9,0 radius .2").1);
    }

    #[test]
    fn straight_pieces_stay_on_the_curve() {
        // A blade of grass that bends by a quarter of a right angle.
        let blade: Vec<Point> = (0..=FINE).map(|k| 12.0 * k as f32 / FINE as f32).map(|x| [x, -0.02 * x * x, 0.0, 0.0]).collect();
        let few = thin(blade.clone());
        let off = |p: &Point| {
            let w = few.windows(2).find(|w| p[0] <= w[1][0]).unwrap();
            (w[0][1] + (p[0] - w[0][0]) / (w[1][0] - w[0][0]) * (w[1][1] - w[0][1]) - p[1]).abs()
        };
        let worst = blade.iter().map(off).fold(0.0, f32::max);
        assert!(worst < 2e-3, "{worst} cm off with {} points", few.len());
        assert!(few.len() < 60, "{} points", few.len());
    }

    #[test]
    fn outlines_and_profiles_too() {
        let (s, _) = size("extrude sin(u*tau)*5,cos(u*tau)*3 height 2");
        assert_eq!(s, [10.0, 2.0, 6.0]);
        assert_eq!(size("lathe 3+u,u*12").0, [8.0, 12.0, 8.0]);
        // A formula in steps makes corners.
        let hexagon = "(sin(floor(u*5.999)*60deg),cos(floor(u*5.999)*60deg))*4";
        assert_eq!(size(&format!("extrude {hexagon} height 1")).1, 6 * 2 + 4 * 2);
    }
}
