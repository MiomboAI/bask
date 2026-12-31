//! Triangles that cover a face.
//!
//! A line sweeps over the face. The borders that it crosses part it into strips, and in each
//! strip the corners that something has yet to be joined to form a chain, which bulges towards
//! the line. Every corner the line comes to is joined to as much of the chain as it sees. Any
//! number of borders may come to one corner.

use crate::face::{Side, BOTH, LEFT};
use crate::space::{main_axis, Space};
use em_base::hash::Map;
use std::collections::VecDeque;

/// A border by its two ends, the one that the line comes to first in front.
type Border = [u32; 2];

/// What of the face is between two borders that the line crosses.
struct Strip {
    low: Border,
    high: Border,
    /// From the lower border to the upper one.
    chain: VecDeque<u32>,
}

struct Seen<'a> {
    space: &'a Space,
    /// What stands for x and y on the plane of the face, so that a turn from x to y is one
    /// against the clock seen from above.
    axes: [usize; 2],
}

impl Seen<'_> {
    fn turn(&self, a: u32, b: u32, c: u32) -> i32 {
        self.space.turn(self.axes, [a, b, c])
    }

    /// 1 if a point is above a border, -1 if it is below it.
    fn over(&self, [a, b]: Border, p: u32) -> i32 {
        self.turn(a, b, p)
    }

    fn before(&self, a: u32, b: u32) -> std::cmp::Ordering {
        self.space.compare(a, b, self.axes[0]).then_with(|| self.space.compare(a, b, self.axes[1]))
    }

    /// Whether two borders of which one is just above the other meet at most in a corner.
    fn apart(&self, low: Border, high: Border) -> bool {
        if low[0] == high[0] || low[1] == high[1] {
            return self.over(low, high[(low[0] == high[0]) as usize]) > 0;
        }
        let beside = |a: Border, b: Border| self.over(a, b[0]) * self.over(a, b[1]) > 0;
        low[0] == high[1] || low[1] == high[0] || beside(low, high) || beside(high, low)
    }

    /// Join `v` to a chain from its lower end on, as far as it is seen from there.
    fn join_low(&self, chain: &mut VecDeque<u32>, v: u32, out: &mut Vec<[u32; 3]>) {
        while let (Some(&a), Some(&b)) = (chain.front(), chain.get(1)) {
            if self.turn(a, v, b) <= 0 {
                break;
            }
            out.push([a, v, b]);
            chain.pop_front();
        }
        chain.push_front(v);
    }

    /// The same from its upper end.
    fn join_high(&self, chain: &mut VecDeque<u32>, v: u32, out: &mut Vec<[u32; 3]>) {
        while let Some([a, b]) = chain.len().checked_sub(2).map(|k| [chain[k], chain[k + 1]]) {
            if self.turn(a, v, b) <= 0 {
                break;
            }
            out.push([a, v, b]);
            chain.pop_back();
        }
        chain.push_back(v);
    }
}

/// Triangles that cover a face with these sides, against the clock as seen from above `plane`.
/// None if the sides are not those of a face: they cross, or go around nothing.
pub fn fill(space: &Space, plane: u32, sides: &[Side]) -> Option<Vec<[u32; 3]>> {
    let n = space.planes[plane as usize].n;
    let k = main_axis(n);
    let axes = if n[k] > 0 { [(k + 1) % 3, (k + 2) % 3] } else { [(k + 2) % 3, (k + 1) % 3] };
    let seen = Seen { space, axes };
    // The borders by the corners at which they begin and end, and whether the face is above them.
    let mut corners: Vec<u32> = sides.iter().filter(|s| s.on != BOTH).flat_map(|s| s.ends).collect();
    corners.sort_unstable();
    corners.dedup();
    corners.sort_by(|a, b| seen.before(*a, *b));
    let rank: Map<u32, u32> = corners.iter().copied().zip(0..).collect();
    let mut begin: Vec<(u32, Border, bool)> = sides.iter().filter(|s| s.on != BOTH).map(|s| {
        let [a, b] = s.ends;
        let ahead = rank[&a] < rank[&b];
        (rank[if ahead { &a } else { &b }], if ahead { [a, b] } else { [b, a] }, (s.on == LEFT) == ahead)
    }).collect();
    begin.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| 0.cmp(&seen.over(a.1, b.1[1]))));
    let mut begin = &begin[..];

    let mut strips: Vec<Strip> = vec![];
    let mut out = Vec::with_capacity(corners.len() + 8);
    for (v, k) in corners.into_iter().zip(0..) {
        let new;
        (new, begin) = begin.split_at(begin.partition_point(|b| b.0 == k));
        // The first strip that is not altogether below, and those after it that come to `v`.
        let first = strips.partition_point(|s| s.high[1] != v && seen.over(s.high, v) > 0);
        let (mut below, mut above) = (None, None);
        let mut end = first;
        while let Some(s) = strips.get_mut(end) {
            let ends = [s.low[1] == v, s.high[1] == v];
            if ends == [false, false] {
                match (seen.over(s.low, v), seen.over(s.high, v)) {
                    (-1, _) => break,
                    (1, -1) => {}
                    _ => return None,
                }
            }
            end += 1;
            let mut chain = std::mem::take(&mut s.chain);
            match ends {
                [true, true] => {
                    for (&a, &b) in chain.iter().zip(chain.iter().skip(1)) {
                        if seen.turn(a, v, b) <= 0 {
                            return None;
                        }
                        out.push([a, v, b]);
                    }
                    continue;
                }
                [false, true] => {
                    seen.join_high(&mut chain, v, &mut out);
                    below = Some((s.low, chain));
                    continue;
                }
                [true, false] => {
                    seen.join_low(&mut chain, v, &mut out);
                    above = Some((s.high, chain));
                }
                [false, false] => {
                    // Within the strip: it is joined to the last corner before it.
                    let tip = (0..chain.len()).max_by_key(|&k| rank[&chain[k]])?;
                    let mut upper = chain.split_off(tip);
                    chain.push_back(upper[0]);
                    seen.join_high(&mut chain, v, &mut out);
                    seen.join_low(&mut upper, v, &mut out);
                    (below, above) = (Some((s.low, chain)), Some((s.high, upper)));
                }
            }
            break;
        }
        // The borders that go on from here, with what was open below them and above.
        let mut next: Vec<Strip> = Vec::with_capacity(1 + new.len() / 2);
        let mut over = below.is_some();
        for (_, border, face_above) in new {
            if *face_above == over {
                return None;
            }
            over = *face_above;
            match below.take() {
                Some((low, chain)) => next.push(Strip { low, high: *border, chain }),
                None => below = Some((*border, VecDeque::from([v]))),
            }
        }
        match (below, above) {
            (Some((low, mut chain)), Some((high, upper))) => {
                chain.extend(upper.into_iter().skip(1));
                next.push(Strip { low, high, chain });
            }
            (None, None) => {}
            _ => return None,
        }
        // What becomes neighbours by this must not cross.
        let from = first.saturating_sub(1);
        let count = next.len();
        strips.splice(first..end, next);
        let near = &strips[from..(first + count + 1).min(strips.len())];
        let within = near.iter().all(|s| seen.apart(s.low, s.high));
        if !within || !near.windows(2).all(|w| seen.apart(w[0].high, w[1].low)) {
            return None;
        }
    }
    Some(out)
}
