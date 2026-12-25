//! Fireflies: single samples that carry far more light than anything around
//! them. Spread by a filter they turn into blotches, so they are first
//! brought down to what their surroundings support.

use super::plane::Plane;
use em_base::{par, Fx8, V3};
use em_render::{Frame, Light};

/// How many of the brightest samples of the neighbourhood (5x5 pixels, two
/// halves) may be a coincidence; the next one is believed.
const RANK: usize = 5;
/// A sample may stand out this much from the one that is believed ...
const GAIN: f32 = 5.0;
/// ... or from the mean brightness around it.
const LEVEL: f32 = 30.0;

/// Mean brightness around every pixel, the brightest samples left out.
pub fn surroundings(f: &Frame) -> Plane {
    let rest = |l: &Light, i: usize| (l.mean(i) - (l.peak[0][i] + l.peak[1][i]) * 0.5).luma().max(0.0);
    Plane::from_fn(f.w, f.h, |i| f.light.iter().map(|l| rest(l, i)).sum()).blur(3)
}

/// Mean and variance of one kind of light without its outliers.
pub fn calm(f: &Frame, l: &Light, around: &Plane) -> (Vec<V3>, Vec<V3>) {
    let (w, h) = (f.w, f.h);
    let peaks = [0, 1].map(|s| Plane::from_fn(w, h, |i| l.peak[s][i].luma()));
    let rows = par::map(h, |y| {
        let mut row = Vec::with_capacity(w);
        for x in (0..w).step_by(8) {
            let believed = (ranked(&peaks, x as isize, y as isize) * GAIN).to_array();
            let near = around.load(x as isize, y as isize).to_array();
            for k in 0..8.min(w - x) {
                let i = y * w + x + k;
                let count = [0, 1].map(|s| f.count[s][i].max(1) as f32);
                let n = count[0] + count[1];
                let (mut mean, mut var) = (l.mean(i), l.var[i]);
                for (peak, count) in l.peak.iter().map(|p| p[i]).zip(count) {
                    let keep = believed[k].max(LEVEL * near[k] / count) / peak.luma();
                    if keep < 1.0 {
                        // Take the excess out of the mean and of the squares.
                        let sample = peak * count;
                        let squares = var * (n - 1.0) + mean * mean - sample * sample * ((1.0 - keep * keep) / n);
                        mean = (mean - peak * ((1.0 - keep) * 0.5)).max(V3::ZERO);
                        var = ((squares - mean * mean) / (n - 1.0)).max(V3::ZERO);
                    }
                }
                row.push((mean, var));
            }
        }
        row
    });
    rows.into_iter().flatten().unzip()
}

/// The first of the brightest samples around eight pixels to be believed.
fn ranked(peaks: &[Plane; 2], x: isize, y: isize) -> Fx8 {
    let mut top = [Fx8::zero(); RANK + 1];
    for p in peaks {
        for dy in -2..=2 {
            for dx in -2..=2 {
                let mut v = p.load(x + dx, y + dy);
                for t in &mut top {
                    (*t, v) = (t.max(v), t.min(v));
                }
            }
        }
    }
    top[RANK]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One wild sample must go, and with it the variance it brought; a lamp
    /// that fills several pixels must stay as it is.
    #[test]
    fn sparks_go_and_lamps_stay() {
        let (w, h) = (32, 24);
        let mut f = Frame::new(w, h);
        f.count = [vec![4; w * h], vec![4; w * h]];
        let l = &mut f.light[0];
        let at = |x: usize, y: usize| y * w + x;
        for i in 0..w * h {
            let lamp = (20..23).contains(&(i % w)) && (10..13).contains(&(i / w));
            let v = V3::splat(if lamp { 500.0 } else { 1.0 });
            for s in 0..2 {
                l.half[s][i] = v;
                l.peak[s][i] = v * (1.0 / 4.0);
            }
        }
        // One of the four samples of a half is 4000 instead of 1.
        let spark = at(6, 6);
        l.half[1][spark] = V3::splat(1000.75);
        l.peak[1][spark] = V3::splat(1000.0);
        let mean = 1001.75 / 2.0;
        let square = (4000.0f32 * 4000.0 + 7.0) / 8.0;
        l.var[spark] = V3::splat((square - mean * mean) / 7.0);
        let (mean, var) = calm(&f, &f.light[0], &surroundings(&f));
        assert!(mean[spark].x < 8.0, "spark left at {}", mean[spark].x);
        assert!(var[spark].x < 20.0, "variance left at {}", var[spark].x);
        assert_eq!(mean[at(21, 11)].x, 500.0);
        assert_eq!(mean[at(20, 10)].x, 500.0);
    }
}
