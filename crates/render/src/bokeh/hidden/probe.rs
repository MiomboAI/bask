//! Adaptive per-pixel and coarse-corner occlusion probing for bokeh discs.
//!
//! Still discs (`unblocked`) and moving trails (`unblocked_trail`) both drive one
//! progressive refinement loop (`unblocked_run`) and one SIMD ray builder (`SightPrep`
//! or `Trail::push_rays`). Pixel rows (`apart == 1`) probe 8 unshared rays, confirm
//! isolated extremes at 16, settle smooth veils at 16 or 32 shared R2 rays, and
//! escalate edges and slivers to 160 and 512 rays; coarse corners (`apart > 1`) start
//! on the shared sequence at 32 rays and refine up to 1024 rays for faint slivers.

use super::{is_free, lines, Ask, Lanes, Work, ALIKE, CAREFUL, DEEP, FAINT, LITTLE, MORE, MOST, UNASKED};
use crate::bokeh::disc::Disc;
use crate::bokeh::spot::{points_base, shared_disc, PixelGen, SightPrep, Spot};
use crate::bokeh::trail::{Trail, TrailLane};
use crate::bokeh::When;
use crate::matter::Sight;
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::{Mx8, LANES, V3};

const PROBE: usize = 8;
const EDGE_PROBE: usize = 16;
const COARSE_PROBE: usize = 32;
const SURE_PROBE: usize = 256;
const VEIL_QUICK: usize = 16;
const VEIL_FINE: usize = 32;
const FEWEST: usize = 2;
const MOST_COLUMNS: usize = 1 << 14;

/// Parameters for one strided row occlusion query of up to eight lanes.
#[derive(Copy, Clone)]
pub(super) struct RowAsk { pub row: usize, pub col: usize, pub apart: usize, pub mask: Mx8, pub mode: Ask, pub size: (usize, usize) }

fn pixel_gens(ask: RowAsk, one: &Spot, lit: Mx8, pixel: f32) -> [Option<PixelGen>; LANES] {
    let loose = one.spread_loose(pixel);
    std::array::from_fn(|l| lit.has(l).then(|| PixelGen::new(combine(one.seed, (ask.row * MOST_COLUMNS + ask.col + l * ask.apart) as u32), loose)))
}

/// Dispatch occlusion queries for either a still/single-instant disc or a moving trail.
pub(super) fn unblocked_disc(disc: &Disc, r: &Prepared, ask: RowAsk, work: &mut Work) -> ([V3; LANES], u8) {
    if let Some(trail) = &disc.trail { return unblocked_trail(disc, trail, r, ask, work); }
    let lit = if ask.apart > 1 {
        disc.pupil_row(&r.scene.camera, (ask.row, ask.col, ask.apart), LANES - 1, ask.size, &mut work.seen);
        ask.mask
    } else {
        disc.locate(&r.scene.camera, (ask.row, ask.col, ask.apart), ask.size, &mut work.seen) & ask.mask
    };
    unblocked(disc.all, r, ask, lit, work)
}

fn unblocked_trail(disc: &Disc, trail: &Trail, r: &Prepared, ask: RowAsk, work: &mut Work) -> ([V3; LANES], u8) {
    let (pixel, mut out) = (2.0 / ask.size.0 as f32, [UNASKED; LANES]);
    let (spans, lit) = trail.spans((ask.row, ask.col, ask.apart), ask.size, ask.mask, ask.apart > 1);
    let lanes = Lanes::from_mask(lit);
    if lanes.is_empty() { return (out, 0); }
    let ((mut s_min, mut s_max), one) = ((f32::INFINITY, f32::NEG_INFINITY), &disc.all[0]);
    let mut lane_data = [TrailLane { span: [0.0; 2], poly: [(0.0, 0.0); 3] }; LANES];
    let (mut px_lo, mut px_hi, mut py_lo, mut py_hi) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for &l in lanes.as_slice() {
        let span = spans[l].unwrap();
        (s_min, s_max) = (s_min.min(span[0]), s_max.max(span[1]));
        let [p0, pm, p1] = trail.pupil_curve(disc.all, &disc.glass, &r.scene.camera, (ask.row, ask.col + l * ask.apart), span, ask.size);
        for (gx, gy) in [p0, pm, p1] { (px_lo, px_hi, py_lo, py_hi) = (px_lo.min(gx), px_hi.max(gx), py_lo.min(gy), py_hi.max(gy)); }
        lane_data[l] = TrailLane { span, poly: [p0, (-3.0 * p0.0 + 4.0 * pm.0 - p1.0, -3.0 * p0.1 + 4.0 * pm.1 - p1.1), (2.0 * p0.0 - 4.0 * pm.0 + 2.0 * p1.0, 2.0 * p0.1 - 4.0 * pm.1 + 2.0 * p1.1)] };
    }
    let pad = 2.0 * pixel / disc.all.iter().map(Spot::least_blur).fold(f32::INFINITY, f32::min).max(1e-9);
    let there = r.matter.between(&trail.lines_in(disc.all, [s_min, s_max], [[px_lo - pad, px_hi + pad], [py_lo - pad, py_hi + pad]]), one.goal);
    if is_free(one, r, &there) { lanes.as_slice().iter().for_each(|&l| out[l] = V3::ONE); return (out, 0); }
    let (gens, sdisc, pbase, m) = (pixel_gens(ask, one, lit, pixel), shared_disc(), points_base(), &mut work.machine);
    let mut run = |from: &mut usize, sights: &mut Vec<Sight>, of_all: usize, some: &[usize], shared: bool| -> usize {
        let (each, start) = (of_all.max(FEWEST), *from);
        *from += each;
        sights.clear();
        sights.reserve(some.len() * each);
        for &l in some {
            let gen = gens[l].expect("lit lane");
            for i in (start..start + each).step_by(LANES) { trail.push_rays(disc.all, lane_data[l], gen.samples8(i as u32, shared, sdisc, pbase), (start + each - i).min(LANES), sights); }
        }
        one.dim(r, &there, sights, m);
        each
    };
    unblocked_run(lanes, ask, lit, 1, &mut work.sights, &mut run)
}

