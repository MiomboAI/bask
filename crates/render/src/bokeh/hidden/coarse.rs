//! Coarse block and quadrant subdivision with shared seam edges for bokeh occlusion.
//!
//! Each parallel band walks four rows of 16x16 blocks left to right and top to bottom.
//! Smooth blocks and smooth 8x8 quadrants inside sharp blocks sample occlusion only on
//! a coarse grid and interpolate bilinearly, reusing right and bottom block seams so
//! shared corners are traced once. Sharp 8x8 quadrants fall back to pixel-by-pixel
//! probing in `probe`.

use super::probe::{unblocked_disc, RowAsk};
use super::{is_free, lines, Ask, Work, ALIKE, APART, BLOCK, CAREFUL, LITTLE, SLIVER, SUB, UNASKED};
use crate::bokeh::disc::Disc;
use crate::bokeh::spot::Spot;
use crate::bokeh::OF_ROW;
use crate::matter::Goal;
use crate::prepare::Prepared;
use em_base::{Fx8, Mx8, LANES, V3};
use em_geo::Lines;

const MAX_GRID: usize = BLOCK / 2 + 1;

#[derive(Copy, Clone)]
pub(super) struct Region { pub row: usize, pub col: usize, pub side: usize, pub size: (usize, usize) }

/// Saved coarse visibility values along one block or quadrant seam (`0` = none, `1` = open).
#[derive(Copy, Clone)]
pub(super) struct Edge { apart: usize, vals: [V3; MAX_GRID], quick: u16 }

impl Edge {
    pub const NONE: Edge = Edge { apart: 0, vals: [UNASKED; MAX_GRID], quick: 0 };
    const OPEN: Edge = Edge { apart: 1, vals: [V3::ONE; MAX_GRID], quick: 0 };

    #[inline(always)]
    fn matches(&self, apart: usize) -> bool { self.apart == 1 || self.apart == apart || (self.apart > 1 && apart <= CAREFUL && apart % self.apart == 0) }

    #[inline(always)]
    fn at(&self, apart: usize, k: usize) -> (V3, bool) {
        if self.apart == 1 { return (V3::ONE, false); }
        let idx = k * (apart / self.apart);
        (self.vals[idx], (self.quick & (1 << idx)) != 0)
    }
}

#[derive(Copy, Clone)]
pub(super) struct Seams { pub left: Edge, pub top: Edge }
impl Seams { pub const NONE: Seams = Seams { left: Edge::NONE, top: Edge::NONE }; }

enum Step { Empty, Open, Ask(usize) }
enum Smooth { Full(Edge, Edge), Grid(usize, usize, Edge, Edge), Sharp(usize) }

pub(super) struct Corners<'a> { apart: usize, many: usize, all: &'a [V3] }

impl<'a> Corners<'a> {
    #[inline(always)]
    pub fn new(apart: usize, many: usize, all: &'a [V3]) -> Corners<'a> { Corners { apart, many, all: &all[..many * many] } }
    pub fn at(&self, dx: usize, dy: usize) -> V3 {
        let over = |d: usize| (d % self.apart) as f32 / self.apart as f32;
        let along = |row: usize| { let k = row * self.many + dx / self.apart; self.all[k].mix(self.all[k + 1], over(dx)) };
        along(dy / self.apart).mix(along(dy / self.apart + 1), over(dy))
    }
    pub fn needs_care(&self) -> bool {
        let (lo, hi) = self.all.iter().filter(|v| v.y >= 0.0).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(v.y), hi.max(v.y)));
        lo < LITTLE && hi > 0.0
    }
    pub fn is_dim(&self) -> bool { self.all.iter().filter(|v| v.y >= 0.0).fold(0.0f32, |hi, v| hi.max(v.y)) < LITTLE }
}

#[inline(always)]
fn disc_of<'a, 'b>(discs: &'a [Disc<'b>], row: usize) -> Option<&'a Disc<'b>> {
    discs.iter().find(|d| d.turn().is_none_or(|turn| row % OF_ROW == turn))
}

