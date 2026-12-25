//! Titles, laid over the picture after development: they are no part of what
//! the camera saw, so film neither blurs nor grains them.

use em_base::color::{linear_to_srgb, srgb_to_linear};
use em_base::{par, V3};
use em_scene::Title;

/// Darkness of the soft shade that keeps white letters apart from a white
/// picture (dark ones on either side need none), and its reach in picture
/// heights.
const SHADE: f32 = 0.62;
const REACH: f32 = 0.013;

/// Lay titles over a picture of code values: black goes behind all of them.
pub fn titles(px: &mut [V3], w: usize, h: usize, all: &[Title]) {
    let black = all.iter().map(|t| t.black).fold(0.0, f32::max);
    if black > 0.0 {
        px.iter_mut().for_each(|p| *p = *p * (1.0 - black));
    }
    all.iter().filter(|t| t.opacity > 0.0).for_each(|t| letter(px, w, h, t));
}

fn letter(px: &mut [V3], w: usize, h: usize, t: &Title) {
    let scale = h as f32;
    let at = (0.5 * (1.0 + t.anchor[0]) * w as f32, 0.5 * (1.0 - t.anchor[1]) * scale);
    let mut lines: Vec<Vec<(f32, f32)>> =
        t.outlines.iter().map(|l| l.iter().map(|p| (at.0 + p[0] * scale, at.1 - p[1] * scale)).collect()).collect();
    // Work on the part of the picture around the letters.
    let reach = (REACH * scale).round().max(1.0) as usize;
    let span = |axis: fn(&(f32, f32)) -> f32, n: usize| {
        let (lo, hi) = lines.iter().flatten().map(axis).fold((f32::MAX, f32::MIN), |e, v| (e.0.min(v), e.1.max(v)));
        let pad = (3 * reach + 1) as f32;
        ((lo - pad).clamp(0.0, n as f32) as usize, (hi + pad).clamp(0.0, n as f32) as usize)
    };
    let ((x0, x1), (y0, y1)) = (span(|p| p.0, w), span(|p| p.1, h));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    lines.iter_mut().flatten().for_each(|p| *p = (p.0 - x0 as f32, p.1 - y0 as f32));
    let (bw, bh) = (x1 - x0, y1 - y0);
    let ink = coverage(bw, bh, &lines);
    let shade = blurred(&ink, bw, bh, reach);
    let deep = SHADE * t.color.luma().min(1.0) * t.opacity;
    par::chunks_mut(&mut px[y0 * w..y1 * w], w, |y, row| {
        for (x, p) in row[x0..x1].iter_mut().enumerate() {
            let (k, s) = (ink[y * bw + x] * t.opacity, shade[y * bw + x]);
            if s > 0.0 || k > 0.0 {
                // Thin strokes cover little of what lies around them, but
                // need their shade as much. Light adds up in linear terms,
                // also along an edge.
                let near = 1.0 - (1.0 - s).powi(4);
                let behind = p.map(srgb_to_linear) * (1.0 - deep * p.luma() * near);
                *p = behind.mix(t.color, k).map(linear_to_srgb);
            }
        }
    });
}

/// Exact share of every pixel that lies inside the outlines (y down).
///
/// Each edge leaves in its row what it adds to all pixels right of it; the
/// running sum along the row is the covered area.
fn coverage(w: usize, h: usize, outlines: &[Vec<(f32, f32)>]) -> Vec<f32> {
    let mut acc = vec![0.0f32; w * h];
    for l in outlines {
        for (i, a) in l.iter().enumerate() {
            edge(&mut acc, w, h, *a, l[(i + 1) % l.len()]);
        }
    }
    for row in acc.chunks_exact_mut(w) {
        let mut sum = 0.0;
        for v in row {
            sum += *v;
            *v = sum.abs().min(1.0);
        }
    }
    acc
}

