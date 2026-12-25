//! Overlapping loops made into clean outlines: solids run counter-clockwise,
//! holes clockwise, nothing crosses.

use crate::pen::{add, cross, P};
use std::collections::HashMap;

pub type Loop = Vec<P>;

/// Points closer than this are one.
const SAME: f64 = 1e-3;

pub fn area(l: &[P]) -> f64 {
    let next = l.iter().cycle().skip(1);
    0.5 * l.iter().zip(next).map(|(a, b)| cross(*a, *b)).sum::<f64>()
}

/// Does the loop go around the point?
pub fn contains(l: &[P], p: P) -> bool {
    let next = l.iter().cycle().skip(1);
    let crossings = l.iter().zip(next).filter(|(a, b)| (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0));
    crossings.count() % 2 == 1
}

/// Outlines of the union of solids. A solid is one loop, which may cross
/// itself, or a ring: two loops that run against each other.
pub fn union(solids: &[Vec<Loop>]) -> Vec<Loop> {
    let edges: Vec<(P, P, usize)> = solids
        .iter()
        .enumerate()
        .flat_map(|(s, loops)| loops.iter().flat_map(move |l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()], s))))
        .filter(|(a, b, _)| dist(*a, *b) > SAME)
        .collect();
    // A point is inside a solid that winds around it.
    let inside = |p: P| {
        let mut turns = vec![0; solids.len()];
        for &(a, b, s) in &edges {
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                turns[s] += if b.1 > a.1 { 1 } else { -1 };
            }
        }
        turns.iter().any(|t| *t != 0)
    };
    // Pieces of the edges between their meeting points that have the inside
    // on one hand only, running with it on their left.
    let mut next: HashMap<(i64, i64), Vec<P>> = HashMap::new();
    for (i, &(a, b, _)) in edges.iter().enumerate() {
        let len = dist(a, b);
        let along = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let mut cuts = vec![0.0, len];
        for (j, &(c, d, _)) in edges.iter().enumerate() {
            if i != j {
                meet(a, along, len, c, d, &mut cuts);
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < SAME);
        for w in cuts.windows(2) {
            let (p, q) = (add(a, along, w[0]), add(a, along, w[1]));
            let mid = add(a, along, 0.5 * (w[0] + w[1]));
            let side = |s: f64| inside(add(mid, (-along.1, along.0), s * 0.3 * SAME));
            let (p, q) = match (side(1.0), side(-1.0)) {
                (true, false) => (p, q),
                (false, true) => (q, p),
                _ => continue,
            };
            // Edges that lie on each other count once.
            let ways = next.entry(key(p)).or_default();
            if !ways.iter().any(|o| key(*o) == key(q)) {
                ways.push(q);
            }
        }
    }
    let mut out = vec![];
    let mut starts: Vec<(i64, i64)> = next.keys().copied().collect();
    starts.sort();
    for s in starts {
        while let Some(first) = next.get_mut(&s).and_then(|w| w.pop()) {
            let mut l = vec![first];
            while key(l[l.len() - 1]) != s {
                match next.get_mut(&key(l[l.len() - 1])).and_then(|w| w.pop()) {
                    Some(p) => l.push(p),
                    None => break,
                }
            }
            if area(&l).abs() > 1.0 {
                out.push(l);
            }
        }
    }
    out
}

fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn key(p: P) -> (i64, i64) {
    ((p.0 / (4.0 * SAME)).round() as i64, (p.1 / (4.0 * SAME)).round() as i64)
}

/// Where on the edge from `a` the edge `c`-`d` crosses it, touches it, or
/// begins or ends lying on it.
fn meet(a: P, along: P, len: f64, c: P, d: P, cuts: &mut Vec<f64>) {
    let rel = |p: P| {
        let v = (p.0 - a.0, p.1 - a.1);
        (v.0 * along.0 + v.1 * along.1, cross(along, v))
    };
    let ((s, h), (t, k)) = (rel(c), rel(d));
    let mut cut = |x: f64| {
        if x > 0.0 && x < len {
            cuts.push(x);
        }
    };
    let touch = |h: f64| h.abs() < SAME;
    if touch(h) {
        cut(s);
    }
    if touch(k) {
        cut(t);
    }
    if !touch(h) && !touch(k) && (h > 0.0) != (k > 0.0) {
        cut(s + (t - s) * h / (h - k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, s: f64) -> Vec<Loop> {
        vec![vec![(x, y), (x + s, y), (x + s, y + s), (x, y + s)]]
    }

    #[test]
    fn overlap_and_shared_edges_disappear() {
        // Two that overlap, one that shares a whole edge with the second.
        let u = union(&[square(0.0, 0.0, 10.0), square(5.0, 5.0, 10.0), square(15.0, 5.0, 10.0)]);
        assert_eq!(u.len(), 1);
        assert!((area(&u[0]) - 275.0).abs() < 1e-6, "{}", area(&u[0]));
    }

    #[test]
    fn a_ring_keeps_its_hole_and_a_bar_divides_it() {
        let mut ring = vec![square(0.0, 0.0, 30.0).remove(0), square(10.0, 10.0, 10.0).remove(0)];
        ring[1].reverse();
        let u = union(&[ring.clone()]);
        assert_eq!((u.len(), u.iter().map(|l| area(l)).sum::<f64>().round()), (2, 800.0));
        let bar = vec![vec![(5.0, 14.0), (25.0, 14.0), (25.0, 16.0), (5.0, 16.0)]];
        let u = union(&[ring, bar]);
        assert_eq!((u.len(), u.iter().map(|l| area(l)).sum::<f64>().round()), (3, 820.0));
    }
}