fn unblocked(all: &[Spot], r: &Prepared, ask: RowAsk, lit: Mx8, work: &mut Work) -> ([V3; LANES], u8) {
    let (pixel, one, mut out) = (2.0 / ask.size.0 as f32, &all[0], [UNASKED; LANES]);
    let lanes = Lanes::from_mask(lit);
    if lanes.is_empty() { return (out, 0); }
    let seen = &work.seen;
    let there = r.matter.between(&lines(all, |i| all[i].points(&seen[i], lit, pixel)), one.goal);
    if is_free(one, r, &there) { lanes.as_slice().iter().for_each(|&l| out[l] = V3::ONE); return (out, 0); }
    if one.is_point() {
        work.sights.clear();
        work.sights.extend(lanes.as_slice().iter().map(|&l| one.center_sight(&seen[0], l, combine(one.seed, (ask.row * MOST_COLUMNS + ask.col + l * ask.apart) as u32))));
        one.dim(r, &there, &mut work.sights, &mut work.machine);
        lanes.as_slice().iter().zip(work.sights.iter()).for_each(|(&l, s)| out[l] = s.left);
        return (out, 0);
    }
    let (When { rank, of, .. }, gens, prep) = (one.when, pixel_gens(ask, one, lit, pixel), SightPrep::new(all, pixel));
    let (others, sdisc, pbase, m) = ((of / all.len()).max(1), shared_disc(), points_base(), &mut work.machine);
    let mut run = |from: &mut usize, sights: &mut Vec<Sight>, of_all: usize, some: &[usize], shared: bool| -> usize {
        let each = (of_all / others).max(FEWEST);
        let numbers = *from + rank * each..*from + (rank + 1) * each;
        debug_assert!(numbers.start % all.len() == 0);
        *from += others * each;
        sights.clear();
        sights.reserve(some.len() * each);
        for &l in some {
            let (gen, o8) = (gens[l].expect("lit lane"), prep.origins(seen, l));
            for i in numbers.clone().step_by(LANES) { prep.push_rays(o8, gen.samples8(i as u32, shared, sdisc, pbase), (numbers.end - i).min(LANES), sights); }
        }
        one.dim(r, &there, sights, m);
        each
    };
    unblocked_run(lanes, ask, lit, others, &mut work.sights, &mut run)
}