/// Evaluate `n_blocks` consecutive block rows from `first` on, sharing coarse block corners.
pub(super) fn ask_band(discs: &[Disc], r: &Prepared, first: usize, n_blocks: usize, size: (usize, usize)) -> Vec<(usize, Vec<V3>)> {
    let (mut all_out, mut work) = (Vec::with_capacity(n_blocks * BLOCK), Work::default());
    let (mut top_start, mut top_edges, mut next_edges) = (0usize, Vec::new(), Vec::new());
    for b in 0..n_blocks {
        let (row_first, save_bottom) = (first + b * BLOCK, b + 1 < n_blocks);
        let rows = row_first..(row_first + BLOCK).min(size.1);
        let Some(columns) = rows.clone().filter_map(|row| Some(disc_of(discs, row)?.columns(row, size))).filter(|c| !c.is_empty()).reduce(|a, b| a.start.min(b.start)..a.end.max(b.end)) else {
            all_out.extend(rows.map(|_| (0, vec![])));
            top_edges.clear();
            continue;
        };
        let columns = columns.start / BLOCK * BLOCK..columns.end.next_multiple_of(BLOCK);
        let mut out: Vec<(usize, Vec<V3>)> = rows.map(|_| (columns.start, Vec::with_capacity(columns.len()))).collect();
        let (col_start, mut left) = (columns.start, Edge::NONE);
        next_edges.clear();
        for x in columns.step_by(BLOCK) {
            let top = x.checked_sub(top_start).and_then(|dx| top_edges.get(dx / BLOCK)).copied().unwrap_or(Edge::NONE);
            let (found, re, be) = block(discs, r, Region { row: row_first, col: x, side: BLOCK, size }, false, Seams { left, top }, &mut work);
            left = re;
            if save_bottom { next_edges.push(be); }
            out.iter_mut().zip(found.chunks(BLOCK)).for_each(|((_, line), row_v)| line.extend_from_slice(row_v));
        }
        all_out.extend(out);
        if save_bottom { (top_start, top_edges, next_edges) = (col_start, next_edges, top_edges); }
    }
    all_out
}

fn try_smooth(discs: &[Disc], r: &Prepared, reg: Region, sure: bool, seams: Seams, work: &mut Work) -> Smooth {
    let open_edge = if discs.iter().any(|d| d.trail.is_some()) { Edge::NONE } else { Edge::OPEN };
    match disc_of(discs, reg.row).map_or(Step::Ask(1), |d| step_or_open(d, r, reg, work)) {
        Step::Empty => Smooth::Full(Edge::NONE, Edge::NONE),
        Step::Open => Smooth::Full(open_edge, open_edge),
        Step::Ask(a) if a > 1 => {
            let mut grid = corners(discs, r, reg, a, sure, if sure { Seams::NONE } else { seams }, work);
            if a > CAREFUL && grid.is_some_and(|(ca, m, _, _)| Corners::new(ca, m, &work.corners).needs_care()) {
                let care_sure = sure || grid.is_some_and(|(ca, m, _, _)| Corners::new(ca, m, &work.corners).is_dim());
                grid = corners(discs, r, reg, CAREFUL, care_sure, if care_sure { Seams::NONE } else { seams }, work);
            }
            grid.map_or(Smooth::Sharp(a), |(ca, cm, re, be)| Smooth::Grid(ca, cm, re, be))
        }
        Step::Ask(a) => Smooth::Sharp(a),
    }
}

/// Evaluate one 16x16 block, returning its pixel values and outgoing right and bottom seams.
pub(super) fn block(discs: &[Disc], r: &Prepared, reg: Region, sure: bool, seams: Seams, work: &mut Work) -> (Vec<V3>, Edge, Edge) {
    let rows = reg.row..(reg.row + BLOCK).min(reg.size.1);
    match try_smooth(discs, r, reg, sure, seams, work) {
        Smooth::Full(re, be) => return (vec![V3::ONE; rows.len() * BLOCK], re, be),
        Smooth::Grid(a, m, re, be) => { let sq = Corners::new(a, m, &work.corners); return ((0..rows.len() * BLOCK).map(|k| sq.at(k % BLOCK, k / BLOCK)).collect(), re, be); }
        Smooth::Sharp(1) if sure => return (vec![], Edge::NONE, Edge::NONE),
        Smooth::Sharp(_) => {}
    }
    let (mut out, mut quick, mut q_bot) = (vec![UNASKED; rows.len() * BLOCK], [0u16; BLOCK], [Edge::NONE; 2]);
    for (qi_y, qy) in (0..rows.len()).step_by(SUB).enumerate() {
        let (q_rows, mut q_left) = ((reg.row + qy)..(reg.row + qy + SUB).min(rows.end), Edge::NONE);
        for (qi_x, qx) in (0..BLOCK).step_by(SUB).enumerate() {
            let q_reg = Region { row: reg.row + qy, col: reg.col + qx, side: SUB, size: reg.size };
            let q_seams = Seams { left: q_left, top: if qi_y > 0 { q_bot[qi_x] } else { Edge::NONE } };
            (q_left, q_bot[qi_x]) = match try_smooth(discs, r, q_reg, sure, q_seams, work) {
                Smooth::Full(qr, qb) => { for j in 0..q_rows.len() { out[(qy + j) * BLOCK + qx..][..SUB].fill(V3::ONE); } (qr, qb) }
                Smooth::Grid(ca, cm, qr, qb) => {
                    let sq = Corners::new(ca, cm, &work.corners);
                    for j in 0..q_rows.len() { for i in 0..SUB { out[(qy + j) * BLOCK + qx + i] = sq.at(i, j); } }
                    (qr, qb)
                }
                Smooth::Sharp(_) => {
                    let (mode, inside) = (if sure { Ask::Sure } else { Ask::Normal }, Fx8::from_array(std::array::from_fn(|l| l as f32)).lt(Fx8::splat(reg.size.0.saturating_sub(q_reg.col) as f32)));
                    for (j, row) in q_rows.clone().enumerate() {
                        let Some(disc) = disc_of(discs, row) else { continue };
                        let (vals, q) = unblocked_disc(disc, r, RowAsk { row, col: q_reg.col, apart: 1, mask: inside, mode, size: reg.size }, work);
                        out[(qy + j) * BLOCK + qx..][..SUB].copy_from_slice(&vals);
                        quick[qy + j] |= (q as u16) << qx;
                    }
                    (Edge::NONE, Edge::NONE)
                }
            };
        }
    }
    if !sure { refine_quick_edges(discs, r, reg, rows.len(), &quick, &mut out, work); }
    (out, Edge::NONE, Edge::NONE)
}

