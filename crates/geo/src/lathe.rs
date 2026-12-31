//! Bodies turned on a lathe: an outline that runs around the y axis.

use crate::mesh::Mesh;
use crate::profile::{area, thinned, P2};
use crate::shapes::{shared, turn};
use em_base::{v3, V3};
use std::f32::consts::TAU;

/// What lies closer than this to the axis lies on it.
const AXIS: f32 = 1e-6;
/// How much a normal may be off, in radians: a reflection hides that.
const LOOK: f32 = 0.015;
/// The turn, in radians, that one strip may make.
const BEND: f32 = 0.8;

/// A point of an outline: where the surface looks there, and how far along the
/// outline it lies.
#[derive(Copy, Clone, Debug)]
struct Stop {
    at: P2,
    look: P2,
    along: f32,
}

impl Stop {
    fn on_axis(&self) -> bool {
        self.at.0 <= AXIS
    }
}

/// Surface of revolution around y. `outline` is a list of (radius, height)
/// points; consecutive points are joined by straight segments, and edges
/// flatter than the crease angle shade smooth. The body lies to the left of an
/// open outline (bottom centre, outwards, up, back in); which way a closed one
/// runs, by itself or along the axis, does not matter.
pub fn lathe(outline: &[P2], seg: usize) -> Mesh {
    turned(outline, seg, 0.0)
}

/// The same, without the points of the outline that a straight line can stand
/// for so that nothing lies farther than `off` from where it should.
pub fn turned(outline: &[P2], seg: usize, off: f32) -> Mesh {
    let around: Vec<(f32, f32)> = (0..=seg.max(8)).map(|i| turn(i, seg.max(8))).collect();
    let runs: Vec<Vec<Stop>> = runs(&wound(outline)).into_iter().map(|run| if off > 0.0 { few(&run, off) } else { run }).collect();
    let corners = runs.iter().map(Vec::len).sum::<usize>() * around.len();
    let mut m = Mesh::with_room(corners, 2 * corners);
    runs.iter().for_each(|run| strips(&mut m, run, &around));
    m
}

/// The outline without repeated points, run so that the body lies to its left.
fn wound(outline: &[P2]) -> Vec<P2> {
    let mut line = outline.to_vec();
    line.dedup_by(|b, a| (a.0 - b.0).hypot(a.1 - b.1) < 1e-7);
    let (Some(&first), Some(&last)) = (line.first(), line.last()) else { return line };
    let closed = first == last || first.0 <= AXIS && last.0 <= AXIS;
    if closed && area(&line) < 0.0 {
        line.reverse();
    }
    line
}

/// The parts of an outline between its edges, each of which bends smoothly.
fn runs(line: &[P2]) -> Vec<Vec<Stop>> {
    let sides: Vec<(P2, f32)> = line
        .windows(2)
        .map(|w| {
            let (r, y) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let long = r.hypot(y);
            ((y / long, -r / long), long)
        })
        .collect();
    let n = sides.len();
    // What the sides before and behind a point have in common there. On the axis
    // the surface has a tip.
    let common = |a: usize, b: usize, at: P2| if at.0 > AXIS { shared(sides[a].0, sides[b].0, [sides[a].1, sides[b].1]) } else { None };
    let ring = n > 2 && line[0] == line[n];
    let around = if ring { common(n - 1, 0, line[0]) } else { None };
    let (mut out, mut run, mut along) = (vec![], vec![], 0.0);
    for (i, &(look, long)) in sides.iter().enumerate() {
        if run.is_empty() {
            run.push(Stop { at: line[i], look: if i == 0 { around.unwrap_or(look) } else { look }, along });
        }
        along += long;
        let on = if i + 1 < n { common(i, i + 1, line[i + 1]) } else { around };
        run.push(Stop { at: line[i + 1], look: on.unwrap_or(look), along });
        if i + 1 == n || on.is_none() {
            out.push(std::mem::take(&mut run));
        }
    }
    out
}

/// The stops that can stand for all of them.
fn few(run: &[Stop], off: f32) -> Vec<Stop> {
    // A place and how far the surface has turned there: both have to fit.
    let (k, mut turned) = (off / LOOK, 0.0);
    let all: Vec<[f32; 3]> = (0..run.len())
        .map(|i| {
            let (a, b) = (run[i.saturating_sub(1)].look, run[i].look);
            turned += (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1);
            [run[i].at.0, run[i].at.1, turned * k]
        })
        .collect();
    thinned(&all, off, |a, b| (all[a][2] - all[b][2]).abs() < BEND * k).into_iter().map(|i| run[i]).collect()
}

/// The surface between the stops of a run, `around` the axis.
fn strips(m: &mut Mesh, run: &[Stop], around: &[(f32, f32)]) {
    let seg = around.len() as u32 - 1;
    let share = |i: u32| TAU * i as f32 / seg as f32;
    let rings: Vec<u32> = run
        .iter()
        .map(|stop| {
            let first = m.p.len() as u32;
            if !stop.on_axis() {
                let ((r, y), (out, up)) = (stop.at, stop.look);
                for (i, (s, c)) in (0..).zip(around) {
                    m.push(v3(r * c, y, r * s), v3(out * c, up, out * s), [share(i) * r, stop.along]);
                }
            }
            first
        })
        .collect();
    for (w, ring) in run.windows(2).zip(rings.windows(2)) {
        let [low, high] = [ring[0], ring[1]];
        match [w[0].on_axis(), w[1].on_axis()] {
            [false, false] => {
                for i in 0..seg {
                    m.tri.push([low + i, high + i, high + i + 1]);
                    m.tri.push([low + i, high + i + 1, low + i + 1]);
                }
            }
            [true, false] => {
                let tip = tip(m, &w[0], around);
                m.tri.extend((0..seg).map(|i| [tip(i), high + i, high + i + 1]));
            }
            [false, true] => {
                let tip = tip(m, &w[1], around);
                m.tri.extend((0..seg).map(|i| [low + i, tip(i), low + i + 1]));
            }
            [true, true] => {}
        }
    }
}