/// Unified adaptive probe and progressive refinement loop for coarse corners and pixel rows.
fn unblocked_run(
    lanes: Lanes, ask: RowAsk, lit: Mx8, others: usize, sights: &mut Vec<Sight>,
    run: &mut impl FnMut(&mut usize, &mut Vec<Sight>, usize, &[usize], bool) -> usize,
) -> ([V3; LANES], u8) {
    let mut out = [UNASKED; LANES];
    let stats = |each: usize, some: &[usize], sights: &[Sight]| -> ([V3; LANES], [f32; LANES], [f32; LANES]) {
        let (mut means, mut lo_v, mut hi_v) = ([UNASKED; LANES], [0.0f32; LANES], [0.0f32; LANES]);
        for (&l, chunk) in some.iter().zip(sights.chunks(each)) {
            let (mut sum, mut lo, mut hi) = (V3::ZERO, f32::INFINITY, f32::NEG_INFINITY);
            for s in chunk { (sum, lo, hi) = (sum + s.left, lo.min(s.left.y), hi.max(s.left.y)); }
            (means[l], lo_v[l], hi_v[l]) = (sum / each as f32, lo, hi);
        }
        (means, lo_v, hi_v)
    };
    let (extreme, is_veil) = (|y: f32| y < 1e-4 || y > 1.0 - 1e-4, |lo: f32, hi: f32, tol: f32| lo > 1e-4 && hi < 1.0 - 1e-4 && hi - lo <= tol);
    let (mut from, mut asked, mut quick, coarse) = (0usize, 0usize, 0u8, ask.apart > 1);
    let dense_sure = coarse && ask.mode == Ask::Sure && ask.apart <= 2 && lanes.as_slice().len() >= 4;

    let mut torn = if coarse || ask.mode == Ask::Normal {
        let mut probe_from = 0usize;
        let init = if !coarse { PROBE } else { match ask.mode { Ask::Sure if dense_sure => 128, Ask::Sure => SURE_PROBE, Ask::Refine => MORE, Ask::Normal => COARSE_PROBE } };
        let each = run(if coarse { &mut from } else { &mut probe_from }, sights, init, lanes.as_slice(), coarse);
        let (means, lo_v, hi_v) = stats(each, lanes.as_slice(), sights);
        let (mut flat, mut min_y, mut max_y) = ([true; LANES], f32::INFINITY, f32::NEG_INFINITY);
        for &l in lanes.as_slice() { (out[l], flat[l], min_y, max_y) = (means[l], hi_v[l] - lo_v[l] <= ALIKE, min_y.min(means[l].y), max_y.max(means[l].y)); }
        if dense_sure && max_y < 1e-4 { return (out, 0); }
        if ask.mode == Ask::Normal && !lanes.as_slice().iter().any(|&l| !flat[l]) && max_y - min_y <= ALIKE {
            return (out, lanes.as_slice().iter().filter(|&&l| extreme(out[l].y)).fold(0u8, |q, &l| q | (1 << l)));
        }
        let near = |l: usize, r: usize| extreme(out[l].y)
            && (l.saturating_sub(r)..=(l + r).min(LANES - 1)).filter(|&n| n != l && lit.has(n)).any(|n| !flat[n] || (out[n].y - out[l].y).abs() > ALIKE);
        let (mut torn, mut extra) = (Lanes::default(), Lanes::default());
        if each < PROBE { (torn, from) = (lanes, 0); }
        else if coarse {
            let has_dim = lanes.as_slice().iter().any(|&l| (1e-4..LITTLE).contains(&out[l].y));
            for &l in lanes.as_slice() {
                if ask.mode == Ask::Sure { if !flat[l] || out[l].y < LITTLE { torn.push(l); } }
                else if !is_veil(lo_v[l], hi_v[l], 0.35) {
                    if !flat[l] || near(l, 1) || (out[l].y < 1e-4 && has_dim) { torn.push(l); } else if extreme(out[l].y) { quick |= 1 << l; }
                }
            }
            asked = each;
        } else {
            for &l in lanes.as_slice() { if !flat[l] || near(l, 2) { torn.push(l); } else if extreme(out[l].y) { extra.push(l); } }
            if !extra.is_empty() {
                let more = run(&mut probe_from, sights, EDGE_PROBE - PROBE, extra.as_slice(), false);
                let (m2, lo2, hi2) = stats(more, extra.as_slice(), sights);
                for &l in extra.as_slice() { if hi2[l] - lo2[l] > ALIKE || (m2[l].y - out[l].y).abs() > ALIKE { torn.push(l); } else { quick |= 1 << l; } }
            }
        }
        torn
    } else { lanes };

    if !coarse && !torn.is_empty() && ask.mode != Ask::Sure && others == 1 {
        let (mut lo_v, mut hi_v) = ([f32::INFINITY; LANES], [f32::NEG_INFINITY; LANES]);
        for (target, tol) in [(VEIL_QUICK, 0.14), (VEIL_FINE, 0.35)] {
            if asked > 0 && !torn.as_slice().iter().any(|&l| lo_v[l] > 1e-4 && hi_v[l] < 1.0 - 1e-4) { break; }
            let more = run(&mut from, sights, target - asked, torn.as_slice(), true);
            let (m, lo, hi) = stats(more, torn.as_slice(), sights);
            for &l in torn.as_slice() {
                out[l] = if asked == 0 { m[l] } else { (out[l] * asked as f32 + m[l] * more as f32) / (asked + more) as f32 };
                (lo_v[l], hi_v[l]) = (lo_v[l].min(lo[l]), hi_v[l].max(hi[l]));
            }
            asked += more;
            torn.retain(|l| !is_veil(lo_v[l], hi_v[l], tol));
        }
    }

    let stages = if coarse { [((MORE * (ask.apart / CAREFUL).max(1)).min(MOST), LITTLE), (MOST, FAINT), (DEEP, 0.0)] } else { [(MORE, LITTLE), (MOST, 0.0), (0, 0.0)] };
    for (target, limit) in stages {
        if target == 0 || torn.is_empty() { break; }
        let need = target.saturating_sub(asked * others);
        if need > 0 {
            let more = run(&mut from, sights, need, torn.as_slice(), true);
            for (&l, chunk) in torn.as_slice().iter().zip(sights.chunks(more)) { out[l] = chunk.iter().fold(out[l] * asked as f32, |a, s| a + s.left) / (asked + more) as f32; }
            asked += more;
        }
        if limit > 0.0 {
            let dim = out.map(|v| (1e-4..limit).contains(&v.y));
            let beside = |l: usize| dim[l.saturating_sub(1)] || dim[(l + 1).min(LANES - 1)];
            let deep_dark = ask.mode == Ask::Sure && (!coarse || limit >= LITTLE);
            torn.retain(|l| dim[l] || (out[l].y < 1e-4 && (deep_dark || beside(l))));
        }
    }
    (out, quick)
}
