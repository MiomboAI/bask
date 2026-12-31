//! A cut through a model at a height: the outlines of its parts there, seen from
//! above.

use crate::model::{Model, Part};
use crate::space::CENTIMETRES;
use crate::unite::united;
use em_base::par;
use em_body::curve::{near, thickness, Curve, Step, P2};
use em_body::wide::W3;
use em_body::Body;
use std::collections::{HashMap, HashSet};

/// Digits behind the point of a millimetre in a drawing: a line may be that far
/// off anyway.
pub const DIGITS: usize = 3;
/// A gap within a thing is a crack if it is thinner than this, cm, and than this part of
/// the thing: a pin fills its hole, but both are round by corners, and these stand at
/// different places.
const CRACK: f64 = 1e-3;

pub struct Cut {
    /// What the model is called.
    pub name: String,
    /// Height above the ground, cm.
    pub at: f64,
    pub parts: Vec<Section>,
}

/// What the cut meets of a part. Centimetres, x to the right and y away from
/// the viewer. A solid is to the left of its outlines, so those around it go
/// against the clock and those around a hole with it.
pub struct Section {
    pub name: String,
    pub curves: Vec<Curve>,
}

impl Cut {
    pub fn new(model: &Model, at: f64) -> Cut {
        let all: Vec<_> = model.placed().collect();
        let sections = par::map(all.len(), |i| {
            let (part, body) = all[i];
            let size = body.size(&part.xf);
            let near = near(size);
            let (sheets, solids) = outlines(part, body, at, near);
            let solids = united(solids, near);
            let whole = solids.iter().filter(|l| !(-CRACK * size.min(1.0)..0.0).contains(&thickness(l)));
            let curves = sheets.iter().filter_map(|l| Curve::through(l, false, near)).chain(whole.filter_map(|l| Curve::through(l, true, near)));
            Section { name: part.name.clone(), curves: curves.collect() }
        });
        Cut { name: model.name.clone(), at, parts: sections.into_iter().filter(|s| !s.curves.is_empty()).collect() }
    }

    /// The box around all of it.
    pub fn bounds(&self) -> [P2; 2] {
        let mut reach = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        for p in self.parts.iter().flat_map(|s| &s.curves).flat_map(Curve::reach) {
            for k in 0..2 {
                reach[0][k] = reach[0][k].min(p[k]);
                reach[1][k] = reach[1][k].max(p[k]);
            }
        }
        reach
    }

    /// How wide its lines are, mm: one sees them and they hide nothing, however
    /// large the thing is.
    pub fn fine(&self) -> f64 {
        let [lo, hi] = self.bounds();
        (hi[0] - lo[0]).max(hi[1] - lo[1]) / 100.0
    }
}

/// The steps of a line that have to be drawn: whoever closes it draws the last of
/// its sides, if that is straight.
pub fn drawn(steps: &[Step], closed: bool) -> &[Step] {
    let done = closed && steps.last().is_some_and(|s| s.turn == 0.0);
    &steps[..steps.len() - done as usize]
}

