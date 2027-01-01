//! Continuous piecewise-linear trails for moving bokeh discs.
//!
//! Moving lamps that stay on one side of the focal plane are stored as one `Trail`
//! of 2 to 17 uniform-time keyframes instead of dozens of separate discs. Rows clip
//! segments analytically, integrate overlapping shutter spans with adaptive Simpson
//! quadrature (coarse steps inside the convex pupil, fine steps on rim crossings),
//! and cast occlusion rays along each pixel's active shutter interval.

use super::disc::APART;
use super::hidden::{lines, Hidden};
use super::spot::{push_trail_rays, FilmPacket, Glass, Samples8, Spot};
use crate::frame::Overlay;
use crate::matter::Sight;
use em_base::{Fx8, Mx8, V3x8, LANES};
use em_geo::Lines;
use em_scene::Camera;
use std::ops::Range;

const COARSE_PX: f32 = 48.0;
const MAX_DEPTH: u8 = 12;
type Tap = (f32, f32, V3x8, Fx8, V3x8, Fx8, u8);

#[derive(Copy, Clone)]
pub(super) struct TrailLane { pub span: [f32; 2], pub poly: [(f32, f32); 3] }

struct Seg { s: [f32; 2], x: [f32; 2], y: [f32; 2], r: [f32; 2], d: [f32; 2], way_px: f32, way_pupil: f32, r_min_px: f32, step_px: f32 }

impl Seg {
    #[inline(always)]
    fn clip_box(&self, (cx, hx): (f32, f32), (cy, hy): (f32, f32)) -> Option<(f32, f32)> {
        let (mut t0, mut t1, dr) = (0.0f32, 1.0f32, self.r[1] - self.r[0]);
        let abs = |a: f32, d: f32, r0: f32, t0: &mut f32, t1: &mut f32| clip_le(r0 - a, d - dr, t0, t1) && clip_le(r0 + a, -d - dr, t0, t1);
        (abs(self.y[0] - cy, self.y[1] - self.y[0], self.r[0] + hy, &mut t0, &mut t1)
            && (hx.is_infinite() || abs(self.x[0] - cx, self.x[1] - self.x[0], self.r[0] + hx, &mut t0, &mut t1)))
        .then_some((t0, t1))
    }
}

/// One moving lamp represented as a continuous trail of uniform-time keyframes.
pub(super) struct Trail { segs: Vec<Seg>, s_start: f32, inv_ds: f32, pixel: f32, pub r_min_px: f32 }

#[inline(always)]
fn clip_le(c: f32, m: f32, t0: &mut f32, t1: &mut f32) -> bool {
    if m > 1e-12 { *t1 = (*t1).min(c / m); } else if m < -1e-12 { *t0 = (*t0).max(c / m); } else if c < 0.0 { return false; }
    *t0 <= *t1
}

#[inline(always)]
fn clip_circle(dx0: f32, dy0: f32, vx: f32, vy: f32, r0: f32, dr: f32, (t0, t1): (f32, f32)) -> Option<(f32, f32)> {
    let (a, b, c) = (vx * vx + vy * vy - dr * dr, dx0 * vx + dy0 * vy - r0 * dr, dx0 * dx0 + dy0 * dy0 - r0 * r0);
    if a.abs() <= 1e-12 { let (mut lo, mut hi) = (t0, t1); return clip_le(-c, 2.0 * b, &mut lo, &mut hi).then_some((lo, hi)); }
    let disc = b * b - a * c;
    if disc < 0.0 { return (a < 0.0).then_some((t0, t1)); }
    let sq = disc.sqrt();
    let (lo, hi) = if a > 0.0 { (((-b - sq) / a).max(t0), ((-b + sq) / a).min(t1)) } else {
        let (r_lo, r_hi) = ((-b + sq) / a, (-b - sq) / a);
        (if t0 <= r_lo { t0 } else { t0.max(r_hi) }, if t1 >= r_hi { t1 } else { t1.min(r_lo) })
    };
    (lo <= hi).then_some((lo, hi))
}