/// The corner of each side of a cone at its tip. A blunt one looks one way all
/// around.
fn tip(m: &mut Mesh, stop: &Stop, around: &[(f32, f32)]) -> impl Fn(u32) -> u32 {
    let first = m.p.len() as u32;
    let ((_, y), (out, up)) = (stop.at, stop.look);
    let blunt = out.abs() < 0.34;
    if blunt {
        m.push(v3(0.0, y, 0.0), V3::Y * up.signum(), [0.0, stop.along]);
    } else {
        for w in around.windows(2) {
            let (s, c) = (w[0].0 + w[1].0, w[0].1 + w[1].1);
            let long = s.hypot(c);
            m.push(v3(0.0, y, 0.0), v3(out * c / long, up, out * s / long), [0.0, stop.along]);
        }
    }
    move |i| if blunt { first } else { first + i }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::{closed, volume};
    use crate::profile::{fillet, spline};
    use std::f32::consts::PI;

    fn vase() -> Vec<P2> {
        let points = [[0.0, 0.0], [3.0, 0.2], [4.0, 3.0], [2.0, 7.0], [2.5, 9.0], [2.0, 8.8], [1.5, 7.0], [3.5, 3.0], [0.0, 0.6]];
        spline(&points, 24).into_iter().map(|[r, y]| (r.max(0.0), y)).collect()
    }

    #[test]
    fn a_body_faces_out_whichever_way_its_outline_runs() {
        let cylinder = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 2.0), (0.0, 2.0)];
        let ring = vec![(2.0, 0.0), (3.0, 0.0), (3.0, 1.0), (2.0, 1.0), (2.0, 0.0)];
        for (line, want) in [(cylinder, TAU), (ring, 5.0 * PI), (vase(), volume(&lathe(&vase(), 96)))] {
            for line in [line.clone(), line.into_iter().rev().collect()] {
                let m = lathe(&line, 96);
                assert!(closed(&m));
                assert!(want > 1.0 && (volume(&m) - want).abs() < 0.002 * want, "{} for {want}", volume(&m));
            }
        }
        // Out and back again it encloses nothing, and has both sides all the same.
        assert_eq!(lathe(&[(4.1, 3.1), (1.7, 4.6), (4.1, 3.1)], 16).tri.len(), 64);
        // An open one looks to the right of its outline.
        assert!(lathe(&[(1.0, 0.0), (0.0, 0.0)], 12).n.iter().all(|n| *n == V3::Y));
        assert!(lathe(&[(0.0, 0.0), (1.0, 0.0)], 12).n.iter().all(|n| *n == -V3::Y));
    }

    /// What is left out lies on a line between what stays, and looks as the
    /// surface does there.
    #[test]
    fn few_rings_do_as_well_as_many() {
        let (all, off) = (lathe(&vase(), 64), 0.01);
        let some = turned(&vase(), 64, off);
        assert!(closed(&some) && some.tri.len() * 2 < all.tri.len(), "{} of {}", some.tri.len(), all.tri.len());
        assert!((volume(&some) / volume(&all) - 1.0).abs() < 5e-3);
        for run in runs(&wound(&vase())) {
            let kept = few(&run, off);
            for Stop { at, look, .. } in run {
                let near = kept.windows(2).map(|w| {
                    let (a, b) = (w[0], w[1]);
                    let way = (b.at.0 - a.at.0, b.at.1 - a.at.1);
                    let t = (((at.0 - a.at.0) * way.0 + (at.1 - a.at.1) * way.1) / (way.0 * way.0 + way.1 * way.1)).clamp(0.0, 1.0);
                    let there = (a.look.0 + (b.look.0 - a.look.0) * t, a.look.1 + (b.look.1 - a.look.1) * t);
                    let turn = (look.0 * there.0 + look.1 * there.1) / there.0.hypot(there.1);
                    ((a.at.0 + way.0 * t - at.0).hypot(a.at.1 + way.1 * t - at.1), turn)
                });
                let (d, turn) = near.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                assert!(d < 1.01 * off && turn > 0.995, "{at:?} is {d} off and looks {} elsewhere", turn.acos());
            }
        }
    }

    #[test]
    fn a_wall_is_flat_up_to_its_rounded_edge() {
        let m = lathe(&fillet(&[(0.0, 0.0), (3.0, 0.0), (3.0, 5.0), (0.0, 5.0)], 0.4, false).p, 48);
        let on = |i: &usize| (m.p[*i].x.hypot(m.p[*i].z) - 3.0).abs() < 1e-5 && m.p[*i].y > 0.3 && m.p[*i].y < 4.7;
        let wall: Vec<usize> = (0..m.p.len()).filter(on).collect();
        assert!(wall.len() > 48 && wall.iter().all(|&i| m.n[i].y.abs() < 1e-6));
        assert!((0..m.p.len()).filter(|&i| m.p[i].y == 5.0).all(|i| m.n[i].y > 0.999));
    }
}
