//! Operations on 2D outlines used by lathes, extrusions and tubes.

use em_base::V3;
use std::cell::Cell;
use std::f32::consts::{PI, TAU};

pub type P2 = (f32, f32);

fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}
fn len(a: P2) -> f32 {
    a.0.hypot(a.1)
}
fn norm(a: P2) -> P2 {
    let l = len(a).max(1e-12);
    (a.0 / l, a.1 / l)
}

/// Centripetal Catmull-Rom curve through `pts`, `per` segments per span.
/// Works on any fixed number of coordinates.
pub fn spline<const D: usize>(pts: &[[f32; D]], per: usize) -> Vec<[f32; D]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let dist = |a: &[f32; D], b: &[f32; D]| (0..D).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt().sqrt().max(1e-6);
    let lerp = |a: &[f32; D], b: &[f32; D], t: f32| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
    let n = pts.len();
    let get = |i: isize| -> [f32; D] {
        if i < 0 {
            lerp(&pts[1], &pts[0], 2.0) // reflect the end point
        } else if i as usize >= n {
            lerp(&pts[n - 2], &pts[n - 1], 2.0)
        } else {
            pts[i as usize]
        }
    };
    let mut out = vec![];
    for i in 0..n as isize - 1 {
        let (a, b, c, d) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        let t1 = dist(&a, &b);
        let t2 = t1 + dist(&b, &c);
        let t3 = t2 + dist(&c, &d);
        for s in 0..per {
            let t = t1 + (t2 - t1) * s as f32 / per as f32;
            let a1: [f32; D] = lerp(&a, &b, t / t1);
            let a2: [f32; D] = lerp(&b, &c, (t - t1) / (t2 - t1));
            let a3: [f32; D] = lerp(&c, &d, (t - t2) / (t3 - t2));
            let b1: [f32; D] = lerp(&a1, &a2, t / t2);
            let b2: [f32; D] = lerp(&a2, &a3, (t - t1) / (t3 - t1));
            out.push(lerp(&b1, &b2, (t - t1) / (t2 - t1)));
        }
    }
    out.push(pts[n - 1]);
    out
}

/// How far, in centimetres, a surface can lie off its place without the closest
/// lens showing it.
pub const CLOSEST: f32 = 0.0012;

/// The same for a thing of this size: a small one may fill the whole picture and
/// more, and then even less is seen.
pub fn unseen(size: f32) -> f32 {
    (size * 4e-4).min(CLOSEST)
}

/// How many straight pieces can stand for an arc of radius `r` that turns by
/// `turn`: fine enough for close-ups of what is large, and no finer than it takes
/// to lie no more than `off` from it.
pub fn pieces(r: f32, turn: f32, off: f32) -> usize {
    let shown = PI / (1.0 - off / r.max(off)).acos();
    let around = (64.0 + 24.0 * r.max(0.0).sqrt()).min(256.0).min(shown).max(8.0);
    (around * turn / TAU).round() as usize
}

/// An outline with round corners.
pub struct Rounded {
    pub p: Vec<P2>,
    /// The corner with the least room, and the radius that it has room for, if
    /// that is less than what was asked for.
    pub short: Option<(P2, f32)>,
}

/// A corner turned by less than this many radians is taken for part of a curve.
const STRAIGHT: f32 = 0.14;

/// The points of an outline without those that stand where the one before does,
/// as the last one does where a formula closes it.
fn once(pts: &[P2], closed: bool) -> Vec<P2> {
    let same = |a: P2, b: P2| len(sub(a, b)) < 1e-6;
    let mut p = pts.to_vec();
    p.dedup_by(|a, b| same(*a, *b));
    if closed && p.len() > 1 && same(p[0], p[p.len() - 1]) {
        p.pop();
    }
    p
}

