//! One outline of several that overlap. A thing may be made of solids that reach
//! into one another, as the spokes of a wheel do into its rim, or of one that
//! reaches into itself, as a wire does that is bent to a ring: what is drawn of a
//! cut through it is where all of that ends.

use em_body::curve::P2;
use std::collections::HashMap;

/// Where two lines cross, on one of them: how far along its side, which crossing
/// it is, and by how much it is deeper in what is solid behind it.
struct Crossing {
    side: usize,
    along: f64,
    number: usize,
    deeper: i32,
}

/// A stretch of a line between two crossings, by their numbers.
struct Piece {
    from: usize,
    to: usize,
    points: Vec<P2>,
}

/// Outlines around all that lies within `loops`. Each of them has what is solid
/// to its left, or all have it to their right where a wall is so thin that its
/// sides have changed places. `near` is how far a point may be from where it was,
/// and what is not further apart than a part of that is one.
pub fn united(loops: Vec<Vec<P2>>, near: f64) -> Vec<Vec<P2>> {
    let boxes: Vec<[P2; 2]> = loops.iter().map(|l| around(l)).collect();
    // To see which cross, each grows by a hair, and none as much as another: so
    // what only touches overlaps, and no two run along the same line.
    let grown: Vec<Vec<P2>> = loops.iter().enumerate().map(|(k, l)| grown(l, near * (0.1 + 0.1 * (k as f64 * 0.618_034).fract()))).collect();
    let crossings = crossings(&grown);
    let mut whole = vec![];
    // Those with nothing to their right, and those with nothing to their left.
    let mut pieces = [vec![], vec![]];
    let kind = |right: i32| [0, -1].iter().position(|&r| r == right);
    for (i, l) in grown.iter().enumerate() {
        // Behind its longest side one sees best what is there.
        let long = |k: usize| (l[(k + 1) % l.len()][0] - l[k][0]).hypot(l[(k + 1) % l.len()][1] - l[k][1]);
        let side = (0..l.len()).max_by(|&a, &b| long(a).total_cmp(&long(b))).expect("it has sides");
        let near = (0..grown.len()).filter(|&k| meet(&boxes[i], &boxes[k]));
        let own = &crossings[i];
        // Of the crossings that stand in order the ones ahead of the middle of
        // that side come last.
        let ahead = own.iter().position(|c| (c.side, c.along) > (side, 0.5)).unwrap_or(0);
        let mut right: i32 = near.map(|k| turns(&grown[k], l[side], l[(side + 1) % l.len()], (k == i).then_some(side))).sum();
        if own.is_empty() {
            whole.extend(kind(right).map(|k| turned(loops[i].clone(), k == 1)));
        }
        for k in 0..own.len() {
            let (c, next) = (&own[(ahead + k) % own.len()], &own[(ahead + k + 1) % own.len()]);
            right += c.deeper;
            let Some(kind) = kind(right) else { continue };
            let n = l.len();
            let sides = (next.side + n - c.side) % n;
            let around = sides == 0 && next.along <= c.along;
            let corners = (1..=if around { n } else { sides }).map(|k| loops[i][(c.side + k) % n]);
            pieces[kind].push(Piece { from: c.number, to: next.number, points: [at(l, c)].into_iter().chain(corners).collect() });
        }
    }
    for (pieces, backwards) in pieces.into_iter().zip([false, true]) {
        // One ends where another begins. If rounding has it otherwise, all stays
        // as it was.
        let Some(lines) = linked(pieces) else { return loops };
        whole.extend(lines.into_iter().map(|l| turned(l, backwards)));
    }
    whole
}

/// Loops of pieces that follow each other.
fn linked(mut pieces: Vec<Piece>) -> Option<Vec<Vec<P2>>> {
    let mut begins: HashMap<usize, usize> = pieces.iter().enumerate().map(|(k, p)| (p.from, k)).collect();
    let mut out = vec![];
    for k in 0..pieces.len() {
        let first = pieces[k].from;
        if begins.remove(&first).is_none() {
            continue;
        }
        let (mut line, mut end) = (std::mem::take(&mut pieces[k].points), pieces[k].to);
        while end != first {
            let next = begins.remove(&end)?;
            line.append(&mut pieces[next].points);
            end = pieces[next].to;
        }
        out.push(line);
    }
    Some(out)
}

fn turned(mut l: Vec<P2>, backwards: bool) -> Vec<P2> {
    if backwards {
        l.reverse();
    }
    l
}

fn around(points: &[P2]) -> [P2; 2] {
    points.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[lo, hi], p| [[lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]])
}

