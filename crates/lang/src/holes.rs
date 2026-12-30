//! Holes in what is made from an outline, as they stand on its line: `hole .4`
//! is round and in the middle, `hole 2,1,.4` round and at 2,1, `hole 2,1,5,1,.4`
//! a slot from there to there, `hole 0,0 2,0 1,2` has these corners. What
//! follows repeats them: `ring 6`, `row 5 every 2`, `grid 4x3 every 2,3`.

use crate::ast::{Arg, Expr, Span};
use crate::build::Builder;
use crate::error::{err, Result};
use em_base::{hash, v3, Xf, V3};
use em_geo::profile::P2;
use std::f32::consts::{PI, TAU};

/// More of them in one line than this are a slip.
const MOST: usize = 20_000;

/// What is no farther than `r` from its one or two points and from the line
/// between them. Without a radius the points are its corners.
#[derive(Clone, Debug, PartialEq)]
pub struct Hole {
    pub at: Vec<P2>,
    pub r: f32,
}

impl Hole {
    /// The line around it, with so many sides for a whole turn.
    pub fn outline(&self, sides: usize) -> Vec<P2> {
        let arc = |c: P2, from: f32, k: usize| {
            let (s, cs) = (from + TAU / sides as f32 * k as f32).sin_cos();
            (c.0 + self.r * s, c.1 + self.r * cs)
        };
        match self.at[..] {
            [c] => (0..sides).map(|k| arc(c, 0.0, k)).collect(),
            [a, b] => {
                let half = sides / 2;
                let across = (b.0 - a.0).atan2(b.1 - a.1) - 0.5 * PI;
                (0..=half).map(|k| arc(b, across, k)).chain((half..=2 * half).map(|k| arc(a, across, k))).collect()
            }
            _ => self.at.clone(),
        }
    }

    pub fn key(&self) -> u64 {
        let all = self.at.iter().flat_map(|p| [p.0, p.1]).chain([self.r]);
        all.fold(self.at.len() as u64, |k, v| hash::combine64(k, v.to_bits() as u64))
    }

    fn moved(&self, to: &Xf) -> Hole {
        let place = |&(x, z): &P2| to.point(v3(x, 0.0, z));
        Hole { at: self.at.iter().map(place).map(|p| (p.x, p.z)).collect(), r: self.r }
    }
}

