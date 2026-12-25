//! Keeps the layers of a folded cloth apart: points come no closer to each
//! other than a fold would let them.

use crate::points::Points;
use em_base::Aabb;

/// Least distance between points of different layers, in steps of the net.
/// Any less and a point could slip through between four others.
const APART: f32 = 0.85;
/// Pairs are looked for within this much more, so that they are found before
/// they meet.
pub const MARGIN: f32 = 0.45;
/// Friction between layers: share of the sliding that is stopped.
const RUB: f32 = 0.3;

pub struct Layers {
    n: [usize; 2],
    h: f32,
    /// Points sorted by the cell they are in.
    sorted: Vec<u32>,
    pairs: Vec<(u32, u32)>,
}

impl Layers {
    pub fn new(n: [usize; 2], h: f32) -> Layers {
        Layers { n, h, sorted: vec![0; n[0] * n[1]], pairs: vec![] }
    }

    /// Find the points that may meet before the next look.
    pub fn look(&mut self, p: &Points) {
        let reach = (APART + MARGIN) * self.h;
        let mut b = Aabb::EMPTY;
        p.iter().for_each(|p| b.grow(p));
        // Cells that follow each other along x lie side by side in memory, so
        // three of them are one run. Which line of cells is which is told by
        // a hash of its y and z.
        let long = ((b.hi.x - b.lo.x) / reach) as usize + 2;
        let lines = (4 * p.len() / long).next_power_of_two();
        let line = |y: i32, z: i32| (y.wrapping_mul(73_856_093) ^ z.wrapping_mul(19_349_663)) as usize & (lines - 1);
        let cells: Vec<[i32; 3]> = p.iter().map(|p| (p - b.lo) / reach).map(|p| [p.x as i32, p.y as i32, p.z as i32]).collect();
        let slot = |c: &[i32; 3]| line(c[1], c[2]) * long + c[0] as usize;
        let mut begin = vec![0u32; lines * long + 1];
        cells.iter().for_each(|c| begin[slot(c) + 1] += 1);
        (1..begin.len()).for_each(|k| begin[k] += begin[k - 1]);
        let mut next = begin.clone();
        for (i, c) in cells.iter().enumerate() {
            let at = &mut next[slot(c)];
            self.sorted[*at as usize] = i as u32;
            *at += 1;
        }
        self.pairs.clear();
        for (i, c) in cells.iter().enumerate() {
            let own = p.get(i);
            // Its own line of cells and those after it; the others find this
            // point from theirs.
            for (y, z) in [(0, 0), (0, 1), (1, -1), (1, 0), (1, 1)] {
                let (y, z) = (c[1] + y, c[2] + z);
                let first = line(y, z) * long;
                let run = first + (c[0] as usize).saturating_sub(1)..first + (c[0] as usize + 2).min(long);
                for &j in &self.sorted[begin[run.start] as usize..begin[run.end] as usize] {
                    let o = j as usize;
                    let once = cells[o][1..] == [y, z] && ((y, z) != (c[1], c[2]) || o > i);
                    if once && (p.get(o) - own).len2() < reach * reach && self.strangers(i, o) {
                        self.pairs.push((i as u32, j));
                    }
                }
            }
        }
    }

    /// Not so close in the cloth that they are always near each other.
    fn strangers(&self, i: usize, j: usize) -> bool {
        let n = self.n[0];
        (i % n).abs_diff(j % n) > 2 || (i / n).abs_diff(j / n) > 2
    }

    /// Push apart what has come too close. Where points `was` moves along, so
    /// that nothing bounces, and sliding is braked.
    pub fn part(&self, p: &mut Points, was: &mut Points, w: &[f32]) {
        let apart = APART * self.h;
        for &(i, j) in &self.pairs {
            let (i, j) = (i as usize, j as usize);
            let (pi, pj, ti, tj) = (p.get(i), p.get(j), was.get(i), was.get(j));
            let d = pj - pi;
            let len = d.len();
            let both = w[i] + w[j];
            if len >= apart || len < 1e-6 || both == 0.0 {
                continue;
            }
            let n = d / len;
            let (a, b) = (w[i] / both, w[j] / both);
            let push = n * (apart - len);
            // How they move against each other, less what brings them apart.
            let way = (pj - tj) - (pi - ti);
            let brake = way * RUB + n * (way.dot(n).min(0.0) * (1.0 - RUB));
            p.set(i, pi - push * a);
            p.set(j, pj + push * b);
            was.set(i, ti - (push + brake) * a);
            was.set(j, tj + (push + brake) * b);
        }
    }
}
