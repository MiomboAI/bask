//! Curves given by a formula in `u`, which runs from 0 to 1: a spring is
//! `tube cos(u*50),u*9,sin(u*50) radius .2`.

use crate::args::mentions;
use crate::ast::{Expr, Span};
use crate::build::Builder;
use crate::error::Result;
use crate::value::{Val, S};
use em_field::Input;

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
        self.env.push();
        // Shapes are made for one moment.
        if mentions(e, "t") && self.env.get("t").is_none() {
            let now = Val::Num(S::K(self.env.clock.t), crate::ast::Unit::Time);
            self.env.set("t", now, true);
        }
        let p = self.field(e, at, 2..=4);
        self.env.pop();
        let v = p?.eval(FINE + 1, |i, k| if i == Input::U { k as f32 / FINE as f32 } else { 0.0 });
        Ok(thin((0..=FINE).map(|k| v.iter().map(|c| c[k]).collect()).collect()))
    }
}

/// Leave out points on nearly straight pieces, and repeated ones.
fn thin(mut all: Vec<Vec<f32>>) -> Vec<Vec<f32>> {
    all.dedup();
    if all.len() < 3 {
        return all;
    }
    let reach = |c: usize| {
        let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[c]), hi.max(p[c])));
        hi - lo
    };
    let off = OFF * (0..all[0].len()).map(|c| reach(c).powi(2)).sum::<f32>().sqrt();
    // From one point towards another: the way, and how far it is.
    let way = |a: usize, b: usize| -> (Vec<f32>, f32) {
        let d: Vec<f32> = all[b].iter().zip(&all[a]).map(|(b, a)| b - a).collect();
        let l = dot(&d, &d).sqrt().max(1e-12);
        (d.iter().map(|x| x / l).collect(), l)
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
    let (mut out, mut from) = (vec![all[0].clone()], 0);
    for i in 1..last {
        if dot(&way(from, from + 1).0, &way(i, i + 1).0) < BEND.cos() || !close(from, i + 1) {
            out.push(all[i].clone());
            from = i;
        }
    }
    out.push(all[last].clone());
    out
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::{thin, FINE};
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
        let blade: Vec<Vec<f32>> = (0..=FINE).map(|k| 12.0 * k as f32 / FINE as f32).map(|x| vec![x, -0.02 * x * x]).collect();
        let few = thin(blade.clone());
        let off = |p: &Vec<f32>| {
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