impl Trail {
    pub fn new(all: &[Spot], glass: &Glass, pixel: f32) -> Option<Trail> {
        if all[0].when.turn.is_some() || all.len() < 2 { return None; }
        let mut r_min_px = f32::INFINITY;
        let segs: Vec<Seg> = all.windows(2).map(|w| {
            let ((a, b), way) = ((&w[0], &w[1]), w[0].way(&w[1]));
            let seg_r = (a.reach().min(b.reach()) / pixel).max(0.5);
            r_min_px = r_min_px.min(seg_r);
            Seg {
                s: [a.image.s, b.image.s], x: [a.image.x, b.image.x], y: [a.image.y, b.image.y],
                r: [a.bounds(&glass.lens, pixel), b.bounds(&glass.lens, pixel)], d: [a.disc_reach(pixel), b.disc_reach(pixel)],
                way_px: way / pixel, way_pupil: way / a.least_blur().min(b.least_blur()).max(1e-9),
                r_min_px: seg_r, step_px: (0.35 * seg_r).clamp(0.25, 2.0),
            }
        }).collect();
        let (s_start, inv_ds) = (segs[0].s[0], 1.0 / (segs[0].s[1] - segs[0].s[0]).max(1e-12));
        Some(Trail { segs, s_start, inv_ds, pixel, r_min_px })
    }

    #[inline(always)]
    fn locate_seg(&self, s: f32) -> (usize, f32) {
        let u = (s - self.s_start) * self.inv_ds;
        let idx = (u.max(0.0) as usize).min(self.segs.len() - 1);
        (idx, (u - idx as f32).clamp(0.0, 1.0))
    }

    pub fn columns(&self, hy: f32, (w, _): (usize, usize)) -> Range<usize> {
        let col = |x: f32| (((x + 1.0) / self.pixel).max(0.0) as usize).min(w);
        let (mut start, mut end) = (w, 0usize);
        for seg in &self.segs {
            if let Some((t0, t1)) = seg.clip_box((0.0, f32::INFINITY), (hy, 0.0)) {
                let (xa, ra) = (seg.x[0] + (seg.x[1] - seg.x[0]) * t0, seg.r[0] + (seg.r[1] - seg.r[0]) * t0);
                let (xb, rb) = (seg.x[0] + (seg.x[1] - seg.x[0]) * t1, seg.r[0] + (seg.r[1] - seg.r[0]) * t1);
                (start, end) = (start.min(col((xa - ra).min(xb - rb))), end.max(col((xa + ra).max(xb + rb) + self.pixel)));
            }
        }
        start..end
    }

    pub fn box_span(&self, (row, col): (usize, usize), side: usize, (w, h): (usize, usize)) -> Option<[f32; 2]> {
        let half = 0.5 * side as f32 * self.pixel;
        let (cx, cy) = ((col as f32 + 0.5 * side as f32) * self.pixel - 1.0, h as f32 / w as f32 - (row as f32 + 0.5 * side as f32) * self.pixel);
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for seg in &self.segs {
            if let Some((t0, t1)) = seg.clip_box((cx, half), (cy, half)) {
                (lo, hi) = (lo.min(seg.s[0] + (seg.s[1] - seg.s[0]) * t0), hi.max(seg.s[0] + (seg.s[1] - seg.s[0]) * t1));
            }
        }
        (lo <= hi).then_some([lo, hi])
    }

    pub fn spans(&self, (row, x, apart): (usize, usize, usize), (w, h): (usize, usize), lit: Mx8, always: bool) -> ([Option<[f32; 2]>; LANES], Mx8) {
        let (hy, mut spans, mut mask) = (h as f32 / w as f32 - (row as f32 + 0.5) * self.pixel, [None; LANES], 0u32);
        for l in lit.each() {
            if let Some(span) = self.point_span(((x + l * apart) as f32 + 0.5) * self.pixel - 1.0, hy, always) { (spans[l], mask) = (Some(span), mask | (1 << l)); }
        }
        (spans, Mx8::from_bits(mask))
    }