/// Put arcs of the radius `r` in place of the corners. Two corners share the
/// side between them: where it is too short for both, both get smaller arcs.
pub fn fillet(pts: &[P2], r: f32, closed: bool) -> Rounded {
    if r <= 0.0 || pts.len() < 3 {
        return Rounded { p: pts.to_vec(), short: None };
    }
    let pts = once(pts, closed);
    let n = pts.len();
    let side = |i: usize| len(sub(pts[(i + 1) % n], pts[i % n]));
    // Half the angle at each corner that is to be rounded.
    let half: Vec<Option<f32>> = (0..n).map(|i| {
        if !closed && (i == 0 || i == n - 1) {
            return None;
        }
        let (u, v) = (norm(sub(pts[(i + n - 1) % n], pts[i])), norm(sub(pts[(i + 1) % n], pts[i])));
        let half = 0.5 * (u.0 * v.0 + u.1 * v.1).clamp(-1.0, 1.0).acos();
        (half < 0.5 * (PI - STRAIGHT)).then_some(half)
    }).collect();
    // An arc begins this many times its radius before the corner.
    let ahead = |i: usize| half[i % n].map_or(0.0, |h| 1.0 / h.tan());
    let room = |i: usize| side(i) / (ahead(i) + ahead(i + 1)).max(1e-9);
    let mut short: Option<(P2, f32)> = None;
    let mut out: Vec<P2> = vec![];
    for (i, &p) in pts.iter().enumerate() {
        let Some(half) = half[i] else {
            out.push(p);
            continue;
        };
        let own = r.min(room(i + n - 1)).min(room(i));
        // What the third digit changes is not worth a word.
        if own < 0.995 * r && short.is_none_or(|s| own < s.1) {
            short = Some((p, own));
        }
        let (u, v) = (norm(sub(pts[(i + n - 1) % n], p)), norm(sub(pts[(i + 1) % n], p)));
        let cut = own / half.tan();
        let turn = PI - 2.0 * half;
        // From where it leaves one side, seen from its middle, to the other.
        let r = cut * half.tan();
        let steps = pieces(r, turn, CLOSEST).max(2);
        let from = (p.0 + u.0 * cut, p.1 + u.1 * cut);
        let on = (u.0 * v.1 - u.1 * v.0).signum();
        let out_of = (u.1 * on, -u.0 * on);
        for k in 0..=steps {
            let (s, c) = (turn * k as f32 / steps as f32).sin_cos();
            let q = (from.0 + r * (out_of.0 * (c - 1.0) - u.0 * s), from.1 + r * (out_of.1 * (c - 1.0) - u.1 * s));
            // Where nothing is left of a side, two arcs meet in one point.
            if k > 0 || out.last().is_none_or(|l| len(sub(q, *l)) > 1e-4 * own) {
                out.push(q);
            }
        }
    }
    if closed && out.len() > 3 && len(sub(out[0], out[out.len() - 1])) < 1e-4 * r {
        out.pop();
    }
    Rounded { p: out, short }
}

/// Where two sides of an outline cross, if any do. Touching is no crossing.
pub fn crossing(p: &[P2], closed: bool) -> Option<P2> {
    let sides: Vec<(P2, P2)> = (0..p.len().saturating_sub(!closed as usize)).map(|i| (p[i], p[(i + 1) % p.len()])).collect();
    // How far to the left of a side a point lies.
    let left = |(a, b): (P2, P2), q: P2| {
        let (way, to) = (norm(sub(b, a)), sub(q, a));
        way.0 * to.1 - way.1 * to.0
    };
    // What parts by less than a thousandth of the whole runs side by side: a
    // circle by a formula that goes on a little after once around.
    let wide = |of: fn(&P2) -> f32| p.iter().map(of).fold(f32::NEG_INFINITY, f32::max) - p.iter().map(of).fold(f32::INFINITY, f32::min);
    let least = 1e-3 * wide(|q| q.0).max(wide(|q| q.1));
    let parted = |a: f32, b: f32| a.min(b) < -least && a.max(b) > least;
    sides.iter().enumerate().find_map(|(i, &side)| {
        sides[..i].iter().find_map(|&other| {
            let (from, to) = (left(other, side.0), left(other, side.1));
            let cross = parted(from, to) && parted(left(side, other.0), left(side, other.1));
            let (t, d) = (from / (from - to), sub(side.1, side.0));
            cross.then(|| (side.0.0 + d.0 * t, side.0.1 + d.1 * t))
        })
    })
}