fn refine_quick_edges(discs: &[Disc], r: &Prepared, reg: Region, n: usize, quick: &[u16; BLOCK], out: &mut [V3], work: &mut Work) {
    for j in 0..n {
        if quick[j] == 0 { continue; }
        let Some(disc) = disc_of(discs, reg.row + j) else { continue };
        for qx in (0..BLOCK).step_by(SUB) {
            let qbits = ((quick[j] >> qx) & 0xff) as u8;
            if qbits == 0 { continue; }
            let (mut redo, mut near_dim) = (0u8, false);
            for i in 0..SUB {
                if (qbits & (1 << i)) == 0 { continue; }
                let (col, v) = (qx + i, out[j * BLOCK + qx + i].y);
                for ny in [(col > 0).then(|| out[j * BLOCK + col - 1].y), (col + 1 < BLOCK).then(|| out[j * BLOCK + col + 1].y), (j > 0).then(|| out[(j - 1) * BLOCK + col].y), (j + 1 < n).then(|| out[(j + 1) * BLOCK + col].y)].into_iter().flatten() {
                    if ny >= 0.0 && (ny - v).abs() > ALIKE { (redo, near_dim) = (redo | (1 << i), near_dim || (v < 1e-4 && ny < LITTLE)); }
                }
            }
            if redo != 0 {
                let (vals, _) = unblocked_disc(disc, r, RowAsk { row: reg.row + j, col: reg.col + qx, apart: 1, mask: Mx8::from_bits(redo as u32), mode: if near_dim { Ask::Sure } else { Ask::Refine }, size: reg.size }, work);
                for i in 0..SUB { if (redo & (1 << i)) != 0 { out[j * BLOCK + qx + i] = vals[i]; } }
            }
        }
    }
}

fn corners(discs: &[Disc], r: &Prepared, reg: Region, apart: usize, sure: bool, seams: Seams, work: &mut Work) -> Option<(usize, usize, Edge, Edge)> {
    let many = reg.side / apart + 1;
    work.corners.clear();
    work.corners.resize(many * many, UNASKED);
    let mut quick = [0u16; MAX_GRID];
    let ask_row = |k: usize, c0: usize, mode: Ask, work: &mut Work| -> Option<u16> {
        let (row, disc, mut qmask) = (reg.row + k * apart, disc_of(discs, reg.row + k * apart)?, 0u16);
        for c in (c0..many).step_by(LANES) {
            let n = (many - c).min(LANES);
            let (vals, q) = unblocked_disc(disc, r, RowAsk { row, col: reg.col + c * apart, apart, mask: Mx8::first(n), mode, size: reg.size }, work);
            work.corners[k * many + c..k * many + c + n].copy_from_slice(&vals[..n]);
            qmask |= (q as u16) << c;
        }
        Some(qmask)
    };
    let (use_top, use_left, init_mode) = (!sure && seams.top.matches(apart), !sure && seams.left.matches(apart), if sure { Ask::Sure } else { Ask::Normal });
    for k in 0..many {
        if k == 0 && use_top {
            let _ = disc_of(discs, reg.row)?;
            for c in 0..many { let (v, q) = seams.top.at(apart, c); (work.corners[c], quick[0]) = (v, quick[0] | (u16::from(q) << c)); }
        } else if use_left {
            let (v, q) = seams.left.at(apart, k);
            work.corners[k * many] = v;
            quick[k] = ask_row(k, 1, init_mode, work)? | u16::from(q);
        } else { quick[k] = ask_row(k, 0, init_mode, work)?; }
    }
    if !sure {
        let blind = |k: usize| work.corners[k * many..(k + 1) * many].iter().all(|v| v.y <= SLIVER[0]);
        let mut redo = [false; MAX_GRID];
        for k in 0..many {
            if blind(k) && !(blind(k.saturating_sub(1)) && blind((k + 1).min(many - 1))) { redo[k] = true; continue; }
            for c in 0..many {
                if (quick[k] & (1 << c)) == 0 || work.corners[k * many + c].y > SLIVER[0] { continue; }
                let near_dim = [(c > 0).then(|| work.corners[k * many + c - 1].y), (c + 1 < many).then(|| work.corners[k * many + c + 1].y), (k > 0).then(|| work.corners[(k - 1) * many + c].y), (k + 1 < many).then(|| work.corners[(k + 1) * many + c].y)].into_iter().flatten().any(|v| (SLIVER[0]..LITTLE).contains(&v));
                redo[k] |= near_dim || (use_left && c == 1 && work.corners[k * many].y >= LITTLE) || (use_top && k == 1 && work.corners[c].y >= LITTLE);
            }
        }
        for k in 0..many { if redo[k] { quick[k] = ask_row(k, 0, Ask::Sure, work)?; } }
    }
    let (mut r_edge, mut b_edge) = (Edge { apart, vals: [UNASKED; MAX_GRID], quick: 0 }, Edge { apart, vals: [UNASKED; MAX_GRID], quick: quick[many - 1] });
    for k in 0..many { (r_edge.vals[k], r_edge.quick) = (work.corners[k * many + (many - 1)], r_edge.quick | (((quick[k] >> (many - 1)) & 1) << k)); }
    b_edge.vals[..many].copy_from_slice(&work.corners[(many - 1) * many..many * many]);
    Some((apart, many, r_edge, b_edge))
}