    fn point_span(&self, hx: f32, hy: f32, always: bool) -> Option<[f32; 2]> {
        let ((mut lo, mut hi), (mut best_d2, mut best_s, mut any_loose)) = ((f32::INFINITY, f32::NEG_INFINITY), (f32::INFINITY, 0.0f32, false));
        for seg in &self.segs {
            let ((vx, vy), clip) = ((seg.x[1] - seg.x[0], seg.y[1] - seg.y[0]), seg.clip_box((hx, 0.0), (hy, 0.0)));
            if let Some(ab) = clip {
                any_loose = true;
                if let Some((c0, c1)) = clip_circle(seg.x[0] - hx, seg.y[0] - hy, vx, vy, seg.d[0], seg.d[1] - seg.d[0], ab) {
                    (lo, hi) = (lo.min(seg.s[0] + (seg.s[1] - seg.s[0]) * c0), hi.max(seg.s[0] + (seg.s[1] - seg.s[0]) * c1));
                    continue;
                }
            }
            if clip.is_some() || always {
                let ((a, b), v2) = (clip.unwrap_or((0.0, 1.0)), vx * vx + vy * vy);
                let tc = if v2 > 1e-12 { (-((seg.x[0] - hx) * vx + (seg.y[0] - hy) * vy) / v2).clamp(a, b) } else { 0.5 * (a + b) };
                let d2 = (seg.x[0] + vx * tc - hx).powi(2) + (seg.y[0] + vy * tc - hy).powi(2);
                if d2 < best_d2 { (best_d2, best_s) = (d2, seg.s[0] + (seg.s[1] - seg.s[0]) * tc); }
            }
        }
        if lo <= hi { Some([lo, hi]) } else if any_loose || always { Some([best_s, best_s]) } else { None }
    }

    pub fn spots_in(&self, all: &[Spot], [s_lo, s_hi]: [f32; 2]) -> Vec<Spot> {
        let at = |s: f32| { let (k, t) = self.locate_seg(s); all[k].lerp_full(&all[k + 1], t) };
        let mut out = vec![at(s_lo)];
        out.extend(all.iter().filter(|s| s.image.s > s_lo + 1e-5 && s.image.s < s_hi - 1e-5).cloned());
        if s_hi > s_lo + 1e-5 { out.push(at(s_hi)); }
        out
    }

    pub fn lines_in(&self, all: &[Spot], span: [f32; 2], p_box: [[f32; 2]; 2]) -> Lines { lines(&self.spots_in(all, span), |_| p_box) }

    pub fn pupil_curve(&self, all: &[Spot], glass: &Glass, cam: &Camera, (row, col): (usize, usize), [s_lo, s_hi]: [f32; 2], (w, h): (usize, usize)) -> [(f32, f32); 3] {
        let pt = ((col as f32 + 0.5) * self.pixel - 1.0, h as f32 / w as f32 - (row as f32 + 0.5) * self.pixel);
        let at = |s: f32| { let (k, t) = self.locate_seg(s); Spot::pupil_between(&all[k], &all[k + 1], t, glass, cam, pt, self.pixel) };
        let p0 = at(s_lo);
        if (s_hi - s_lo).abs() <= 1e-6 { [p0, p0, p0] } else { [p0, at(0.5 * (s_lo + s_hi)), at(s_hi)] }
    }

    #[inline(always)]
    pub fn push_rays(&self, all: &[Spot], lane: TrailLane, samples: Samples8, count: usize, sights: &mut Vec<Sight>) {
        let ([s0, s1], [c0, c1, c2], (s_u, px, py, lx, ly, seeds)) = (lane.span, lane.poly, samples);
        let s_ray = Fx8::splat(s0) + s_u * (s1 - s0);
        let pupil = (Fx8::splat(c0.0) + s_u * (Fx8::splat(c1.0) + s_u * c2.0), Fx8::splat(c0.1) + s_u * (Fx8::splat(c1.1) + s_u * c2.1));
        let ((k0, _), (k1, _)) = (self.locate_seg(s0), self.locate_seg(s1));
        if k0 == k1 {
            let t = ((s_ray - self.segs[k0].s[0]) * self.inv_ds).max(Fx8::zero()).min(Fx8::one());
            push_trail_rays((&all[k0], &all[k0 + 1]), (t, s_ray), pupil, samples, (self.pixel, count), sights);
            return;
        }
        let (sa, pxa, pya, lxa, lya, qxa, qya) = (s_ray.to_array(), px.to_array(), py.to_array(), lx.to_array(), ly.to_array(), pupil.0.to_array(), pupil.1.to_array());
        for m in 0..count {
            let (k, t) = self.locate_seg(sa[m]);
            push_trail_rays((&all[k], &all[k + 1]), (Fx8::splat(t), Fx8::splat(sa[m])), (Fx8::splat(qxa[m]), Fx8::splat(qya[m])), (Fx8::zero(), Fx8::splat(pxa[m]), Fx8::splat(pya[m]), Fx8::splat(lxa[m]), Fx8::splat(lya[m]), [seeds[m]; LANES]), (self.pixel, 1), sights);
        }
    }