fn meet(a: &[P2; 2], b: &[P2; 2]) -> bool {
    (0..2).all(|k| a[0][k] <= b[1][k] + 1e-3 && b[0][k] <= a[1][k] + 1e-3)
}

fn sides(l: &[P2]) -> impl Iterator<Item = (P2, P2)> + '_ {
    l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| (*a, *b))
}

/// Above 0 if `p` is to the left of the line from `a` to `b`.
fn left(a: P2, b: P2, p: P2) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// How many times `l` goes against the clock around what is just to the right of
/// the middle of the side from `a` to `b`, which may be one of its own.
fn turns(l: &[P2], a: P2, b: P2, own: Option<usize>) -> i32 {
    let from = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
    let to = [from[0] + b[1] - a[1], from[1] + a[0] - b[0]];
    let turn = |(k, (a, b)): (usize, (P2, P2))| match (left(from, to, a) < 0.0, left(from, to, b) < 0.0) {
        (true, false) => i32::from(left(a, b, from) > 0.0),
        (false, true) => -i32::from(left(a, b, from) < 0.0),
        _ => 0,
    } * i32::from(own != Some(k));
    sides(l).enumerate().map(turn).sum()
}

/// With every side moved outwards, away from what is solid.
fn grown(l: &[P2], by: f64) -> Vec<P2> {
    let n = l.len();
    let out = |a: P2, b: P2| {
        let long = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-30);
        [(b[1] - a[1]) / long, (a[0] - b[0]) / long]
    };
    (0..n)
        .map(|i| {
            let (u, v) = (out(l[(i + n - 1) % n], l[i]), out(l[i], l[(i + 1) % n]));
            // A sharp corner would go far.
            let k = by / (1.0 + u[0] * v[0] + u[1] * v[1]).max(0.5);
            [l[i][0] + k * (u[0] + v[0]), l[i][1] + k * (u[1] + v[1])]
        })
        .collect()
}

fn at(l: &[P2], c: &Crossing) -> P2 {
    let (a, b) = (l[c.side], l[(c.side + 1) % l.len()]);
    [a[0] + (b[0] - a[0]) * c.along, a[1] + (b[1] - a[1]) * c.along]
}

