//! What lies within outlines that cross or touch each other, or themselves.
//!
//! Where a wall is thicker than its bend is wide, and where parts were put into each
//! other, a surface runs through itself, and so does its outline in a cut. Lines straight
//! up through all corners and crossings part the plane into strips. In each strip the
//! sides lie one above the other, and counting them from below tells what is within.

use crate::profile::P2;

/// A side from its left end to its right one, and 1 if its outline goes that way or -1.
struct Side {
    left: [f64; 2],
    right: [f64; 2],
    way: i32,
}

impl Side {
    fn new([a, b]: [P2; 2]) -> Option<Side> {
        let [a, b] = [a, b].map(|p| [p.0 as f64, p.1 as f64]);
        let (left, right, way) = if a[0] < b[0] { (a, b, 1) } else { (b, a, -1) };
        (left[0] < right[0]).then_some(Side { left, right, way })
    }

    /// How high it lies at `x`.
    fn at(&self, x: f64) -> f64 {
        let k = (x - self.left[0]) / (self.right[0] - self.left[0]);
        self.left[1] * (1.0 - k) + self.right[1] * k
    }

    /// Where it crosses another one that begins no further left.
    fn crosses(&self, o: &Side) -> Option<f64> {
        let ends = [o.left[0], self.right[0].min(o.right[0])];
        let [a, b] = ends.map(|x| self.at(x) - o.at(x));
        (a * b < 0.0).then(|| ends[0] + (ends[1] - ends[0]) * a / (a - b))
    }
}

/// Triangles over all that `loops` go around at least once more from x towards y than the
/// other way, and their corners. Each place is covered once.
pub(super) fn strips(loops: &[Vec<P2>]) -> (Vec<P2>, Vec<[u32; 3]>) {
    let mut sides: Vec<Side> = loops.iter().flat_map(|o| (0..o.len()).filter_map(|i| Side::new([o[i], o[(i + 1) % o.len()]]))).collect();
    sides.sort_by(|a, b| a.left[0].total_cmp(&b.left[0]));
    let mut lines: Vec<f64> = sides.iter().flat_map(|s| [s.left[0], s.right[0]]).collect();
    for (k, s) in sides.iter().enumerate() {
        lines.extend(sides[k + 1..].iter().take_while(|o| o.left[0] < s.right[0]).filter_map(|o| s.crosses(o)));
    }
    lines.sort_by(f64::total_cmp);
    lines.dedup();

    let (mut p, mut tri) = (vec![], vec![]);
    let mut end = |low: usize, high: usize, from: f64, to: f64| {
        let first = p.len() as u32;
        let [a, b] = [from, to].map(|x| [low, high].map(|s| (x as f32, sides[s].at(x) as f32)));
        p.extend([a[0], b[0], b[1], a[1]]);
        tri.extend([(b[0].1 < b[1].1).then_some([first, first + 1, first + 2]), (a[0].1 < a[1].1).then_some([first, first + 2, first + 3])].into_iter().flatten());
    };
    // What is within runs on from strip to strip for as long as it lies between the
    // same two sides.
    let (mut open, mut across, mut next): (Vec<(usize, usize, f64)>, Vec<usize>, usize) = (vec![], vec![], 0);
    for x in lines.windows(2) {
        across.retain(|&s| sides[s].right[0] > x[0]);
        while sides.get(next).is_some_and(|s| s.left[0] <= x[0]) {
            across.push(next);
            next += 1;
        }
        let middle = |s: &usize| sides[*s].at((x[0] + x[1]) * 0.5);
        across.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
        let (mut within, mut count, mut low) = (vec![], 0, 0);
        for &s in &across {
            let was = count;
            count += sides[s].way;
            match (was > 0, count > 0) {
                (false, true) => low = s,
                (true, false) => within.push((low, s)),
                _ => (),
            }
        }
        open.retain(|&(low, high, from)| {
            let on = within.contains(&(low, high));
            if !on {
                end(low, high, from, x[0]);
            }
            on
        });
        for (low, high) in within {
            if !open.iter().any(|o| (o.0, o.1) == (low, high)) {
                open.push((low, high, x[0]));
            }
        }
    }
    let last = lines.last().copied().unwrap_or(0.0);
    open.into_iter().for_each(|(low, high, from)| end(low, high, from, last));
    (p, tri)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    fn turn(a: P2, b: P2, c: P2) -> f32 {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    }

    /// How often outlines go around a place.
    fn around(loops: &[Vec<P2>], q: P2) -> i32 {
        let side = |(a, b): (P2, P2)| match (a.1 <= q.1, b.1 <= q.1) {
            (true, false) if turn(a, b, q) > 0.0 => 1,
            (false, true) if turn(a, b, q) < 0.0 => -1,
            _ => 0,
        };
        loops.iter().flat_map(|o| (0..o.len()).map(|i| (o[i], o[(i + 1) % o.len()]))).map(side).sum()
    }

    #[test]
    fn each_place_within_is_covered_once() {
        let square = |x: f32, y: f32, r: f32| vec![(x - r, y - r), (x + r, y - r), (x + r, y + r), (x - r, y + r)];
        let mut rng = Rng::new(3);
        let mut any = |n: usize| (0..n).map(|_| (rng.range(-3.0, 3.0), rng.range(-3.0, 3.0))).collect::<Vec<P2>>();
        let back = |mut o: Vec<P2>| {
            o.reverse();
            o
        };
        for loops in [
            vec![square(0.0, 0.0, 1.0), square(1.0, 1.0, 1.0)],
            // They touch along a side, and a hole touches its outline.
            vec![square(0.0, 0.0, 1.0), square(2.0, 0.5, 1.0), back(square(-0.5, -0.5, 0.5))],
            // A hole that is over the edge, and one that is not in anything.
            vec![square(0.0, 0.0, 2.0), back(square(2.0, 0.0, 1.0)), back(square(-3.0, 0.0, 0.5))],
            // A bend tighter than the wall is thick.
            vec![vec![(-3.0, 1.0), (0.0, 1.0), (-1.0, 0.0), (-1.0, 3.0), (-3.0, 3.0)]],
            vec![any(5)],
            vec![any(12)],
            vec![any(40), any(9)],
        ] {
            let (p, tri) = strips(&loops);
            for q in any(3000) {
                let over = tri.iter().map(|t| t.map(|i| p[i as usize])).filter(|&[a, b, c]| turn(a, b, q) > 0.0 && turn(b, c, q) > 0.0 && turn(c, a, q) > 0.0).count();
                assert_eq!(over, (around(&loops, q) > 0) as usize, "{q:?} in {loops:?}");
            }
        }
    }
}