/// Turn an open outer profile (axis at the bottom, out, up to the rim) into a
/// closed wall of thickness `t` with a rounded rim, ending back on the axis.
/// A profile that begins away from the axis has no floor: its wall is open at
/// both ends, with a second rim.
pub fn shell(outer: &[P2], t: f32) -> Vec<P2> {
    let mut outer = outer.to_vec();
    outer.dedup_by(|b, a| len(sub(*a, *b)) < 1e-5);
    let n = outer.len();
    if n < 2 {
        return outer;
    }
    // Left of travel: towards the inside.
    let normal = |i: usize| {
        let d = norm(sub(outer[i + 1], outer[i]));
        (-d.1, d.0)
    };
    let inner: Vec<P2> = (0..n)
        .map(|i| {
            let (a, b) = (normal(i.saturating_sub(1)), normal(i.min(n - 2)));
            // A mitre: as far from the wall before the corner as from the one
            // behind it.
            let m = norm((a.0 + b.0, a.1 + b.1));
            let k = t / (m.0 * a.0 + m.1 * a.1).max(0.35);
            ((outer[i].0 + m.0 * k).max(0.0), outer[i].1 + m.1 * k)
        })
        .collect();
    // Half circle from one side of the wall to the other.
    let rim = |from: P2, to: P2| {
        let c = ((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        let r = (from.0 - c.0, from.1 - c.1);
        (1..8).map(move |k| {
            let (s, cs) = (PI * k as f32 / 8.0).sin_cos();
            (c.0 + r.0 * cs - r.1 * s, c.1 + r.1 * cs + r.0 * s)
        })
    };
    let mut out = outer.clone();
    out.extend(rim(outer[n - 1], inner[n - 1]));
    out.extend(inner.iter().rev());
    if outer[0].0 > 1e-3 {
        out.extend(rim(inner[0], outer[0]));
        out.push(outer[0]);
    } else if let Some(l) = out.last_mut() {
        l.0 = 0.0;
    }
    out
}

/// Twice the area enclosed, positive when x turns towards y.
pub fn area(p: &[P2]) -> f32 {
    // Seen from one of its corners, for far away a small outline is lost in what
    // the numbers are off.
    let at = |i: usize| (p[i % p.len()].0 - p[0].0, p[i % p.len()].1 - p[0].1);
    (0..p.len()).map(|i| (at(i), at(i + 1))).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
}

/// One outline running around the first loop and, over bridges of no width,
/// around each of the holes that follow.
pub fn joined(loops: &[Vec<P2>]) -> Vec<P2> {
    let mut out = loops[0].clone();
    for hole in &loops[1..] {
        let gap = |&(i, j): &(usize, usize)| (out[i].0 - hole[j].0).hypot(out[i].1 - hole[j].1);
        let pairs = (0..out.len()).flat_map(|i| (0..hole.len()).map(move |j| (i, j)));
        let Some((i, j)) = pairs.min_by(|a, b| gap(a).total_cmp(&gap(b))) else { continue };
        let around = (0..=hole.len()).map(|k| hole[(j + k) % hole.len()]);
        let path: Vec<P2> = around.chain([out[i]]).collect();
        out.splice(i + 1..i + 1, path);
    }
    out
}

/// Triangles covering a simple outline, by cutting off its ears.
pub fn triangulate(p: &[P2]) -> Vec<[u32; 3]> {
    let cross = |a: P2, b: P2, c: P2| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let s = area(p).signum();
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = vec![];
    let (mut i, mut tried) = (0, 0);
    while idx.len() > 3 {
        let n = idx.len();
        let at = [(i + n - 1) % n, i % n, (i + 1) % n].map(|k| idx[k]);
        let [a, b, c] = at.map(|k| p[k]);
        let ear = cross(a, b, c) * s > 0.0
            && idx.iter().map(|&k| p[k]).all(|q| {
                q == a || q == b || q == c || cross(a, b, q) * s < 0.0 || cross(b, c, q) * s < 0.0 || cross(c, a, q) * s < 0.0
            });
        // Outlines that cross themselves may run out of ears.
        if ear || tried > n {
            out.push(at.map(|k| k as u32));
            idx.remove(i % n);
            tried = 0;
        } else {
            tried += 1;
        }
        // Moving on after a cut keeps the triangles from forming a fan.
        i = (i + 1) % idx.len();
    }
    if let [a, b, c] = idx[..] {
        out.push([a, b, c].map(|k| k as u32));
    }
    out
}

/// Which points can stand for all of them, if none may lie farther than `off`
/// from the straight lines between those: the first, the last, and as few in
/// between as `reach`, which has a say in every single line, allows.
pub fn thinned<const D: usize>(pts: &[[f32; D]], off: f32, reach: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    let close = |a: usize, b: usize| {
        let way: [f32; D] = std::array::from_fn(|c| pts[b][c] - pts[a][c]);
        let long = way.iter().map(|w| w * w).sum::<f32>().max(1e-20);
        pts[a + 1..b].iter().all(|p| {
            let t = ((0..D).map(|c| (p[c] - pts[a][c]) * way[c]).sum::<f32>() / long).clamp(0.0, 1.0);
            (0..D).map(|c| (p[c] - pts[a][c] - way[c] * t).powi(2)).sum::<f32>() <= off * off
        })
    };
    fewest(pts.len(), |a, b| reach(a, b) && close(a, b))
}

/// Which of `n` in a row can stand for all of them: the first, the last, and in
/// between those that it takes if `fits` tells whether a straight line from one to
/// another can stand for what lies between them.
pub fn fewest(n: usize, fits: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    let mut kept: Vec<usize> = (0..n.min(1)).collect();
    while let Some(&from) = kept.last().filter(|&&k| k + 1 < n) {
        let to = (from + 2..n).take_while(|&to| fits(from, to)).last();
        kept.push(to.unwrap_or(from + 1));
    }
    kept
}

/// Bends up to this much, radians, are smooth to the eye, and more are edges. That is a little less than what makes an edge of a surface,
/// see `shapes::CREASE`.
const SMOOTH: f32 = 0.6;
/// No more points in a row are left out.
const ROW: usize = 64;

/// The same line for a glance at it, within `by` of all its points. What is round stays round, unless it is too small for
/// anybody to tell, and the points at which it goes farthest along an axis stay where they are.
pub fn glanced<const D: usize>(pts: &[[f32; D]], by: f32) -> Vec<[f32; D]> {
    let n = pts.len();
    if by <= 0.0 || n < 3 {
        return pts.to_vec();
    }
    let less = |a: usize, b: usize| -> [f32; D] { std::array::from_fn(|k| pts[a][k] - pts[b][k]) };
    let dot = |a: &[f32; D], b: &[f32; D]| (0..D).map(|k| a[k] * b[k]).sum::<f32>();
    let mut stays = vec![false; n];
    for k in 0..D {
        let ends = (0..n).fold([0, 0], |[lo, hi], i| [if pts[i][k] < pts[lo][k] { i } else { lo }, if pts[i][k] > pts[hi][k] { i } else { hi }]);
        ends.into_iter().for_each(|i| stays[i] = true);
    }
    let bend = |a: &[f32; D], b: &[f32; D]| dot(a, b) < SMOOTH.cos() * (dot(a, a) * dot(b, b)).sqrt();
    let way = |i: usize| less(i + 1, i);
    // The last two points that stay: one asks from each of them in turn.
    let last = Cell::new([0, 0]);
    // Whether the line may run straight from one point that stays to another, if none between them is too far off.
    let may = |from: usize, to: usize| {
        if last.get()[1] != from {
            last.set([last.get()[1], from]);
        }
        let along = less(to, from);
        // Where it was round at either end it has to stay so, with what comes before and with the least that can come after.
        let round = |i: usize| i > 0 && i + 1 < n && !bend(&way(i - 1), &way(i));
        let kinks = || round(from) && bend(&less(from, last.get()[0]), &along) || round(to) && bend(&along, &way(to));
        let bends = || dot(&along, &along) > 9.0 * by * by && (bend(&way(from), &way(to - 1)) || kinks());
        to - from <= ROW && !stays[from + 1..to].contains(&true) && !bends()
    };
    thinned(pts, by, may).into_iter().map(|i| pts[i]).collect()
}

/// Convenience for tubes: spline through points with radii.
pub fn spline3(pts: &[(V3, f32)], per: usize) -> Vec<(V3, f32)> {
    let raw: Vec<[f32; 4]> = pts.iter().map(|(p, r)| [p.x, p.y, p.z, *r]).collect();
    spline(&raw, per).into_iter().map(|[x, y, z, r]| (V3::new(x, y, z), r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulation_covers_a_concave_outline() {
        let l = [(0.0, 0.0), (3.0, 0.0), (3.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)];
        let t = triangulate(&l);
        let area: f32 = t
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| l[i as usize]);
                0.5 * ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0))
            })
            .sum();
        assert_eq!(t.len(), 4);
        assert!((area - 5.0).abs() < 1e-5);
    }

    #[test]
    fn a_small_outline_far_away_is_as_large_as_it_is() {
        for at in [0.0, 7315.0, -4e5] {
            let square = [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)].map(|p| (p.0 + at, p.1 + at));
            assert_eq!(area(&square), 0.5, "{at}");
        }
    }

    #[test]
    fn a_line_with_fewer_points_runs_where_it_did() {
        // Up a wall, over a round rim and down a wave, all of it told by far more points than it takes.
        let mut line: Vec<[f32; 2]> = (0..50).map(|i| [0.0, i as f32 * 0.2]).collect();
        line.extend((0..=60).map(|i| (std::f32::consts::PI * i as f32 / 60.0).sin_cos()).map(|(s, c)| [2.0 - 2.0 * c, 10.0 + 2.0 * s]));
        line.extend((1..200).map(|i| i as f32 * 0.1).map(|x| [4.0 + 0.3 * x, 10.0 + (x * 0.5).sin() * 0.4]));
        for (by, most) in [(0.01, 80), (0.05, 40), (0.3, 20)] {
            let few = glanced(&line, by);
            assert!(few.len() < most && few.first() == line.first() && few.last() == line.last(), "{} points for {by}", few.len());
            for p in &line {
                let gap = |s: &[[f32; 2]]| {
                    let (a, b) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [p[0] - s[0][0], p[1] - s[0][1]]);
                    let t = ((a[0] * b[0] + a[1] * b[1]) / (a[0] * a[0] + a[1] * a[1])).clamp(0.0, 1.0);
                    (b[0] - a[0] * t).hypot(b[1] - a[1] * t)
                };
                let off = few.windows(2).map(gap).fold(f32::MAX, f32::min);
                assert!(off < by * 1.01, "{p:?} is {off} away from it, for {by}");
            }
            let top = |l: &[[f32; 2]]| l.iter().fold(0.0f32, |m, p| m.max(p[1]));
            assert_eq!(top(&few), top(&line));
        }
        assert_eq!(glanced(&line, 0.0).len(), line.len());
        // Corners are corners.
        assert_eq!(glanced(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [2.0, 2.0]], 0.1), [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0]]);
    }

    #[test]
    fn a_rounded_corner_is_an_arc() {
        // A right angle, a sharp one, a blunt one and one that turns the other way.
        let zigzag = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (2.0, 4.0), (-3.0, 12.0), (-9.0, 14.0)];
        let line = fillet(&zigzag, 1.5, false).p;
        assert_eq!((line[0], line[line.len() - 1]), (zigzag[0], zigzag[5]));
        for (i, w) in zigzag.windows(3).enumerate() {
            // The middle of the arc lies as far from both sides as each of its points from it.
            let (u, v) = (norm(sub(w[0], w[1])), norm(sub(w[2], w[1])));
            let sine = ((1.0 - (u.0 * v.0 + u.1 * v.1)) * 0.5).sqrt();
            let b = norm((u.0 + v.0, u.1 + v.1));
            let middle = (w[1].0 + b.0 * 1.5 / sine, w[1].1 + b.1 * 1.5 / sine);
            let near = line.iter().filter(|p| len(sub(**p, middle)) < 1.501).count();
            assert!(near >= 3, "corner {i} has {near} points");
            assert!(line.iter().all(|p| len(sub(*p, middle)) > 1.499), "corner {i} is cut too deep");
        }
    }

    #[test]
    fn round_corners_are_arcs_as_large_as_asked() {
        // A shaft on a flange: every corner by itself.
        let shaft = [(0.0, 0.0), (1.0, 0.0), (1.0, 0.5), (0.5, 0.5), (0.5, 3.0), (0.0, 3.0)];
        let centres = [(0.8, 0.2), (0.8, 0.3), (0.7, 0.7), (0.3, 2.8)];
        let Rounded { p, short } = fillet(&shaft, 0.2, false);
        let each = (p.len() - 2) / 4;
        assert!(each > 6 && p.len() == 2 + 4 * each && short.is_none());
        for (k, c) in centres.iter().enumerate() {
            let arc = &p[1 + each * k..][..each];
            assert!(arc.iter().all(|q| (len(sub(*q, *c)) - 0.2).abs() < 1e-5), "{arc:?} around {c:?}");
        }
        // The side between two corners is as long as both need together.
        let p = fillet(&shaft, 0.25, false);
        assert!(p.short.is_none() && p.p.windows(2).all(|w| len(sub(w[0], w[1])) > 1e-3));
        // With a longer reach they get what there is, and that is told.
        let Some((at, most)) = fillet(&shaft, 0.3, false).short else { panic!("there is no room") };
        assert!((most - 0.25).abs() < 1e-5 && at == (1.0, 0.0), "{at:?} {most}");
        // Round all the way: a square becomes a circle, also one that comes back
        // to where it began.
        let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)];
        for points in [&square[..], &square[..5]] {
            let p = fillet(points, 1.0, true).p;
            assert!(p.len() >= 40 && p.iter().all(|q| (len(*q) - 1.0).abs() < 1e-5) && p.first() != p.last());
        }
    }

    #[test]
    fn an_outline_tells_where_it_crosses_itself() {
        let bow = [(0.0, 0.0), (4.0, 4.0), (4.0, 0.0), (0.0, 4.0)];
        assert!(crossing(&bow, true).is_some_and(|at| len(sub(at, (2.0, 2.0))) < 1e-5));
        // Only the side that closes it does.
        let hook = [(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (2.0, 2.0), (2.0, 0.5), (3.0, 1.0)];
        assert_eq!(crossing(&hook, false), None);
        assert!(crossing(&hook, true).is_some_and(|at| len(sub(at, (2.0, 2.0 / 3.0))) < 1e-5));
        // Corners in order, a slit there and back, a corner on a side, and a
        // circle that is more than one.
        let square = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        let slit = [(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (2.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        let touch = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (2.0, 0.0), (0.0, 4.0)];
        let circle: Vec<P2> = (0..200).map(|i| (6.3 * i as f32 / 199.0).sin_cos()).map(|(s, c)| (5.0 + 3.0 * c, 3.0 * s)).collect();
        for p in [&square[..], &slit, &touch, &circle, &[]] {
            assert_eq!(crossing(p, true), None, "{p:?}");
        }
    }

    #[test]
    fn what_is_round_gets_no_edges_where_points_are_left_out() {
        // Half a circle told by few points or by many, between two walls.
        for steps in [6, 7, 8, 9, 11, 16, 40, 60] {
            let mut line = vec![[-1.0, -5.0]];
            line.extend((0..=steps).map(|i| std::f32::consts::PI * (i as f32 / steps as f32 - 0.5)).map(|a| [a.sin(), a.cos()]));
            line.push([1.0, -5.0]);
            for by in [0.01, 0.05, 0.1] {
                let few = glanced(&line, by);
                let most = few.windows(3).map(|w| ((w[1][0] - w[0][0]).atan2(w[1][1] - w[0][1]) - (w[2][0] - w[1][0]).atan2(w[2][1] - w[1][1])).abs()).fold(0.0, f32::max);
                assert!(most < crate::shapes::CREASE, "{steps} steps, {by}: {most} in {few:?}");
            }
        }
    }

    #[test]
    fn spline_passes_through_its_points() {
        let p = [[0.0, 0.0], [1.0, 2.0], [3.0, 2.0], [4.0, 0.0]];
        let s = spline(&p, 8);
        assert_eq!(s.len(), 25);
        assert_eq!((s[0], s[24]), (p[0], p[3]));
        assert!((s[8][0] - 1.0).abs() < 1e-5 && (s[16][1] - 2.0).abs() < 1e-5);
    }
}