/// Where each of `loops` crosses others or itself, in order along it.
fn crossings(loops: &[Vec<P2>]) -> Vec<Vec<Crossing>> {
    struct Side {
        of: usize,
        number: usize,
        a: P2,
        b: P2,
        reach: [P2; 2],
    }
    let mut all: Vec<Side> = loops.iter().enumerate().flat_map(|(of, l)| sides(l).enumerate().map(move |(number, (a, b))| Side { of, number, a, b, reach: around(&[a, b]) })).collect();
    all.sort_by(|s, t| s.reach[0][0].total_cmp(&t.reach[0][0]));
    let mut out: Vec<Vec<Crossing>> = loops.iter().map(|_| vec![]).collect();
    let mut open: Vec<usize> = vec![];
    let mut count = 0;
    for (i, s) in all.iter().enumerate() {
        open.retain(|&k| all[k].reach[1][0] >= s.reach[0][0]);
        // Neighbours have a corner in common and do not cross.
        let beside = |t: &Side| t.of == s.of && [1, loops[s.of].len() - 1].contains(&t.number.abs_diff(s.number));
        for t in open.iter().map(|&k| &all[k]).filter(|t| t.reach[0][1] <= s.reach[1][1] && s.reach[0][1] <= t.reach[1][1] && !beside(t)) {
            let (a, b) = (left(t.a, t.b, s.a), left(t.a, t.b, s.b));
            let (c, d) = (left(s.a, s.b, t.a), left(s.a, s.b, t.b));
            if (a >= 0.0) == (b >= 0.0) || (c >= 0.0) == (d >= 0.0) {
                continue;
            }
            // Whoever comes from the right of the other goes into its solid.
            let deeper = if a < b { 1 } else { -1 };
            out[s.of].push(Crossing { side: s.number, along: a / (a - b), number: count, deeper });
            out[t.of].push(Crossing { side: t.number, along: c / (c - d), number: count, deeper: -deeper });
            count += 1;
        }
        open.push(i);
    }
    out.iter_mut().for_each(|l| l.sort_by(|a, b| a.side.cmp(&b.side).then(a.along.total_cmp(&b.along))));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEAR: f64 = 1e-5;

    fn square(x: f64, y: f64, wide: f64, high: f64) -> Vec<P2> {
        vec![[x, y], [x + wide, y], [x + wide, y + high], [x, y + high]]
    }

    fn hole(mut l: Vec<P2>) -> Vec<P2> {
        l.reverse();
        l
    }

    /// What the outlines that are left go around, the smallest first.
    fn left_of(loops: Vec<Vec<P2>>) -> Vec<f64> {
        let area = |l: &Vec<P2>| 0.5 * sides(l).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>();
        let mut out: Vec<f64> = united(loops, NEAR).iter().map(area).collect();
        out.sort_by(f64::total_cmp);
        out
    }

    fn are(found: &[f64], want: &[f64]) {
        assert!(found.len() == want.len() && found.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3), "{found:?} and not {want:?}");
    }

    #[test]
    fn what_overlaps_or_touches_has_one_outline() {
        are(&left_of(vec![square(0.0, 0.0, 2.0, 2.0), square(1.0, 1.0, 2.0, 2.0)]), &[7.0]);
        are(&left_of(vec![square(0.0, 0.0, 2.0, 2.0), square(2.0, 0.0, 2.0, 2.0)]), &[8.0]);
        are(&left_of(vec![square(0.0, 0.0, 4.0, 1.0), square(1.0, 0.0, 1.0, 3.0), square(3.0, -1.0, 1.0, 2.0)]), &[7.0]);
        are(&left_of(vec![square(0.0, 0.0, 2.0, 2.0), square(2.1, 0.0, 2.0, 2.0)]), &[4.0, 4.0]);
        are(&left_of(vec![square(0.0, 0.0, 2.0, 2.0); 2]), &[4.0]);
    }

    #[test]
    fn what_is_within_a_solid_is_not_seen_and_a_hole_is() {
        let plate = || vec![square(0.0, 0.0, 9.0, 9.0), hole(square(2.0, 2.0, 5.0, 5.0))];
        are(&left_of([plate(), vec![square(0.5, 0.5, 1.0, 1.0)]].concat()), &[-25.0, 81.0]);
        are(&left_of([plate(), vec![square(3.0, 3.0, 1.0, 1.0)]].concat()), &[-25.0, 1.0, 81.0]);
        // A bar across the hole makes two of it, and one that fills it none.
        are(&left_of([plate(), vec![square(1.0, 4.0, 7.0, 1.0)]].concat()), &[-10.0, -10.0, 81.0]);
        are(&left_of([plate(), vec![square(1.0, 1.0, 7.0, 7.0)]].concat()), &[81.0]);
    }

    /// A wire around a square, whose end reaches over its beginning, and one
    /// across which it lies.
    #[test]
    fn what_reaches_into_itself_has_one_outline() {
        let wire = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, -1.0], [1.0, -1.0], [1.0, 9.0], [9.0, 9.0], [9.0, 1.0], [0.0, 1.0]];
        are(&left_of(vec![wire.clone()]), &[-64.0, 101.0]);
        are(&left_of(vec![wire, square(4.0, -2.0, 1.0, 14.0)]), &[-32.0, -24.0, 105.0]);
    }

    #[test]
    fn a_wall_whose_sides_have_changed_places_is_still_seen() {
        are(&left_of(vec![square(1.0, 1.0, 8.0, 8.0), hole(square(0.9, 0.9, 8.2, 8.2))]), &[-64.0, 67.24]);
        // The inner side leaves the wall on the right: there it is a piece of its own.
        are(&left_of(vec![square(0.0, 0.0, 10.0, 10.0), hole(square(1.0, 1.0, 9.5, 8.0))]), &[4.0, 28.0]);
    }

    #[test]
    fn a_wheel_is_one_piece() {
        let round = |r: f64, n: usize| (0..n).map(|k| k as f64 / n as f64 * std::f64::consts::TAU).map(|a| [r * a.cos(), r * a.sin()]).collect::<Vec<P2>>();
        let spoke = |k: usize| {
            let (s, c) = (k as f64 * std::f64::consts::TAU / 5.0 + 0.1).sin_cos();
            square(0.0, -0.2, 4.5, 0.4).into_iter().map(|[x, y]| [c * x - s * y, s * x + c * y]).collect::<Vec<P2>>()
        };
        let wheel = [vec![round(5.0, 90), hole(round(4.0, 80)), round(1.0, 40)], (0..5).map(spoke).collect()].concat();
        let found = left_of(wheel);
        assert!(found.len() == 6 && found[..5].iter().all(|a| (a - found[0]).abs() < 0.02 && *a < -7.0) && found[5] > 78.0, "{found:?}");
    }
}
