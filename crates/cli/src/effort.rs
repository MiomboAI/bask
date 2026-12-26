//! How many paths each pixel of a shot needs.
//!
//! The filter cleans some pictures from one path per pixel and others hardly
//! from forty, and how noisy they are before it does not tell which. So the
//! frames in the middle of the shot are taken with few paths, and the one in
//! their midst is cleaned twice, each time with the help of half of the
//! others: whatever is not the same in both would crawl from frame to frame.
//!
//! What an eye sees of noise depends on how many paths there are to a piece of
//! the picture, not on how many pixels it is cut into. So a large picture may
//! have less than one per pixel.

use em_base::V3;
use em_lang::{Error, Stage};
use em_post::denoise::REACH;
use em_post::{denoise, develop, Exposure, Plate};
use em_render::{render as trace, Settings, ShotCache};

/// Paths of the trial, for the whole picture: one per pixel if it is 960 by
/// 540. That is enough for many shots, and edges and textures want no less.
const FEW: f32 = 518_400.0;
/// Paths per pixel that the sampler likes.
const STEPS: [f32; 13] = [0.25, 0.5, 0.75, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0];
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
pub fn needed(stage: &mut Stage, frames: usize, (w, h): (usize, usize), exposure: &Exposure, cache: &mut ShotCache) -> Result<f32, Vec<Error>> {
    let (mid, few) = (frames / 2, fewest(w, h));
    let look = stage.scene(mid)?.look;
    let mut half = |odd: usize| -> Result<Vec<V3>, Vec<Error>> {
        let near = (mid.saturating_sub(REACH)..frames.min(mid + REACH + 1)).filter(|f| *f == mid || f.abs_diff(mid) % 2 == odd);
        let near: Vec<usize> = near.collect();
        let mut plates = vec![];
        for f in &near {
            let set = Settings { w, h, seed: (2 * f + odd) as u32, ..Settings::default() }.with_paths(few);
            plates.push(Plate::new(&trace(&stage.scene(*f)?, cache, &set)));
        }
        let at = near.iter().position(|f| *f == mid).expect("is among them");
        Ok(develop(&denoise(&plates, at), w, h, exposure, &plates[at].camera, &look, mid as u32))
    };
    let (a, b) = (half(0)?, half(1)?);
    Ok(grant(few, unlike(&a, &b, w, (w / SQUARES).max(1))))
}

/// Paths per pixel that make `FEW` of a picture.
pub fn fewest(w: usize, h: usize) -> f32 {
    step(FEW / (w * h) as f32)
}

/// Paths per pixel that bring the difference `left` by `few` down to `CALM`.
fn grant(few: f32, left: f32) -> f32 {
    step(few * (left / CALM).powf(TOIL)).max(few)
}

/// The first of the `STEPS` that is not much below `ask`.
fn step(ask: f32) -> f32 {
    STEPS.into_iter().find(|n| *n >= 0.85 * ask).unwrap_or(STEPS[STEPS.len() - 1])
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
    }

    #[test]
    fn large_pictures_need_fewer_paths_per_pixel() {
        let sizes = [(320, 180), (640, 360), (960, 540), (1280, 720), (1920, 1080), (3840, 2160)];
        assert_eq!(sizes.map(|(w, h)| fewest(w, h)), [8.0, 2.0, 1.0, 0.5, 0.25, 0.25]);
        assert_eq!([0.4, 1.0, 1.3, 1.6, 2.4, 9.0].map(|d| grant(1.0, d * CALM)), [1.0, 1.0, 2.0, 3.0, 8.0, 32.0]);
        assert_eq!([0.4, 1.0, 1.3, 1.6, 2.4, 9.0].map(|d| grant(0.25, d * CALM)), [0.25, 0.25, 0.5, 0.75, 2.0, 32.0]);
    }
}
