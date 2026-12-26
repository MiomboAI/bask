//! Fireflies: single samples that carry far more light than anything around
//! them. Spread by a filter they turn into blotches, so they are first
//! brought down to what their surroundings support.

use super::plane::Plane;
use em_base::{par, Fx8, V3};
use em_render::{Frame, Light, Part, PARTS};
use std::array::from_fn;

/// How many of the brightest samples around a pixel may be a coincidence; the
/// next one is believed.
const RANK: usize = 5;
/// Samples that it takes to tell. The fewer there are to a pixel, the further
/// around it they are looked for, up to so many pixels away.
const ENOUGH: f32 = 75.0;
const FAR: isize = 6;
/// A sample may stand out this much from the one that is believed ...
const GAIN: f32 = 5.0;
/// ... or from the mean brightness around it.
const LEVEL: f32 = 30.0;

/// The mean of every kind of light without its outliers, and the variance of
/// `Air` light.
pub fn calm(f: &Frame) -> ([Vec<V3>; PARTS], Vec<f32>) {
    let believed = f.light.each_ref().map(|l| believed(f, l));
    // By how much single samples of a pixel are above what is believed there,
    // or is brought by its others: the sun between leaves shines on some of
    // the many samples of very few pixels.
    let over = |l: &Light, most: f32, i: usize| {
        let others = (l.mean[i] - l.peak[0][i] - l.peak[1][i]).luma();
        let most = (most / l.count[i].max(1) as f32).max(others);
        l.peak.each_ref().map(|p| (1.0 - most / p[i].luma().max(1e-30)).max(0.0))
    };
    let sure = |l: &Light, b: &Plane, i: usize| {
        let [x, y] = over(l, b.pixel(i), i);
        (l.mean[i] - l.peak[0][i] * x - l.peak[1][i] * y).luma().max(0.0)
    };
    let around = Plane::from_fn(f.w, f.h, |i| f.light.iter().zip(&believed).map(|(l, b)| sure(l, b, i)).sum()).blur(3);
    let excess = |k: usize, i: usize| over(&f.light[k], believed[k].pixel(i).max(LEVEL * around.pixel(i)), i);
    let mean = from_fn(|k| {
        let l = &f.light[k];
        let calm = |i: usize| {
            let [x, y] = excess(k, i);
            (l.mean[i] - l.peak[0][i] * x - l.peak[1][i] * y).max(V3::ZERO)
        };
        all(f, calm)
    });
    let k = Part::Air as usize;
    let var = |i: usize| {
        let (l, n) = (&f.light[k], f.light[k].count[i].max(1) as f32);
        // The excess is taken out of the sum of the squares as well.
        let wild: f32 = excess(k, i).iter().zip(&l.peak).map(|(x, p)| p[i].len2() * (1.0 - (1.0 - x).powi(2)) * n).sum();
        let squares = f.var[i] * (n - 1.0) + l.mean[i].len2() - wild;
        ((squares - mean[k][i].len2()) / (n - 1.0).max(1.0)).max(0.0)
    };
    let var = all(f, var);
    (mean, var)
}

/// A value for every pixel.
fn all<T: Send>(f: &Frame, of: impl Fn(usize) -> T + Sync) -> Vec<T> {
    par::map(f.h, |y| (y * f.w..(y + 1) * f.w).map(&of).collect::<Vec<_>>()).into_iter().flatten().collect()
}

/// How bright a sample may be, by the brightest ones around it.
fn believed(f: &Frame, l: &Light) -> Plane {
    let (w, h) = (f.w, f.h);
    let each = l.count.iter().sum::<u32>() as f32 / (w * h) as f32;
    let reach = (2..FAR).find(|r| ((2 * r + 1) * (2 * r + 1)) as f32 * each >= ENOUGH).unwrap_or(FAR);
    let peaks = [0, 1].map(|s| Plane::from_fn(w, h, |i| l.peak[s][i].luma() * l.count[i] as f32));
    let mut most = Plane::new(w, h);
    most.fill_rows(|y, row| {
        for (x, to) in (0isize..).step_by(8).zip(row.chunks_mut(8)) {
            let known = ranked(&peaks, reach, x, y as isize) * GAIN;
            to.copy_from_slice(&known.to_array()[..to.len()]);
        }
    });
    most
}

/// The first of the brightest samples around eight pixels to be believed.
fn ranked(peaks: &[Plane; 2], reach: isize, x: isize, y: isize) -> Fx8 {
    let mut top = [Fx8::zero(); RANK + 1];
    for p in peaks {
        for dy in -reach..=reach {
            for dx in -reach..=reach {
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

    /// One wild sample must go, and with it the variance it brought. A lamp
    /// that fills several pixels must stay as it is, and so must the sun where
    /// it shows between leaves in a single one.
    #[test]
    fn sparks_go_and_lamps_stay() {
        let (w, h) = (32, 24);
        let mut f = Frame::new(w, h);
        let l = &mut f.light[0];
        l.count.fill(8);
        let at = |x: usize, y: usize| y * w + x;
        for i in 0..w * h {
            let lamp = (20..23).contains(&(i % w)) && (10..13).contains(&(i / w));
            let v = V3::splat(if lamp { 500.0 } else { 1.0 });
            l.mean[i] = v;
            l.peak.iter_mut().for_each(|p| p[i] = v * (1.0 / 8.0));
        }
        // One of the eight samples is 4000 instead of 1.
        let spark = at(6, 6);
        let mean = 4007.0 / 8.0;
        l.mean[spark] = V3::splat(mean);
        l.peak[0][spark] = V3::splat(500.0);
        let square = (4000.0f32 * 4000.0 + 7.0) / 8.0;
        f.var[spark] = 3.0 * (square - mean * mean) / 7.0;
        // Four of sixty-four samples meet the sun.
        let sun = at(26, 18);
        l.count[sun] = 64;
        l.mean[sun] = V3::splat((4.0 * 1e6 + 60.0) / 64.0);
        l.peak.iter_mut().for_each(|p| p[sun] = V3::splat(1e6 / 64.0));
        let whole = l.mean[sun].x;
        let ([mean, ..], var) = calm(&f);
        assert_eq!(mean[sun].x, whole);
        assert!(mean[spark].x < 8.0, "spark left at {}", mean[spark].x);
        assert!(var[spark] < 60.0, "variance left at {}", var[spark]);
        assert_eq!(mean[at(21, 11)].x, 500.0);
        assert_eq!(mean[at(20, 10)].x, 500.0);
    }
}