    pub fn draw_row(&self, (all, glass): (&[Spot], &Glass), cam: &Camera, (row, h): (usize, usize), line: &mut [Overlay], hidden: Option<&Hidden>) {
        const TAPS_THIN: [(f32, f32); 4] = [(0.211_324_87, 0.211_324_87), (0.788_675_13, 0.211_324_87), (0.211_324_87, 0.788_675_13), (0.788_675_13, 0.788_675_13)];
        let (w, taps): (usize, &[(f32, f32)]) = (line.len(), if self.r_min_px < 3.0 { &TAPS_THIN } else { &[(0.5, 0.5)] });
        let (scale, mut stack) = (1.0 / taps.len() as f32, [(0.0, 0.0, V3x8::zero(), Fx8::zero(), V3x8::zero(), Fx8::zero(), 0u8); 16]);
        for x in self.columns(h as f32 / w as f32 - (row as f32 + 0.5) * self.pixel, (w, h)).step_by(LANES) {
            let left = hidden.map_or(V3x8::one(), |h| h.left(row, x));
            if !left.max_comp().gt(Fx8::zero()).any() { continue; }
            let sum = taps.iter().fold(V3x8::zero(), |acc, &(ox, oy)| {
                let hx = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + ox)) * self.pixel - 1.0;
                acc + self.integrate(all, glass, cam, hx, h as f32 / w as f32 - (row as f32 + oy) * self.pixel, &mut stack)
            });
            let light = (sum * scale * left).to_lanes();
            for (l, o) in line[x..].iter_mut().take(LANES).enumerate() { o.light += light[l]; }
        }
    }

    fn integrate(&self, all: &[Spot], glass: &Glass, cam: &Camera, hx: Fx8, hy: f32, stack: &mut [Tap; 16]) -> V3x8 {
        let (px, pw, hy_v) = (0.5 * (hx.lane(0) + hx.lane(LANES - 1)), 0.5 * (hx.lane(LANES - 1) - hx.lane(0)), Fx8::splat(hy));
        let (mut pkt, mut total) = (None::<FilmPacket>, V3x8::zero());
        for (k, seg) in self.segs.iter().enumerate() {
            let Some(ab) = seg.clip_box((px, pw), (hy, 0.0)) else { continue };
            let Some((t0, t1)) = clip_circle(seg.x[0] - px, seg.y[0] - hy, seg.x[1] - seg.x[0], seg.y[1] - seg.y[0], seg.r[0] + pw, seg.r[1] - seg.r[0], ab) else { continue };
            if t1 - t0 <= 1e-7 { continue; }
            let (pkt, a, b) = (*pkt.get_or_insert_with(|| FilmPacket::new(glass, cam, hx, hy_v)), &all[k], &all[k + 1]);
            let (soft, beyond) = (a.soft(self.pixel).max(b.soft(self.pixel)), glass.lens.beyond(a.least_blur().min(b.least_blur())));
            let fixed_soft = (a.image.blur == b.image.blur && a.own == b.own).then_some((a.soft(self.pixel), glass.lens.beyond(a.least_blur())));
            let (in_margin, out_margin) = (soft + soft * soft * 0.1, soft + beyond + 0.05);
            let n0 = (((t1 - t0) * seg.way_px / (0.7 * seg.r_min_px).clamp(1.5, COARSE_PX)).ceil() as usize).max(1);
            let eval = |t: f32| pkt.shine_between(a, b, t, glass, fixed_soft, self.pixel);
            let ((mut prev_f, mut prev_i), mut seg_sum) = (eval(t0), V3x8::zero());
            for step in 0..n0 {
                let (ta, tb) = (t0 + (t1 - t0) * (step as f32 / n0 as f32), t0 + (t1 - t0) * ((step + 1) as f32 / n0 as f32));
                let (next_f, next_i) = eval(tb);
                stack[0] = (ta, tb, prev_f, prev_i, next_f, next_i, 0);
                let mut sp = 1usize;
                (prev_f, prev_i) = (next_f, next_i);
                while sp > 0 {
                    sp -= 1;
                    let (ta, tb, fa, ia, fb, ib, depth) = stack[sp];
                    let ((dt, tm), (fm, im)) = ((tb - ta, 0.5 * (ta + tb)), eval(0.5 * (ta + tb)));
                    let lit = fa.max_comp().gt(Fx8::zero()) | fm.max_comp().gt(Fx8::zero()) | fb.max_comp().gt(Fx8::zero());
                    let lane_out = (!lit) & ia.max(im).max(ib).lt(Fx8::splat(-(out_margin + 0.25 * dt * seg.way_pupil * APART)));
                    if lane_out.all() { continue; }
                    let in_thr = Fx8::splat(in_margin + 0.08 * dt * seg.way_pupil);
                    let lane_in = ia.gt(in_thr) & im.gt(in_thr) & ib.gt(in_thr);
                    if dt * seg.way_px <= seg.step_px || depth >= MAX_DEPTH || (lane_in | lane_out).all() {
                        seg_sum += (fa + fm * 4.0 + fb) * (dt * (1.0 / 6.0));
                    } else {
                        (stack[sp], stack[sp + 1], sp) = ((tm, tb, fm, im, fb, ib, depth + 1), (ta, tm, fa, ia, fm, im, depth + 1), sp + 2);
                    }
                }
            }
            total += seg_sum * (seg.s[1] - seg.s[0]);
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bokeh::When;
    use crate::lens::Lens;
    use em_base::{v3, Xf, V3};
    use em_scene::{Camera, Item, Light, LightShape, Material, Scene};
    use std::sync::Arc;

    #[test]
    fn moving_trail_matches_dense_instants() {
        let (w, h) = (960, 540);
        let pixel = 2.0 / w as f32;
        for (c0, c1, r, fstop) in [(v3(-45.0, 2.0, -400.0), v3(45.0, 6.0, -400.0), 1.5, 1.8), (v3(-12.0, 0.0, -100.0), v3(12.0, 0.0, -100.0), 0.12, 2.8)] {
            let camera = Camera { xf: [Xf::ID; 2], fstop, focal: 85.0, ..Camera::default() };
            let light = Light::new(LightShape::Sphere { c: c0, r }, V3::splat(10.0));
            let item = Item {
                shape: Arc::new(em_geo::Shape::new(em_geo::shapes::sphere(r, 8))),
                xf: [Xf::ID, Xf::translate(c1 - c0)],
                materials: vec![Arc::new(Material::default())],
                id: 1,
                light: Some(0),
                no_shadow: false,
                off_camera: false,
            };
            let sc = Scene { items: vec![item], lights: vec![light], camera, ..Scene::default() };
            let lens = Lens::new(&sc.camera);
            let make = |s: f32, rank: usize| {
                let mut sp = Spot::of_lamp(&sc, 0, s).unwrap().eased(&lens, pixel);
                sp.light = V3::splat(10.0);
                sp.when = When { s, at: (0.5, 0.5), rank, of: 2, turn: None };
                sp
            };
            let keys = [make(0.0, 0), make(1.0, 1)];
            let glass = keys[0].glass(&lens, pixel);
            let trail = Trail::new(&keys, &glass, pixel).unwrap();
            let hy = 0.5 * (keys[0].image.y + keys[1].image.y);
            let row = ((h as f32 / w as f32 - hy) / pixel) as usize;
            let cols = trail.columns(hy, (w, h));
            let (mut max_err, mut peak, mut sum_got, mut sum_ref) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            const DENSE: usize = 4096;
            let mut stack: [Tap; 16] = [(0.0, 0.0, V3x8::zero(), Fx8::zero(), V3x8::zero(), Fx8::zero(), 0); 16];
            for x in cols.step_by(LANES) {
                let hx = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + 0.5)) * pixel - 1.0;
                let got = trail.integrate(&keys, &glass, &sc.camera, hx, hy, &mut stack).y.to_array();
                let mut want = [0.0f32; LANES];
                for k in 0..DENSE {
                    let s = (k as f32 + 0.5) / DENSE as f32;
                    let sp = keys[0].lerp_full(&keys[1], s);
                    let sh = sp.shine(&glass, &sc.camera, hx, Fx8::splat(hy), pixel).share.y.to_array();
                    for l in 0..LANES { want[l] += sh[l] * 10.0 / DENSE as f32; }
                }
                for l in 0..LANES {
                    peak = peak.max(want[l]);
                    max_err = max_err.max((got[l] - want[l]).abs());
                    sum_got += got[l];
                    sum_ref += want[l];
                }
            }
            assert!(peak > 0.0 && row < h);
            assert!(max_err < 0.015 * peak, "r={r}: max_err={max_err} peak={peak}");
            assert!((sum_got / sum_ref - 1.0).abs() < 0.005, "r={r}: energy {sum_got} vs {sum_ref}");
        }
    }

    #[test]
    fn small_moving_lamps_in_focus_leave_an_even_streak() {
        let (w, h) = (960, 540);
        let pixel = 2.0 / w as f32;
        let (c0, c1, r) = (v3(-22.0, 0.0, -200.0), v3(22.0, 0.0, -200.0), 0.08);
        let camera = Camera { xf: [Xf::ID; 2], fstop: 8.0, focal: 50.0, focus: [200.0; 2], ..Camera::default() };
        let light = Light::new(LightShape::Sphere { c: c0, r }, V3::splat(20.0));
        let item = Item {
            shape: Arc::new(em_geo::Shape::new(em_geo::shapes::sphere(r, 8))),
            xf: [Xf::ID, Xf::translate(c1 - c0)],
            materials: vec![Arc::new(Material::default())],
            id: 1,
            light: Some(0),
            no_shadow: false,
            off_camera: false,
        };
        let sc = Scene { items: vec![item], lights: vec![light], camera, ..Scene::default() };
        assert!(crate::bokeh::Bokeh::new(&sc, None, w).draws(0));
        let lens = Lens::new(&sc.camera);
        let make = |s: f32, rank: usize| {
            let mut sp = Spot::of_lamp(&sc, 0, s).unwrap().eased(&lens, pixel);
            sp.light = V3::splat(20.0);
            sp.when = When { s, at: (0.5, 0.5), rank, of: 2, turn: None };
            sp
        };
        let keys = [make(0.0, 0), make(1.0, 1)];
        let glass = keys[0].glass(&lens, pixel);
        let trail = Trail::new(&keys, &glass, pixel).unwrap();
        let cols = trail.columns(0.0, (w, h));
        assert!(cols.len() > 250);
        let mut vals = vec![];
        let mut stack: [Tap; 16] = [(0.0, 0.0, V3x8::zero(), Fx8::zero(), V3x8::zero(), Fx8::zero(), 0); 16];
        for x in cols.clone().step_by(LANES) {
            let hx = Fx8::from_array(std::array::from_fn(|l| (x + l) as f32 + 0.5)) * pixel - 1.0;
            let v = trail.integrate(&keys, &glass, &sc.camera, hx, 0.0, &mut stack).y.to_array();
            for l in 0..LANES { if x + l < cols.end { vals.push(v[l]); } }
        }
        let trim = vals.len() / 10;
        let mid = &vals[trim..vals.len() - trim];
        let (lo, hi) = (mid.iter().copied().fold(f32::INFINITY, f32::min), mid.iter().copied().fold(0.0f32, f32::max));
        assert!(lo > 0.0 && hi / lo < 1.03, "beading: lo={lo} hi={hi}");
    }
}