/// Where the height `at` goes through the triangles of a part, point by point:
/// lines that begin and end somewhere, and those that come back to where they
/// began.
fn outlines(part: &Part, body: &Body, at: f64, near: f64) -> (Vec<Vec<P2>>, Vec<Vec<P2>>) {
    let (places, joints) = body.joints();
    let p: Vec<W3> = places.into_iter().map(|p| CENTIMETRES.placed(part, p)).collect();
    // One that is at that height is below it: a thing that stands there shows its
    // foot. So no corner is met, only sides, and every side is told by its ends.
    let above = |i: u32| p[i as usize][1] > at + near;
    let mut next: HashMap<[u32; 2], [u32; 2]> = HashMap::new();
    let mut order = vec![];
    let mut ends = HashSet::new();
    for t in body.outwards(&part.xf) {
        let t = t.map(|i| joints[i as usize]);
        let up = t.map(above);
        if up == [true; 3] || up == [false; 3] {
            continue;
        }
        let side = |down: bool| (0..3).map(|k| (k, (k + 1) % 3)).find(|&(a, b)| up[a] == down && up[b] != down).map(|(a, b)| [t[a].min(t[b]), t[a].max(t[b])]).expect("it goes up on one side and down on another");
        let (from, to) = (side(true), side(false));
        next.insert(from, to);
        ends.insert(to);
        order.push(from);
    }
    let point = |[a, b]: [u32; 2]| {
        let (a, b) = (p[a as usize], p[b as usize]);
        let k = ((at - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0);
        [a[0] + (b[0] - a[0]) * k, -(a[2] + (b[2] - a[2]) * k)]
    };
    // Those of a sheet have a beginning, and come first.
    let begin = order.iter().filter(|s| !ends.contains(*s)).chain(&order).copied().collect::<Vec<_>>();
    let (mut lines, mut loops) = (vec![], vec![]);
    for first in begin {
        let Some(mut to) = next.remove(&first) else { continue };
        let mut points = vec![point(first)];
        while to != first {
            points.push(point(to));
            let Some(more) = next.remove(&to) else { break };
            to = more;
        }
        if to == first { &mut loops } else { &mut lines }.push(points);
    }
    (lines, loops)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::read::{item, sample, stuff};
    use em_base::{Xf, V3};
    use em_geo::shapes;
    use em_scene::Thing;

    pub fn cut_sample(at: f64) -> Cut {
        Cut::new(&sample(), at)
    }

    /// What it holds between its curves, if they are closed.
    fn area(curves: &[Curve]) -> f64 {
        let own = |c: &Curve| match c {
            Curve::Circle { radius, .. } => std::f64::consts::PI * radius * radius,
            Curve::Path { from, steps, .. } => {
                let mut at = *from;
                steps.iter().fold(0.0, |sum, s| {
                    let round = s.circle(at).map_or(0.0, |(_, r)| 0.5 * r * r * (s.turn - s.turn.sin()));
                    let straight = 0.5 * (at[0] * s.to[1] - at[1] * s.to[0]);
                    at = s.to;
                    sum + straight + round
                })
            }
        };
        curves.iter().map(own).sum()
    }

    impl Cut {
        /// Are these the same parts with the same curves, but for their last digits?
        pub fn is_like(&self, parts: &Vec<Section>) {
            assert_eq!(parts.len(), self.parts.len());
            for (a, b) in self.parts.iter().zip(parts) {
                assert_eq!((a.name.as_str(), a.curves.len()), (b.name.as_str(), b.curves.len()));
                for (a, b) in a.curves.iter().zip(&b.curves) {
                    let near = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4;
                    let same = match (a, b) {
                        (Curve::Circle { middle: m, radius: r }, Curve::Circle { middle: n, radius: s }) => near(*m, *n) && (r - s).abs() < 1e-4,
                        (Curve::Path { from: f, steps: s, closed: c }, Curve::Path { from: g, steps: t, closed: d }) => {
                            // A closed one may begin at any of its corners.
                            let first = if *c { t.iter().position(|t| near(s[0].to, t.to)).unwrap_or(0) } else { 0 };
                            let mut steps = s.iter().zip(t.iter().cycle().skip(first));
                            (*c || near(*f, *g)) && c == d && s.len() == t.len() && steps.all(|(s, t)| near(s.to, t.to) && (s.turn - t.turn).abs() < 1e-3)
                        }
                        _ => false,
                    };
                    assert!(same, "{a:?} is not {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_glass_is_cut_into_two_circles_and_a_nut_into_six_sides_with_a_hole() {
        let glass = &cut_sample(80.0).parts;
        assert_eq!((glass.len(), glass[0].name.as_str()), (1, "glass"));
        let radii: Vec<f64> = glass[0].curves.iter().map(|c| if let Curve::Circle { middle, radius } = c { assert!((middle[0] + 10.0).hypot(middle[1] + 5.0) < 1e-5); *radius } else { panic!("{c:?} is no circle") }).collect();
        assert!((radii[0] - 3.25).abs() < 1e-5 && (radii[1] - (2.7 + 0.5 * 5.0 / 11.0)).abs() < 1e-5, "{radii:?}");
        let nuts = &cut_sample(74.4).parts;
        assert_eq!(nuts.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["glass", "steel", "steel 2", "steel 3"]);
        for (nut, wide) in nuts[1..].iter().zip([1.0, 1.0, 2.0]) {
            let sides: Vec<usize> = nut.curves.iter().map(|c| if let Curve::Path { steps, closed: true, .. } = c { steps.len() } else { panic!("{c:?}") }).collect();
            assert_eq!(sides.iter().sum::<usize>(), 6 + 4);
            // The hole goes the other way round, in a mirror image as well.
            let outline = 0.5 * [(1.0, 0.0), (0.5, 0.9), (-0.7, 0.8), (-1.0, 0.0), (-0.5, -0.9), (0.5, -0.9)].windows(2).chain([[(0.5, -0.9), (1.0, 0.0)]].iter().map(|w| &w[..])).map(|w: &[(f64, f64)]| w[0].0 * w[1].1 - w[0].1 * w[1].0).sum::<f64>();
            assert!((area(&nut.curves) - wide * (outline - 0.32)).abs() < 1e-5, "{}", area(&nut.curves));
        }
    }

    #[test]
    fn a_pin_that_fills_its_hole_leaves_no_cracks() {
        let mut m = shapes::lathe(&[(0.24, 0.0), (1.0, 0.0), (1.0, 1.0), (0.24, 1.0), (0.24, 0.0)], 64);
        m.append(&shapes::lathe(&[(0.0, 0.0), (0.24, 0.0), (0.24, 1.0), (0.0, 1.0)], 48));
        let wheel = |scale: f32| {
            let steel = stuff("steel", &[]);
            let thing = Thing { name: "wheel".into(), on: None, origin: V3::ZERO, items: vec![item(m.clone(), Xf::scale(V3::splat(scale)), &[&steel])] };
            Cut::new(&Model::new("wheel", &[thing], 0.0), 0.5 * scale as f64).parts.remove(0).curves
        };
        assert!(matches!(wheel(1.0)[..], [Curve::Circle { radius, .. }] if (radius - 1.0).abs() < 1e-5), "{:?}", wheel(1.0));
        // Twenty times as large they are gaps that one sees.
        assert!(wheel(20.0).len() > 10);
    }

    #[test]
    fn a_cut_at_the_height_of_a_face_shows_what_stands_on_it() {
        // The foot of the table is on the ground and its top, with round edges, on
        // the foot at 70 cm. Neither has to be there to the last digit.
        for (at, wide) in [(0.0, 64.0), (2e-6, 64.0), (-2e-6, 64.0), (69.0, 64.0), (70.0, 79.0 * 59.0)] {
            let table = cut_sample(at).parts;
            assert!(table.len() == 1 && (area(&table[0].curves) - wide).abs() < 1e-3 * wide, "at {at}: {}", area(&table[0].curves));
        }
        assert!(cut_sample(-0.1).parts.is_empty());
    }
}