fn step_or_open(disc: &Disc, r: &Prepared, reg: Region, work: &mut Work) -> Step {
    let pixel = 2.0 / reg.size.0 as f32;
    let trail_spots;
    let (spots, max_apart, clamp_cap): (&[Spot], usize, Option<f32>) = if let Some(trail) = &disc.trail {
        let Some(span) = trail.box_span((reg.row, reg.col), reg.side, reg.size) else { return Step::Empty };
        trail_spots = trail.spots_in(disc.all, span);
        (&trail_spots, (trail.r_min_px as usize).max(1).min(reg.side), Some(1.3 + 2.0 * trail_spots[0].soft(pixel)))
    } else { (disc.all, reg.side, None) };
    let one = &spots[0];
    work.points.clear();
    work.points.resize(spots.len(), [[f32::INFINITY, f32::NEG_INFINITY]; 2]);
    let steps = Fx8::from_array(std::array::from_fn(|l| (reg.col + l.min(1) * reg.side) as f32 + 0.5)) * pixel - 1.0;
    for corner_row in [reg.row, reg.row + reg.side] {
        if disc.trail.is_some() {
            let hy = Fx8::splat(reg.size.1 as f32 / reg.size.0 as f32 - (corner_row as f32 + 0.5) * pixel);
            work.seen.clear();
            work.seen.extend(spots.iter().map(|s| s.pupil(&disc.glass, &r.scene.camera, steps, hy, pixel)));
        } else { disc.pupil_row(&r.scene.camera, (corner_row, reg.col, reg.side), 1, reg.size, &mut work.seen); }
        for (all, (s, c)) in work.points.iter_mut().zip(spots.iter().zip(work.seen.iter())) {
            all.iter_mut().zip(s.points(c, Mx8::first(2), pixel)).for_each(|(a, b)| *a = [a[0].min(b[0]), a[1].max(b[1])]);
        }
    }
    let pad = 2.0 * pixel / one.least_blur().max(1e-9);
    for axis in work.points.iter_mut().flatten() {
        let extra = 0.02 * (axis[1] - axis[0]) + pad;
        *axis = [axis[0] - extra, axis[1] + extra];
        if let Some(cap) = clamp_cap { *axis = [axis[0].max(-cap), axis[1].min(cap)]; if axis[0] > axis[1] { *axis = [-cap, cap]; } }
    }
    if is_free(one, r, &r.matter.between(&lines(spots, |i| work.points[i]), one.goal)) { return Step::Open; }
    if one.goal == Goal::Sun || one.is_point() { return Step::Ask(1); }
    let apart = APART.into_iter().find(|&a| {
        a <= max_apart && spots.iter().zip(&work.points)
            .filter_map(|(s, pts)| s.sharp(2.0 * a as f32, pixel).map(|way| way.map(|at| s.section(*pts, at))))
            .reduce(|a, b| [a[0].union(&b[0]), a[1].union(&b[1])])
            .is_none_or(|[from, to]| r.matter.between(&Lines::new(from, to), one.goal).is_nothing())
    }).unwrap_or(1);
    Step::Ask(apart)
}
