//! Triangles that fill a flat outline with any number of holes in it.
//!
//! A line sweeps over the corners from left to right. The sides it crosses part
//! the face into strips, and in each strip the corners that something has yet to
//! be joined to form a chain, which bulges towards the line. Every corner the
//! line comes to is joined to as much of the chain as it sees.

use crate::profile::P2;
use std::collections::VecDeque;

/// A side of an outline by its two corners, the left one first.
type Side = [u32; 2];

/// What lies between two sides that the line crosses.
struct Strip {
    low: Side,
    high: Side,
    /// From the side below to the one above.
    chain: VecDeque<u32>,
}

/// Where the corners are, each with its place in the order in which the line
/// comes to them.
struct Corners {
    at: Vec<[f64; 2]>,
    rank: Vec<u32>,
}

impl Corners {
    /// Twice the area of a triangle, more than 0 if it turns from x towards y.
    /// Between numbers of single precision that is as good as exact.
    fn turn(&self, a: u32, b: u32, c: u32) -> f64 {
        let [a, b, c] = [a, b, c].map(|i| self.at[i as usize]);
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    }

    /// Whether two sides, one next above the other, stay apart but for a corner
    /// that they share.
    fn apart(&self, [a, b]: Side, [c, d]: Side) -> bool {
        let y = |i: u32| self.at[i as usize][1];
        if y(a).max(y(b)) < y(c).min(y(d)) || a == c || b == d || a == d || b == c {
            return true;
        }
        let beside = |a, b, c, d| self.turn(a, b, c) * self.turn(a, b, d) > 0.0;
        beside(a, b, c, d) || beside(c, d, a, b)
    }
}

/// Join `v` to the chain from its lower end on, as far as it is seen from there.
fn join_low(all: &Corners, chain: &mut VecDeque<u32>, v: u32, out: &mut Vec<[u32; 3]>) {
    while let (Some(&a), Some(&b)) = (chain.front(), chain.get(1)) {
        if all.turn(a, v, b) <= 0.0 {
            break;
        }
        out.push([a, v, b]);
        chain.pop_front();
    }
    chain.push_front(v);
}

/// The same from its upper end.
fn join_high(all: &Corners, chain: &mut VecDeque<u32>, v: u32, out: &mut Vec<[u32; 3]>) {
    while let Some([b, a]) = chain.len().checked_sub(2).map(|k| [chain[k], chain[k + 1]]) {
        if all.turn(a, b, v) <= 0.0 {
            break;
        }
        out.push([a, b, v]);
        chain.pop_back();
    }
    chain.push_back(v);
}

/// Triangles that cover what lies within the first of `loops` and in none of the
/// others, which are holes in it. The corners are counted through all loops, and
/// every triangle turns from x towards y. If it cannot be done, the number of a
/// loop that crosses or touches a side, or that lies where it is no hole.
pub fn fill(loops: &[Vec<P2>]) -> Result<Vec<[u32; 3]>, usize> {
    cover(loops, |l, _| l > 0)
}

/// The same for any number of outlines, which turn from x towards y, and holes
/// in them, which turn the other way.
pub fn fill_turned(loops: &[Vec<P2>]) -> Result<Vec<[u32; 3]>, usize> {
    cover(loops, |_, back| back)
}