fn edge(acc: &mut [f32], w: usize, h: usize, a: (f32, f32), b: (f32, f32)) {
    if a.1 == b.1 {
        return;
    }
    let (sign, a, b) = if a.1 < b.1 { (1.0, a, b) } else { (-1.0, b, a) };
    let slope = (b.0 - a.0) / (b.1 - a.1);
    let (first, last) = (a.1.max(0.0), b.1.min(h as f32));
    let mut y = first;
    while y < last {
        let row = y as usize;
        let end = last.min(row as f32 + 1.0);
        let tall = (end - y) * sign;
        let (x0, x1) = (a.0 + (y - a.1) * slope, a.0 + (end - a.1) * slope);
        let (lo, hi) = (x0.min(x1).clamp(0.0, w as f32), x0.max(x1).clamp(0.0, w as f32));
        let line = &mut acc[row * w..][..w];
        // Share of the area right of the edge, pixel by pixel.
        let mut before = 0.0;
        for x in lo as usize..=(hi as usize).min(w - 1) {
            let (l, r) = (x as f32, x as f32 + 1.0);
            let past = if hi - lo < 1e-6 {
                if lo <= l { 1.0 } else { (r - lo).clamp(0.0, 1.0) }
            } else {
                // Mean over the pixel of how much of the edge lies left of it.
                let done = |x: f32| {
                    let u = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
                    0.5 * u * u * (hi - lo) + (x - hi).max(0.0)
                };
                done(r) - done(l)
            };
            line[x] += tall * (past - before);
            before = past;
        }
        if let Some(next) = line.get_mut(hi as usize + 1) {
            *next += tall * (1.0 - before);
        }
        y = end;
    }
}

/// Three box blurs of radius `r`, close to a Gaussian.
fn blurred(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = src.to_vec();
    let mut line = vec![0.0; w.max(h)];
    let mut pass = |a: &mut [f32], first: usize, step: usize, n: usize| {
        let at = |i: isize| first + i.clamp(0, n as isize - 1) as usize * step;
        let mut sum: f32 = (-(r as isize)..=r as isize).map(|i| a[at(i)]).sum();
        for (i, l) in line[..n].iter_mut().enumerate() {
            *l = sum / (2 * r + 1) as f32;
            sum += a[at((i + r + 1) as isize)] - a[at(i as isize - r as isize)];
        }
        for (i, l) in line[..n].iter().enumerate() {
            a[first + i * step] = l.max(1e-6) - 1e-6;
        }
    };
    for _ in 0..3 {
        (0..h).for_each(|y| pass(&mut a, y * w, 1, w));
        (0..w).for_each(|x| pass(&mut a, x, w, h));
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(l: &[(f32, f32)]) -> Vec<f32> {
        coverage(12, 10, &[l.to_vec()])
    }

    #[test]
    fn pixels_know_how_much_of_them_is_covered() {
        // A rectangle off the grid and a triangle: exact area, exact edges.
        let c = cover(&[(2.25, 3.5), (6.5, 3.5), (6.5, 7.0), (2.25, 7.0)]);
        assert!((c.iter().sum::<f32>() - 4.25 * 3.5).abs() < 1e-4);
        assert!((c[4 * 12 + 2] - 0.75).abs() < 1e-5 && (c[3 * 12 + 3] - 0.5).abs() < 1e-5 && (c[5 * 12 + 6] - 0.5).abs() < 1e-5);
        assert_eq!((c[5 * 12 + 4], c[5 * 12 + 8]), (1.0, 0.0));
        let t = cover(&[(1.0, 1.0), (10.3, 2.2), (4.1, 9.4)]);
        let area = 0.5 * ((10.3 - 1.0) * (9.4 - 1.0) - (4.1 - 1.0) * (2.2 - 1.0f32));
        assert!((t.iter().sum::<f32>() - area).abs() < 1e-3, "{} {area}", t.iter().sum::<f32>());
    }

    #[test]
    fn outlines_may_leave_the_picture() {
        let c = cover(&[(-5.0, -3.0), (30.0, -3.0), (30.0, 4.0), (-5.0, 4.0)]);
        assert!(c[..48].iter().all(|v| (*v - 1.0).abs() < 1e-5) && c[48..].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn black_goes_behind_every_title() {
        let square = vec![vec![[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]]];
        let letters = Title { outlines: square, color: V3::ONE, opacity: 1.0, ..Title::default() };
        let card = Title { black: 1.0, ..Title::default() };
        let mut px = vec![V3::splat(0.5); 16 * 8];
        titles(&mut px, 16, 8, &[letters, card]);
        assert_eq!(px[4 * 16], V3::ZERO);
        assert!((px[4 * 16 + 8].x - 1.0).abs() < 1e-4);
    }
}
