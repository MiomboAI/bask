//! Blur of what is out of focus.
//!
//! What lies behind the plane of focus and what lies before it are spread apart from
//! each other, in cells of a few pixels, and then laid under and over what is sharp. So
//! neither do sharp things leave a halo in a blurred ground, nor does that creep over them.

use super::smooth::TILE;
use super::table::{Grid, Lines, Table};
use em_base::{par, Fx8, V3x8, LANES, V3};
use std::f32::consts::PI;

/// Points whose discs have a smaller radius than this, in pixels, are sharp; from the
/// second on only the blurred picture shows them.
pub const SHARP: f32 = 0.7;
const SOFT: f32 = 3.0;
/// If no disc is larger than this nobody misses the blur.
pub const LEAST: f32 = 2.0;
/// Pixels along the side of a cell.
const SIDE: usize = 4;
/// Discs with a radius of more than so many cells are looked up in cells twice as large:
/// all that they cover are asked, or small bright things would become patterns.
const WIDE: f32 = 6.0;

/// How much of a point with a disc of the radius `r` the blurred picture shows.
pub fn softness(r: f32) -> f32 {
    let t = ((r - SHARP) / (SOFT - SHARP)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Spread the points of a picture `w` pixels wide over their `discs`, which are below zero
/// for what lies before the plane of focus.
pub fn blur(px: &mut [V3], discs: &[f32], w: usize) {
    let h = px.len() / w;
    let most = discs.iter().fold(0f32, |m, r| m.max(r.abs()));
    // Nobody asks further away than this: what is wider goes into larger cells.
    let rim = (most / SIDE as f32).min(WIDE) as usize + 2;
    let g = Grid::new(w.div_ceil(SIDE), h.div_ceil(SIDE), rim);
    // Before the plane of focus there is often nothing at all.
    let over = discs.iter().any(|r| *r < -SHARP);
    // Colour times share, share, and radius of cells: those behind, and those before.
    let mut behind = Table::new(g, [0.0; 5]);
    let mut before = if over { Table::new(g, [0.0; 5]) } else { Table::empty(g) };
    {
        let fill = |k: usize, (mut behind, mut before): (Lines<5>, Option<Lines<5>>)| {
            for (j, x) in (0..behind.len()).flat_map(|j| (0..g.w).map(move |x| (j, x))) {
                let (mut sum, mut radius) = ([(V3::ZERO, 0.0); 2], [0.0; 2]);
                let (top, left) = ((k * TILE + j) * SIDE, x * SIDE);
                let mut count = 0.0;
                for y in top..(top + SIDE).min(h) {
                    for i in y * w + left..y * w + (left + SIDE).min(w) {
                        let (r, side) = (discs[i].abs(), (discs[i] < 0.0) as usize);
                        let s = softness(r);
                        sum[side] = (sum[side].0 + px[i] * s, sum[side].1 + s);
                        radius[side] += r * s;
                        count += 1.0;
                    }
                }
                let put = |out: &mut Lines<5>, side: usize| {
                    let (c, s) = sum[side];
                    let c = c / count;
                    out.put_one((x, j), [c.x, c.y, c.z, s / count, radius[side] / s.max(1e-9)]);
                };
                put(&mut behind, 0);
                if let Some(before) = &mut before {
                    put(before, 1);
                }
            }
        };
        let befores = before.parts(TILE).into_iter().map(Some).chain(std::iter::repeat_with(|| None));
        let parts: Vec<_> = behind.parts(TILE).into_iter().zip(befores).collect();
        if g.w * g.h < 4096 || par::threads() <= 1 {
            parts.into_iter().enumerate().for_each(|(k, p)| fill(k, p));
        } else {
            par::map_into(parts, fill);
        }
    }
    let (behind, before) = (spread(&behind, SIDE), over.then(|| spread(&before, SIDE)));
    let apply = |k: usize, px: &mut [V3]| {
        for (j, line) in px.chunks_mut(w).enumerate() {
            let y = k * SIDE + j;
            for x in (0..w).step_by(LANES) {
                let n = LANES.min(w - x);
                let of = |layer: &Table<4>| between(layer, (x, y), SIDE);
                let radius = Fx8::from_array(std::array::from_fn(|l| if l < n { discs[y * w + x + l] } else { 0.0 }));
                if before.is_none() && radius.le(Fx8::splat(SHARP)).all() {
                    continue;
                }
                let own = V3x8::from_lanes(|l| if l < n { line[x + l] } else { V3::ZERO });
                let ([a, b, c, share], [e, f, d, over]) = (of(&behind), before.as_ref().map_or([Fx8::zero(); 4], of));
                let t = ((radius - SHARP) * (1.0 / (SOFT - SHARP))).clamp(0.0, 1.0);
                let t = share.gt(Fx8::splat(1e-3)).select(t * t * (t * -2.0 + 3.0), Fx8::zero());
                let under = V3x8::mix(own, V3x8::new(a, b, c) / share.max(Fx8::splat(1e-3)), t);
                let all = V3x8::mix(under, V3x8::new(e, f, d) / over.max(Fx8::splat(1e-3)), over.min(Fx8::one()));
                (0..n).for_each(|l| line[x + l] = all.lane(l));
            }
        }
    };
    if px.len() < 16_384 || par::threads() <= 1 {
        px.chunks_mut(w * SIDE).enumerate().for_each(|(k, px)| apply(k, px));
    } else {
        par::chunks_mut(px, w * SIDE, apply);
    }
}

/// What lies at eight points between the four cells around each, that are `side` points wide.
fn between(layer: &Table<4>, (x, y): (usize, usize), side: usize) -> [Fx8; 4] {
    let g = layer.g;
    let at = |v: Fx8, n: usize| {
        let v = ((v + 0.5) * (1.0 / side as f32) - 0.5).clamp(0.0, (n - 1) as f32);
        (v.floor(), v - v.floor())
    };
    let ((x0, fx), (y0, fy)) = (at(Fx8::from_array(std::array::from_fn(|l| (x + l) as f32)), g.w), at(Fx8::splat(y as f32), g.h));
    let (xs, y0) = (x0.to_array(), y0.lane(0) as usize);
    let mut sum = [Fx8::zero(); 4];
    for (i, j, share) in [(0, 0, fx.inv() * fy.inv()), (1, 0, fx * fy.inv()), (0, 1, fx.inv() * fy), (1, 1, fx * fy)] {
        let of = layer.each(&xs.map(|x| ((x as usize + i).min(g.w - 1), (y0 + j).min(g.h - 1))));
        (0..4).for_each(|k| sum[k] += of[k] * share);
    }
    sum
}

/// Colour times share, and share, of all discs that reach each cell, which is `side` pixels
/// wide.
fn spread(layer: &Table<5>, side: usize) -> Table<4> {
    let g = layer.g;
    let (tw, th) = (g.w.div_ceil(TILE), g.h.div_ceil(TILE));
    // The largest disc in each tile, and then the largest that reaches it.
    let mut largest = vec![0f32; tw * th];
    for (y, x) in (0..g.h).flat_map(|y| (0..g.w).map(move |x| (y, x))) {
        let [.., share, r] = layer.one(x, y);
        let of = &mut largest[y / TILE * tw + x / TILE];
        *of = of.max(if share > 0.0 { r } else { 0.0 });
    }
    let across = (TILE * side) as f32;
    let reach = |x: usize, y: usize| {
        let from = |i: usize| {
            let gap = |a: usize, b: usize| a.abs_diff(b).saturating_sub(1) as f32 * across;
            if largest[i] >= gap(i % tw, x).hypot(gap(i / tw, y)) { largest[i] } else { 0.0 }
        };
        (0..largest.len()).map(from).fold(0.0, f32::max)
    };
    let radii: Vec<f32> = (0..tw * th).map(|i| reach(i % tw, i / tw)).collect();
    let most = WIDE * side as f32;
    let wider = (radii.iter().any(|r| *r > most) && g.w.min(g.h) > 2).then(|| spread(&halved(layer), side * 2));
    let mut out = Table::new(g, [0.0; 4]);
    let work = |k: usize, mut out: Lines<4>| {
        for x in (0..g.w).step_by(LANES) {
            let radius = radii[k * tw + x / TILE];
            if radius == 0.0 {
                continue;
            }
            if let Some(wider) = wider.as_ref().filter(|_| radius > most) {
                (0..out.len()).for_each(|j| out.put_along(x, j, between(wider, (x, k * TILE + j), 2)));
                continue;
            }
            let cells = (radius / side as f32).ceil() as isize;
            let all = (-cells..=cells).flat_map(|dy| (-cells..=cells).map(move |dx| (dx, dy)));
            let taps: Vec<(isize, isize, f32)> = all.map(|(dx, dy)| (dx, dy, (dx as f32).hypot(dy as f32) * side as f32)).filter(|t| t.2 < radius + 0.5 * side as f32).collect();
            for j in 0..out.len() {
                let mut sum = [Fx8::zero(); 4];
                for (dx, dy, far) in &taps {
                    let y = (k * TILE + j) as isize + dy;
                    if !(0..g.h as isize).contains(&y) {
                        continue;
                    }
                    let [r, g_, b, share, disc] = layer.along(x as isize + dx, y as usize);
                    // Each disc shares out its light over all that it covers.
                    let disc = disc.max(Fx8::splat(side as f32 * 0.5));
                    let covers = ((disc - *far) * (1.0 / side as f32) + 0.5).clamp(0.0, 1.0);
                    let w = covers * ((side * side) as f32 / PI) / disc.sq();
                    for (s, v) in sum.iter_mut().zip([r, g_, b, share]) {
                        *s = v.mul_add(w, *s);
                    }
                }
                out.put_along(x, j, sum);
            }
        }
    };
    let parts = out.parts(TILE);
    if g.w * g.h < 4096 || par::threads() <= 1 {
        parts.into_iter().enumerate().for_each(|(k, out)| work(k, out));
    } else {
        par::map_into(parts, work);
    }
    out
}

/// The same in cells twice as large.
fn halved(layer: &Table<5>) -> Table<5> {
    let of = layer.g;
    let g = of.halved();
    let mut out = Table::new(g, [0.0; 5]);
    let work = |k: usize, mut out: Lines<5>| {
        for (j, x) in (0..out.len()).flat_map(|j| (0..g.w).map(move |x| (j, x))) {
            let y = k * TILE + j;
            let mut sum = [0.0; 5];
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, l)| (2 * x + i, 2 * y + l)).into_iter().filter(|(x, y)| *x < of.w && *y < of.h);
            let mut count = 0.0;
            for (x, y) in four {
                let [r, g, b, share, radius] = layer.one(x, y);
                sum.iter_mut().zip([r, g, b, share, radius * share]).for_each(|(s, v)| *s += v);
                count += 1.0;
            }
            let [r, g, b, share, radius] = sum;
            out.put_one((x, j), [r / count, g / count, b / count, share / count, radius / share.max(1e-9)]);
        }
    };
    let parts = out.parts(TILE);
    if g.w * g.h < 4096 || par::threads() <= 1 {
        parts.into_iter().enumerate().for_each(|(k, out)| work(k, out));
    } else {
        par::map_into(parts, work);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 96;

    fn sum(px: &[V3]) -> f32 {
        px.iter().map(|p| p.x).sum()
    }

    #[test]
    fn light_is_spread_and_none_is_lost() {
        // A spot far out of focus on black ground that is as far away.
        let mut px = vec![V3::ZERO; W * W];
        (44..52).for_each(|y| px[y * W + 44..y * W + 52].fill(V3::ONE));
        let before = sum(&px);
        blur(&mut px, &[16.0; W * W], W);
        let after = sum(&px);
        assert!((after / before - 1.0).abs() < 0.05, "{before} {after}");
        // By its area it is .08 all over the disc.
        let (middle, outside) = (px[48 * W + 48].x, px[48 * W + 72].x);
        assert!((0.04..0.16).contains(&middle) && outside < 0.01, "{middle} {outside}");
        // What is even stays even.
        let mut px = vec![V3::splat(2.0); W * W];
        blur(&mut px, &[16.0; W * W], W);
        assert!(px.iter().all(|p| (p.x - 2.0).abs() < 0.02), "{:?}", px[0]);
    }

    #[test]
    fn a_sharp_thing_leaves_no_halo_in_a_blurred_ground() {
        // The left half is sharp and bright, the right one far behind it and dark.
        let left = |i: usize| i % W < W / 2;
        let mut px: Vec<V3> = (0..W * W).map(|i| if left(i) { V3::splat(10.0) } else { V3::splat(1.0) }).collect();
        let discs: Vec<f32> = (0..W * W).map(|i| if left(i) { 0.0 } else { 16.0 }).collect();
        blur(&mut px, &discs, W);
        let (own, beside) = (px[48 * W + W / 2 - 1].x, px[48 * W + W / 2 + 2].x);
        assert!(own == 10.0 && (beside - 1.0).abs() < 0.05, "{own} {beside}");
    }

    #[test]
    fn what_is_near_creeps_over_what_is_sharp() {
        let near = |i: usize| i % W < W / 2;
        let mut px: Vec<V3> = (0..W * W).map(|i| if near(i) { V3::splat(10.0) } else { V3::splat(1.0) }).collect();
        let discs: Vec<f32> = (0..W * W).map(|i| if near(i) { -16.0 } else { 0.0 }).collect();
        blur(&mut px, &discs, W);
        let [inside, beside, away] = [10, W / 2 + 4, W / 2 + 24].map(|x| px[48 * W + x].x);
        assert!(inside > 9.5 && (3.0..8.0).contains(&beside) && (away - 1.0).abs() < 0.05, "{inside} {beside} {away}");
    }
}