/// `is_hole` tells it of a loop by its number and by whether it turns from y towards x,
/// which one sees at its first corner: the area of a sliver is too small to tell.
fn cover(loops: &[Vec<P2>], is_hole: impl Fn(usize, bool) -> bool) -> Result<Vec<[u32; 3]>, usize> {
    let count = loops.iter().map(Vec::len).sum();
    let at: Vec<[f64; 2]> = loops.iter().flatten().map(|p| [p.0 as f64, p.1 as f64]).collect();
    // The neighbours of each corner, without those that stand on the same spot.
    let (mut ring, mut whose) = (vec![[0u32; 2]; count], vec![0u32; count]);
    let mut order: Vec<(u64, u32)> = Vec::with_capacity(count);
    let mut from = 0;
    for (l, o) in loops.iter().enumerate() {
        let mut own: Vec<u32> = (0..o.len()).filter(|&i| o[i] != o[(i + 1) % o.len()]).map(|i| (from + i) as u32).collect();
        from += o.len();
        if own.len() < 3 {
            if !is_hole(l, true) {
                return Err(l);
            }
            own.clear();
        }
        for (k, &i) in own.iter().enumerate() {
            ring[i as usize] = [own[(k + own.len() - 1) % own.len()], own[(k + 1) % own.len()]];
            whose[i as usize] = l as u32;
            // Numbers as whole numbers that are in the same order.
            let key = |v: f64| {
                let bits = (v as f32 + 0.0).to_bits();
                (if bits >> 31 == 1 { !bits } else { bits | 1 << 31 }) as u64
            };
            let [x, y] = at[i as usize];
            order.push((key(x) << 32 | key(y), i));
        }
    }
    order.sort_unstable();
    let mut rank = vec![0; count];
    order.iter().zip(0..).for_each(|(o, k)| rank[o.1 as usize] = k);
    let all = Corners { at, rank };

    let mut strips: Vec<Strip> = vec![];
    let mut out = Vec::with_capacity(count + 2 * loops.len());
    let mut met = vec![false; loops.len()];
    for &(_, v) in &order {
        let fault = Err(whose[v as usize] as usize);
        let [a, b] = ring[v as usize];
        let ahead = |w: u32| all.rank[w as usize] > all.rank[v as usize];
        // The first strip that is not altogether below.
        let i = strips.partition_point(|s| s.high[1] != v && all.turn(s.high[0], s.high[1], v) > 0.0);
        let first = !std::mem::replace(&mut met[whose[v as usize] as usize], true);
        // The sides that become neighbours by this.
        let near: [Option<(Side, Side)>; 2] = match (ahead(a), ahead(b)) {
            (true, true) => {
                let wide = all.turn(v, a, b);
                let (low, high) = if wide > 0.0 { ([v, a], [v, b]) } else { ([v, b], [v, a]) };
                let within = strips.get(i).map_or(-1.0, |s| all.turn(s.low[0], s.low[1], v).min(-all.turn(s.high[0], s.high[1], v)));
                if wide == 0.0 || within == 0.0 || first && (within > 0.0) != is_hole(whose[v as usize] as usize, wide > 0.0) {
                    return fault;
                }
                if within > 0.0 {
                    let s = &mut strips[i];
                    let tip = (0..s.chain.len()).max_by_key(|&k| all.rank[s.chain[k] as usize]).expect("a strip has a chain");
                    let mut upper = s.chain.split_off(tip);
                    s.chain.push_back(upper[0]);
                    join_high(&all, &mut s.chain, v, &mut out);
                    join_low(&all, &mut upper, v, &mut out);
                    let (bottom, top) = (s.low, std::mem::replace(&mut s.high, low));
                    strips.insert(i + 1, Strip { low: high, high: top, chain: upper });
                    [Some((bottom, low)), Some((high, top))]
                } else {
                    strips.insert(i, Strip { low, high, chain: [v].into() });
                    [i.checked_sub(1).map(|k| (strips[k].high, low)), strips.get(i + 1).map(|s| (high, s.low))]
                }
            }
            (false, false) => {
                let (this, next) = (strips.get(i).map(|s| [s.low[1], s.high[1]]), strips.get(i + 1).map(|s| s.low[1]));
                match (this, next) {
                    (Some([low, high]), _) if low == v && high == v => {
                        let s = strips.remove(i);
                        for (&a, &b) in s.chain.iter().zip(s.chain.iter().skip(1)) {
                            if all.turn(a, v, b) <= 0.0 {
                                return fault;
                            }
                            out.push([a, v, b]);
                        }
                        [i.checked_sub(1).and_then(|k| Some((strips[k].high, strips.get(i)?.low))), None]
                    }
                    (Some([_, high]), Some(low)) if low == v && high == v => {
                        let mut upper = strips.remove(i + 1);
                        let s = &mut strips[i];
                        join_high(&all, &mut s.chain, v, &mut out);
                        join_low(&all, &mut upper.chain, v, &mut out);
                        s.chain.extend(upper.chain.iter().skip(1));
                        s.high = upper.high;
                        [Some((s.low, s.high)), None]
                    }
                    _ => return fault,
                }
            }
            (left, _) => {
                let side = [v, if left { a } else { b }];
                let Some(s) = strips.get_mut(i) else { return fault };
                if s.low[1] == v {
                    join_low(&all, &mut s.chain, v, &mut out);
                    s.low = side;
                    let top = s.high;
                    [i.checked_sub(1).map(|k| (strips[k].high, side)), Some((side, top))]
                } else if s.high[1] == v {
                    join_high(&all, &mut s.chain, v, &mut out);
                    s.high = side;
                    [Some((s.low, side)), strips.get(i + 1).map(|s| (side, s.low))]
                } else {
                    return fault;
                }
            }
        };
        for (one, other) in near.into_iter().flatten() {
            if !all.apart(one, other) {
                return Err(whose[one[0] as usize].max(whose[other[0] as usize]) as usize);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::area;
    use em_base::hash::{combine, unit};

    /// The triangles cover as much as is left of the outline, none of them is
    /// turned over, and there are as many as it takes.
    fn covered(loops: &[Vec<P2>]) {
        let all = loops.concat();
        let tris = fill(loops).unwrap_or_else(|l| panic!("loop {l} is at fault"));
        let corners = tris.iter().map(|t| t.map(|i| all[i as usize]));
        assert!(corners.clone().all(|t| area(&t) > 0.0));
        let sum: f32 = corners.map(|t| area(&t)).sum();
        let want = area(&loops[0]).abs() - loops[1..].iter().map(|o| area(o).abs()).sum::<f32>();
        assert!((sum / want - 1.0).abs() < 1e-4, "{sum} of {want}");
        assert_eq!(tris.len(), all.len() + 2 * (loops.len() - 1) - 2);
    }

    fn round(x: f32, y: f32, r: f32, n: usize) -> Vec<P2> {
        (0..n).map(|i| (std::f32::consts::TAU * i as f32 / n as f32).sin_cos()).map(|(s, c)| (x + r * c, y + r * s)).collect()
    }

    #[test]
    fn a_plate_is_covered_around_all_its_holes() {
        // Corners that stand above each other and sides in one line.
        let plate = vec![(0.0, 0.0), (5.0, 0.0), (20.0, 0.0), (20.0, 7.0), (20.0, 20.0), (0.0, 20.0), (0.0, 7.0)];
        let holes = (0..400).map(|k| round((k % 20) as f32 + 0.5, (k / 20) as f32 + 0.5, 0.3, 24));
        let mut loops: Vec<Vec<P2>> = [plate].into_iter().chain(holes).collect();
        covered(&loops);
        // Whichever way round they run.
        loops.iter_mut().step_by(3).for_each(|o| o.reverse());
        covered(&loops);
    }

    #[test]
    fn ragged_outlines_are_covered() {
        for seed in 0..60 {
            let mut k = 0;
            let mut rnd = || {
                k += 1;
                unit(combine(seed, k))
            };
            let n = 5 + (rnd() * 60.0) as usize;
            // On a grid many corners lie above each other or in one line.
            let snap = |v: f32| if seed % 2 == 0 { (v * 8.0).round() / 8.0 } else { v };
            let star = |x: f32, y: f32, r: f32, n: usize, rnd: &mut dyn FnMut() -> f32| -> Vec<P2> {
                round(0.0, 0.0, 1.0, n).into_iter().map(|p| (p, r * (0.5 + 0.5 * rnd()))).map(|(p, r)| (snap(x + r * p.0), snap(y + r * p.1))).collect()
            };
            let mut loops = vec![star(0.0, 0.0, 40.0, n, &mut rnd)];
            for (x, y) in [(-6.0, -6.0), (6.0, -5.5), (-5.0, 7.0), (7.0, 6.0), (0.0, 0.0)] {
                loops.push(star(x, y, 4.0, 3 + n / 4, &mut rnd));
            }
            covered(&loops);
        }
    }

    #[test]
    fn a_sliver_is_an_outline_or_a_hole_by_the_way_it_turns() {
        // So thin that its area is lost in what the numbers are off.
        let sliver = vec![(7.7164607, 4.5732327), (8.0, 4.6), (7.858231, 4.5866166)];
        let turned: Vec<P2> = sliver.iter().rev().copied().collect();
        let ways = [&sliver, &turned].map(|o| fill_turned(&[o.clone()]).is_ok());
        assert!(ways[0] != ways[1], "{ways:?}");
    }

    #[test]
    fn a_hole_that_is_none_is_named() {
        let square = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let with = |more: &[Vec<P2>]| fill(&[&[square.clone(), round(3.0, 3.0, 1.0, 12)], more].concat()).err();
        assert_eq!(with(&[round(7.0, 7.0, 1.0, 12)]), None);
        for (what, o) in [
            ("over the edge", round(10.0, 5.0, 1.0, 12)),
            ("over another", round(4.0, 3.0, 1.0, 12)),
            ("outside", round(15.0, 5.0, 1.0, 12)),
            ("within another", round(3.0, 3.0, 0.5, 12)),
            ("around another", round(3.0, 3.0, 2.0, 12)),
            ("up to the edge", vec![(10.0, 5.0), (8.0, 6.0), (8.0, 4.0)]),
        ] {
            assert!(matches!(with(&[o]), Some(1 | 2)), "{what}");
        }
        assert_eq!(fill(&[vec![(0.0, 0.0), (4.0, 4.0), (4.0, 0.0), (0.0, 4.0)]]), Err(0));
    }
}
