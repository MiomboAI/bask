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
    let step = |i: usize| -> Vec<f32> {
        let d: Vec<f32> = all[i + 1].iter().zip(&all[i]).map(|(b, a)| b - a).collect();
        let l = d.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
        d.iter().map(|x| x / l).collect()
    };
    let last = all.len() - 1;
    let mut out = vec![all[0].clone()];
    let mut way = step(0);
    for i in 1..last {
        let next = step(i);
        if way.iter().zip(&next).map(|(a, b)| a * b).sum::<f32>() < BEND.cos() {
            out.push(all[i].clone());
            way = next;
        }
    }
    out.push(all[last].clone());
    out
}

#[cfg(test)]
mod tests {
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
    fn outlines_and_profiles_too() {
        let (s, _) = size("extrude sin(u*tau)*5,cos(u*tau)*3 height 2");
        assert_eq!(s, [10.0, 2.0, 6.0]);
        assert_eq!(size("lathe 3+u,u*12").0, [8.0, 12.0, 8.0]);
        // A formula in steps makes corners.
        let hexagon = "(sin(floor(u*5.999)*60deg),cos(floor(u*5.999)*60deg))*4";
        assert_eq!(size(&format!("extrude {hexagon} height 1")).1, 6 * 2 + 4 * 2);
    }
}