impl Builder<'_> {
    /// The holes that `args` begin with, which stand behind the word `hole` at
    /// `at`, and how many of them speak of these.
    pub(crate) fn holes(&mut self, args: &[Arg], at: Span) -> Result<(Vec<Hole>, usize)> {
        let (mut all, mut corners, mut i) = (vec![], vec![], 0);
        while let Some(Arg { e, span }) = args.get(i) {
            let drawn = self.env.draws;
            if self.is_curve(e) {
                corners.extend(self.curve(e, *span)?.iter().map(|p| (p[0], p[1])));
            } else if !self.has_value(e) {
                break;
            } else {
                match self.env.value(e, *span)?.nums().as_deref() {
                    Some(&[r]) if i == 0 => all.push(Hole { at: vec![(0.0, 0.0)], r }),
                    Some(&[x, z]) => corners.push((x, z)),
                    Some(&[x, z, r]) => all.push(Hole { at: vec![(x, z)], r }),
                    Some(&[x, z, x2, z2, r]) => all.push(Hole { at: vec![(x, z), (x2, z2)], r }),
                    // That is for somebody else.
                    _ => {
                        self.env.draws = drawn;
                        break;
                    }
                }
            }
            i += 1;
        }
        // A curve ends where it began.
        if corners.len() > 3 && corners.first().zip(corners.last()).is_some_and(|(a, b): (&P2, &P2)| (a.0 - b.0).hypot(a.1 - b.1) < 1e-4) {
            corners.pop();
        }
        if i == 0 || matches!(corners.len(), 1 | 2) {
            return err(at, "hole takes a radius, or x,z,radius, or x,z,x,z,radius for a slot, or its corners x,z, three at least");
        }
        // One that grows begins with nothing.
        all.retain(|h| h.r > 0.0);
        if !corners.is_empty() {
            all.push(Hole { at: corners, r: 0.0 });
        }
        while let Some((copies, used)) = self.repeats(&args[i..], all.len())? {
            all = copies.iter().flat_map(|to| all.iter().map(|h| h.moved(to))).collect();
            i += used;
        }
        Ok((all, i))
    }

    /// Where the words that `args` begin with put copies of `each` holes, and
    /// how many words that are.
    fn repeats(&mut self, args: &[Arg], each: usize) -> Result<Option<(Vec<Xf>, usize)>> {
        let how = match args.first() {
            Some(Arg { e: Expr::Name(n), .. }) if matches!(n.as_str(), "ring" | "row" | "grid") => n.as_str(),
            _ => return Ok(None),
        };
        let mut number = |i: usize| match args.get(i) {
            Some(a) => self.env.value(&a.e, a.span).map(|v| v.nums().unwrap_or_default()),
            None => Ok(vec![]),
        };
        let count = number(1)?;
        let word = if how == "ring" { "radius" } else { "every" };
        let far = if matches!(args.get(2), Some(Arg { e: Expr::Name(w), .. }) if w == word) { number(3)? } else { vec![] };
        let at = args[0].span;
        let many = count.iter().product::<f32>();
        if many * each as f32 > MOST as f32 {
            return err(at, format!("{} holes in one line: {MOST} are the most", many * each as f32));
        }
        let off = |k: usize, n: f32, step: f32| (k as f32 - (n - 1.0) * 0.5) * step;
        let lines = |nx: f32, nz: f32, x: f32, z: f32| {
            let place = |k: usize| Xf::translate(v3(off(k % nx as usize, nx, x), 0.0, off(k / nx as usize, nz, z)));
            (0..(nx * nz) as usize).map(place).collect()
        };
        let copies = match (how, &count[..], &far[..]) {
            ("ring", [n], [] | [_]) => {
                let out = Xf::translate(v3(0.0, 0.0, far.first().copied().unwrap_or(0.0)));
                (0..*n as usize).map(|k| Xf::rotate(V3::Y, TAU * k as f32 / n) * out).collect()
            }
            ("row", [n], [x]) => lines(*n, 1.0, *x, 0.0),
            ("grid", [nx, nz], [x]) => lines(*nx, *nz, *x, *x),
            ("grid", [nx, nz], [x, z]) => lines(*nx, *nz, *x, *z),
            _ => return err(at, "holes are repeated by ring 6, by row 5 every 2 or by grid 4x3 every 2,3"),
        };
        Ok(Some((copies, 2 + 2 * !far.is_empty() as usize)))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_geo::Mesh;
    use std::f32::consts::PI;

    fn made(line: &str) -> Result<Mesh, Vec<String>> {
        let film = Film::compile(&format!("{line}\nvoid")).map_err(|e| e.into_iter().map(|e| e.msg).collect::<Vec<_>>())?;
        let scene = film.stage(0, Cache::default()).and_then(|mut s| s.scene(0));
        scene.map(|s| s.items[0].shape.mesh.clone()).map_err(|e| e.into_iter().map(|e| e.msg).collect())
    }

    /// How much of a plate 20 wide, 10 deep and 1 high the holes take away.
    fn gone(words: &str) -> f32 {
        let m = made(&format!("extrude -10,-5 10,-5 10,5 -10,5 height 1 {words}")).unwrap_or_else(|e| panic!("{words}: {e:?}"));
        200.0 - m.measure(&em_base::Xf::ID).0
    }

    #[test]
    fn holes_are_where_they_are_wanted_and_as_many() {
        for (words, want) in [
            ("hole 2", 4.0 * PI),
            ("hole 4,1,2", 4.0 * PI),
            ("hole -4,0,2 5,1,1", 5.0 * PI),
            ("hole -4,0,2 hole 5,1,1", 5.0 * PI),
            ("hole -4,1,3,1,.5", 7.0 + 0.25 * PI),
            ("hole -4,1 3,1 3,3", 7.0),
            ("hole 2*sin(u*tau),3*cos(u*tau)", 6.0 * PI),
            ("hole 0,3,.5 ring 6", 6.0 * 0.25 * PI),
            ("hole .5 ring 6 radius 3 hole 1", (1.5 + 1.0) * PI),
            ("hole .5 row 5 every 3", 5.0 * 0.25 * PI),
            ("hole 1,0,.5 grid 6x3 every 3,3", 18.0 * 0.25 * PI),
            ("hole .25 row 2 every 1 ring 4 radius 3", 8.0 * 0.0625 * PI),
            // One that is yet to come.
            ("hole 3,1,0", 0.0),
        ] {
            // A circle of few sides holds a little less than a round one.
            assert!((gone(words) - want).abs() < 0.007 * want.max(1.0), "{words}: {} for {want}", gone(words));
        }
        let m = made("extrude -10,-5 10,-5 10,5 -10,5 height 1 hole 4,1,2").unwrap();
        let rim = |p: &&em_base::V3| ((p.x - 4.0).hypot(p.z - 1.0) - 2.0).abs() < 1e-4;
        assert!(m.p.iter().filter(rim).count() > 100, "it is at 4,1");
    }

    /// Boxes and cylinders have holes as well, all of them upright.
    #[test]
    fn a_flange_is_a_cylinder_with_holes() {
        let volume = |line: &str| made(line).unwrap_or_else(|e| panic!("{line}: {e:?}")).measure(&em_base::Xf::ID).0;
        for (line, want) in [
            ("cyl 20 4 round 0 hole 5 hole 0,16,1.5 ring 5", (400.0 - 25.0 - 5.0 * 2.25) * 4.0 * PI),
            ("cyl 20 4 round 0 hole 5", (400.0 - 25.0) * 4.0 * PI),
            ("box 40,2,30 round 0 hole 1 grid 2x2 every 30,20", (1200.0 - 4.0 * PI) * 2.0),
        ] {
            assert!((volume(line) / want - 1.0).abs() < 2e-3, "{line}: {} for {want}", volume(line));
        }
        assert!(made("cyl 5 4 top 3 hole 1").is_ok());
        assert_eq!(made("cyl 5 4 top 3 hole 2,0,1").err().unwrap(), ["what is narrower at the top has one hole, in the middle"]);
    }

    #[test]
    fn what_is_no_hole_is_told() {
        for (words, said) in [
            ("hole 9.5,0,1", "the hole at 9.5,0 "),
            ("hole 1 hole 1.5,0,1", "the hole at 1.5,0 "),
            ("hole 30,0,1", "the hole at 30,0 "),
            ("hole 1,1 2,2", "corners"),
            ("hole", "hole takes a radius"),
            ("hole .1 row 5", "row 5 every 2"),
            ("hole .1 grid 900x900 every .01", "20000 are the most"),
        ] {
            let e = made(&format!("extrude -10,-5 10,-5 10,5 -10,5 height 1 {words}")).err().unwrap_or_default();
            assert!(e.len() == 1 && e[0].contains(said), "{words}: {e:?}");
        }
    }
}
