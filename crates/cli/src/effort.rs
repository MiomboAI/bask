//! How many paths each pixel of a shot needs.
//!
//! The filter cleans some pictures from one path per pixel and others hardly
//! from forty, and how noisy they are before it does not tell which. So the
//! frames in the middle of the shot are taken with few paths, and the one in
//! their midst is cleaned twice, each time with the help of half of the
//! others: whatever is not the same in both would crawl from frame to frame.

use em_base::V3;
use em_lang::{Error, Stage};
use em_post::denoise::REACH;
use em_post::{denoise, develop, Exposure, Plate};
use em_render::{render as trace, Settings, ShotCache};

/// Paths per pixel of the trial, enough for many shots, and the most that a
/// shot gets.
const FEW: u32 = 1;
const MOST: u32 = 32;
/// Squares across the picture that are compared: what is finer than that
/// passes for film grain.
const SQUARES: usize = 240;
/// Difference that nobody sees move, of 255. The film itself, with the help of
/// all frames around, has three quarters of it.
const CALM: f32 = 1.6;
/// The number of paths has to grow by this power of the difference that is too
/// much: the filter takes more from few of them.
const TOIL: f32 = 2.5;
/// Where brightness varies by more than so much, of 255, differences are
/// harder to see; they have to grow by this power of it.
const PLAIN: f32 = 4.0;
const MASK: f32 = 0.7;

/// Paths per pixel for a shot of so many `frames`.
pub fn needed(stage: &mut Stage, frames: usize, (w, h): (usize, usize), exposure: &Exposure, cache: &mut ShotCache) -> Result<u32, Vec<Error>> {
    let mid = frames / 2;
    let look = stage.scene(mid)?.look;
    let mut half = |odd: usize| -> Result<Vec<V3>, Vec<Error>> {
        let near = (mid.saturating_sub(REACH)..frames.min(mid + REACH + 1)).filter(|f| *f == mid || f.abs_diff(mid) % 2 == odd);
        let near: Vec<usize> = near.collect();
        let mut plates = vec![];
        for f in &near {
            let set = Settings { w, h, spp: FEW, seed: (2 * f + odd) as u32, ..Settings::default() };
            plates.push(Plate::new(&trace(&stage.scene(*f)?, cache, &set)));
        }
        let at = near.iter().position(|f| *f == mid).expect("is among them");
        Ok(develop(&denoise(&plates, at), w, h, exposure, &plates[at].camera, &look, mid as u32))
    };
    let (a, b) = (half(0)?, half(1)?);
    Ok(grant(unlike(&a, &b, w, (w / SQUARES).max(1))))
}

/// Paths that bring the difference left by `FEW` down to `CALM`, in steps that
/// the sampler likes.
fn grant(left: f32) -> u32 {
    let ask = FEW as f32 * (left / CALM).powf(TOIL);
    [1, 2, 3, 4, 6, 8, 12, 16, 24, MOST].into_iter().find(|n| *n as f32 >= 0.85 * ask).unwrap_or(MOST)
}

/// How much the difference between two pictures `w` wide shows, of 255: the
/// mean over squares of `side` pixels, less where the picture itself is busy.
fn unlike(a: &[V3], b: &[V3], w: usize, side: usize) -> f32 {
    let (cols, rows) = (w / side, a.len() / w / side);
    if cols * rows == 0 {
        return 0.0;
    }
    let area = (side * side) as f32;
    // By square: the difference, and mean and mean square of the brightness.
    let square = |k: usize| {
        let (x, y) = (k % cols * side, k / cols * side);
        let at = (y..y + side).flat_map(|y| (x..x + side).map(move |x| y * w + x));
        let (d, m, m2) = at.fold((0.0, 0.0, 0.0), |(d, m, m2), i| {
            let (a, b) = (a[i].luma() * 255.0, b[i].luma() * 255.0);
            let mid = 0.5 * (a + b);
            (d + a - b, m + mid, m2 + mid * mid)
        });
        (d.abs() / area, m / area, m2 / area)
    };
    let squares: Vec<_> = (0..cols * rows).map(square).collect();
    let shows = |k: usize| {
        let near = |i: usize, n: usize| i.saturating_sub(1)..(i + 2).min(n);
        let around = near(k / cols, rows).flat_map(|y| near(k % cols, cols).map(move |x| y * cols + x));
        let (n, m, m2) = around.fold((0.0, 0.0, 0.0), |(n, m, m2), i| (n + 1.0, m + squares[i].1, m2 + squares[i].2));
        let busy = (m2 / n - (m / n).powi(2)).max(0.0).sqrt();
        squares[k].0 / (busy / PLAIN).max(1.0).powf(MASK)
    };
    (0..squares.len()).map(shows).sum::<f32>() / squares.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grain_passes_and_blotches_do_not() {
        let (w, h) = (64, 32);
        let flat = vec![V3::splat(0.5); w * h];
        let with = |f: &dyn Fn(usize, usize) -> bool| -> Vec<V3> {
            (0..w * h).map(|i| V3::splat(0.5 + if f(i % w, i / w) { 0.01 } else { -0.01 })).collect()
        };
        let (grain, blotches) = (with(&|x, y| (x + y) % 2 == 0), with(&|x, y| (x / 16 + y / 16) % 2 == 0));
        assert!(unlike(&flat, &grain, w, 4) < 0.01);
        let seen = unlike(&flat, &blotches, w, 4);
        assert!((seen - 2.55).abs() < 0.01, "{seen}");
        // The same over busy ground.
        let busy = |p: &[V3]| p.iter().enumerate().map(|(i, v)| *v + V3::splat(if i % 3 == 0 { 0.2 } else { -0.1 })).collect::<Vec<_>>();
        let hidden = unlike(&busy(&flat), &busy(&blotches), w, 4);
        assert!(hidden < 0.4 * seen, "{hidden} of {seen}");
        assert_eq!([0.4, 1.0, 1.3, 1.6, 2.4, 9.0].map(|d| grant(d * CALM)), [1, 1, 2, 3, 8, 32]);
    }
}
