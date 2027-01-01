//! Lamps behind leaves: how much of one every pixel of its disc can see.
//!
//! Occlusion maps are built in parallel four-block bands (`coarse`), sampling
//! coarse block and quadrant corners wherever no sharp edge sits in front of
//! the lamp and dropping to pixel-by-pixel progressive probing (`probe`) only
//! where sharp edges or veils cross a quadrant. Bilateral smoothing (`evened`)
//! and Fresnel edge diffraction (`bent`) finish each map.

mod coarse;
mod probe;

use super::bent::Bend;
use super::disc::Disc;
use super::spot::{Seen, Spot};
use crate::matter::{Between, Goal, Sight};
use crate::prepare::Prepared;
use coarse::{ask_band, block, Region, Seams};
use em_base::{par, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::Lines;
use std::collections::HashSet;
use std::ops::Range;

pub(in crate::bokeh) const MORE: usize = 160;
const MOST: usize = 512;
const DEEP: usize = 1024;
const LITTLE: f32 = 0.12;
const FAINT: f32 = 0.008;
const SLIVER: [f32; 2] = [0.0005, 0.0015];
const ALIKE: f32 = 0.02;
const AROUND: usize = 3;
const WRONG: f32 = 1.2;
const BLOCK: usize = 16;
const SUB: usize = 8;
const BAND_BLOCKS: usize = 4;
const APART: [usize; 4] = [16, 8, CAREFUL, 2];
const CAREFUL: usize = 4;
const ROUNDS: usize = 8;
const UNASKED: V3 = V3::splat(-1.0);

#[derive(Default)]
struct Work { machine: Machine, seen: Vec<Seen>, sights: Vec<Sight>, points: Vec<[[f32; 2]; 2]>, corners: Vec<V3> }

#[derive(Copy, Clone, Default)]
struct Lanes { buf: [usize; LANES], len: usize }

impl Lanes {
    #[inline(always)]
    fn from_mask(mask: Mx8) -> Lanes { let mut out = Lanes::default(); for l in mask.each() { out.push(l); } out }
    #[inline(always)]
    fn push(&mut self, l: usize) { self.buf[self.len] = l; self.len += 1; }
    #[inline(always)]
    fn as_slice(&self) -> &[usize] { &self.buf[..self.len] }
    #[inline(always)]
    fn is_empty(&self) -> bool { self.len == 0 }
    #[inline(always)]
    fn retain(&mut self, mut keep: impl FnMut(usize) -> bool) {
        let mut w = 0;
        for r in 0..self.len { if keep(self.buf[r]) { self.buf[w] = self.buf[r]; w += 1; } }
        self.len = w;
    }
}

#[derive(Copy, Clone, PartialEq)]
enum Ask { Normal, Refine, Sure }

/// The share of a lamp's light that gets to each place of its disc.
pub(super) struct Hidden { first: usize, rows: Vec<(usize, Vec<V3>)> }

impl Hidden {
    /// Build occlusion maps for all lamps that may have something in front of them.
    pub fn all(lamps: &[&[Disc]], r: &Prepared, size: (usize, usize)) -> Vec<Option<Hidden>> {
        let rows = |discs: &[Disc]| discs.iter().map(|d| d.rows.clone()).reduce(|a, b| a.start.min(b.start)..a.end.max(b.end)).unwrap_or(0..0);
        let of: Vec<Range<usize>> = lamps.iter().map(|d| if d.iter().all(|d| d.open) { 0..0 } else { rows(d) }).collect();
        let blocks = |rows: &Range<usize>| rows.start / BLOCK..rows.end.div_ceil(BLOCK);
        let (mut each, mut counts) = (Vec::new(), Vec::with_capacity(of.len()));
        for (i, rows) in of.iter().enumerate() {
            let (b, before) = (blocks(rows), each.len());
            for k in (b.start..b.end).step_by(BAND_BLOCKS) { each.push((i, k * BLOCK, (b.end - k).min(BAND_BLOCKS))); }
            counts.push(each.len() - before);
        }
        let mut asked = par::map(each.len(), |k| ask_band(lamps[each[k].0], r, each[k].1, each[k].2, size)).into_iter();
        let mut asked: Vec<Hidden> = of.iter().zip(counts).map(|(rows, n)| Hidden { first: blocks(rows).start * BLOCK, rows: asked.by_ref().take(n).flatten().collect() }).collect();
        let mut again = HashSet::new();
        for _ in 0..ROUNDS {
            let doubts: Vec<(usize, (usize, usize))> = par::map(asked.len(), |i| asked[i].doubts())
                .into_iter().enumerate().flat_map(|(i, all)| all.into_iter().map(move |at| (i, at)))
                .filter(|at| again.insert(*at)).collect();
            if doubts.is_empty() { break; }
            let found = par::map(doubts.len(), |k| {
                let (row, col) = doubts[k].1;
                block(lamps[doubts[k].0], r, Region { row, col, side: BLOCK, size }, true, Seams::NONE, &mut Work::default()).0
            });
            doubts.iter().zip(found).for_each(|(&(i, at), found)| asked[i].put(at, &found));
        }
        let each: Vec<(usize, usize)> = of.iter().enumerate().flat_map(|(i, rows)| rows.clone().map(move |row| (i, row))).collect();
        let mut evened = par::map(each.len(), |k| asked[each[k].0].evened(each[k].1)).into_iter();
        let mut all: Vec<Option<Hidden>> = of.iter().map(|rows| (!rows.is_empty()).then(|| Hidden { first: rows.start, rows: evened.by_ref().take(rows.len()).collect() })).collect();
        par::chunks_mut(&mut all, 1, |i, one| {
            if let (Some(hidden), Some(bend)) = (&mut one[0], Bend::of(&lamps[i][0].all[0], r, 2.0 / size.0 as f32)) { bend.light(&mut hidden.rows); }
        });
        all
    }

    pub fn left(&self, row: usize, x: usize) -> V3x8 {
        let Some((from, line)) = row.checked_sub(self.first).and_then(|r| self.rows.get(r)) else { return V3x8::zero() };
        if let Some(off) = x.checked_sub(*from).filter(|&o| o + LANES <= line.len()) {
            let s = &line[off..off + LANES];
            return V3x8::from_lanes(|l| if s[l].y >= 0.0 { s[l] } else { V3::ZERO });
        }
        V3x8::from_lanes(|l| (x + l).checked_sub(*from).and_then(|i| line.get(i)).copied().filter(|v| v.y >= 0.0).unwrap_or(V3::ZERO))
    }

    fn doubts(&self) -> Vec<(usize, usize)> {
        let most: Vec<(usize, Vec<f32>)> = self.rows.chunks(BLOCK).map(|rows| {
            let of = |k: usize| rows.iter().flat_map(|(_, line)| &line[k * BLOCK..][..BLOCK]).fold(UNASKED.y, |m, v| m.max(v.y));
            (rows[0].0, (0..rows[0].1.len() / BLOCK).map(of).collect())
        }).collect();
        let shows = |(j, x): (usize, usize)| most.get(j).and_then(|(from, all)| all.get(x.checked_sub(*from)? / BLOCK)).is_some_and(|&m| m > SLIVER[0]);
        let beside = |j: usize, x: usize| [(j, x + BLOCK), (j + 1, x), (j, x.wrapping_sub(BLOCK)), (j.wrapping_sub(1), x)].into_iter().any(shows);
        most.iter().enumerate()
            .flat_map(|(j, (from, all))| all.iter().enumerate().map(move |(k, &m)| (j, from + k * BLOCK, m)))
            .filter(|&(j, x, m)| (0.0..=SLIVER[0]).contains(&m) && beside(j, x))
            .map(|(j, x, _)| (self.first + j * BLOCK, x)).collect()
    }

    fn put(&mut self, (row, x): (usize, usize), found: &[V3]) {
        for ((from, line), found) in self.rows[row - self.first..].iter_mut().zip(found.chunks(BLOCK)) { line[x - *from..][..BLOCK].copy_from_slice(found); }
    }

    fn evened(&self, row: usize) -> (usize, Vec<V3>) {
        let (from, line) = &self.rows[row - self.first];
        if !line.iter().any(|v| (0.0..0.999).contains(&v.y)) { return (*from, line.clone()); }
        const DX: [usize; 2 * AROUND + 1] = [1, 2, 3, 3, 3, 2, 1];
        let nbrs: [Option<(usize, &[V3])>; 2 * AROUND + 1] = std::array::from_fn(|idx| {
            let r = usize::try_from(row as isize + idx as isize - AROUND as isize - self.first as isize).ok()?;
            self.rows.get(r).map(|(rf, rl)| (*rf, rl.as_slice()))
        });
        let inv_sliver = 1.0 / (SLIVER[1] - SLIVER[0]);
        let out = line.iter().enumerate().map(|(k, own)| {
            let y = own.y;
            if !(0.0..0.999).contains(&y) { return *own; }
            let wrong = WRONG * (y * (1.0 - y) / if y < LITTLE { MOST } else { MORE } as f32).sqrt();
            let (col, mut sum, mut count) = (*from + k, V3::ZERO, 0.0f32);
            for (idx, nbr) in nbrs.iter().enumerate() {
                let Some((rf, rl)) = *nbr else { continue };
                let (lo, hi) = (col.saturating_sub(DX[idx]).max(rf), (col + DX[idx] + 1).min(rf + rl.len()));
                if lo >= hi { continue; }
                for v in &rl[lo - rf..hi - rf] {
                    if v.y >= 0.0 && ((v.y - y).abs() <= wrong || (v.y.min(y) == 0.0 && v.y.max(y) <= ALIKE)) { (sum, count) = (sum + *v, count + 1.0); }
                }
            }
            let mean = sum / count;
            mean * ((mean.y - SLIVER[0]) * inv_sliver).clamp(0.0, 1.0)
        }).collect();
        (*from, out)
    }
}

pub(super) fn lines(all: &[Spot], points: impl Fn(usize) -> [[f32; 2]; 2]) -> Lines {
    let ends = all.iter().enumerate().map(|(i, s)| (s.section(points(i), 0.0), s.section(points(i), 1.0)));
    let (from, to) = ends.reduce(|a, b| (a.0.union(&b.0), a.1.union(&b.1))).expect("an instant");
    Lines::new(from, to)
}

pub(super) fn is_free(s: &Spot, r: &Prepared, there: &Between) -> bool {
    there.is_nothing() && r.clouds.is_empty() && s.goal != Goal::Sun
}

#[cfg(test)]
mod tests {
    use super::*;
    use coarse::Corners;
    use em_base::hash::Rng;

    #[test]
    fn what_changes_evenly_is_found_between_corners() {
        let truth = |x: usize, y: usize| V3::new(0.01 * x as f32, 0.02 * y as f32, 0.1 + 0.001 * (x + y) as f32);
        for apart in APART {
            let many = BLOCK / apart + 1;
            let vals: Vec<V3> = (0..many * many).map(|k| truth(k % many * apart, k / many * apart)).collect();
            let squares = Corners::new(apart, many, &vals);
            let wrong = (0..BLOCK * BLOCK).map(|k| (squares.at(k % BLOCK, k / BLOCK) - truth(k % BLOCK, k / BLOCK)).len());
            assert!(wrong.fold(0.0, f32::max) < 1e-5, "{apart}");
        }
    }

    #[test]
    fn nearly_hidden_coarse_blocks_refine() {
        let [f0, f1, f5, fd] = [0.0, 1.0, 0.5, 0.015].map(|v| [V3::splat(v); 4]);
        assert!(!Corners::new(BLOCK, 2, &f0).needs_care());
        assert!(!Corners::new(BLOCK, 2, &f1).needs_care());
        assert!(!Corners::new(BLOCK, 2, &f5).needs_care());
        assert!(Corners::new(BLOCK, 2, &fd).needs_care() && Corners::new(BLOCK, 2, &fd).is_dim());
        let sliver = [V3::ZERO, V3::ZERO, V3::ZERO, V3::splat(0.005)];
        assert!(Corners::new(BLOCK, 2, &sliver).needs_care() && Corners::new(BLOCK, 2, &sliver).is_dim());
        let bright = [V3::splat(0.30), V3::splat(0.45), V3::splat(0.30), V3::splat(0.45)];
        assert!(!Corners::new(BLOCK, 2, &bright).needs_care() && !Corners::new(BLOCK, 2, &bright).is_dim());
    }

    #[test]
    fn neighbours_even_out_what_chance_made_of_them() {
        let (n, lines) = (64, MORE as f32);
        let mut r = Rng::new(7);
        let truth = |row: usize, x: usize| if row >= 40 { 0.0 } else { 0.3 + 0.4 * x as f32 / n as f32 };
        let rows = (0..n).map(|row| {
            let one = |x: usize| {
                let y = truth(row, x);
                V3::splat(y + (y * (1.0 - y) / lines).sqrt() / 3.0 * r.gauss())
            };
            (0, (0..n).map(one).collect())
        });
        let asked = Hidden { first: 0, rows: rows.collect() };
        let wrong = |of: &dyn Fn(usize) -> Vec<V3>, rows: Range<usize>| {
            let all = rows.clone().flat_map(|row| of(row).into_iter().enumerate().map(move |(x, v)| (v.y - truth(row, x)).powi(2)));
            (all.sum::<f32>() / (rows.len() * n) as f32).sqrt()
        };
        let evened = |row: usize| asked.evened(row).1;
        let (before, after) = (wrong(&|row| asked.rows[row].1.clone(), 8..56), wrong(&evened, 8..56));
        assert!(after < 0.4 * before, "{after} of {before}");
        assert!(evened(39).iter().all(|v| v.y > 0.25) && evened(40).iter().all(|v| v.y == 0.0));
    }
}
