//! How many paths each pixel of a shot needs.
//!
//! The filter cleans some pictures from one path per pixel and others hardly
//! from forty, and how noisy they are before it does not tell which. So the
//! frames in the middle of the shot are taken with few paths, and the one in
//! their midst is cleaned twice, each time with the help of half of the
//! others: whatever is not the same in both would crawl from frame to frame.
//! If so few are enough, these are the frames of the film itself, and need not be
//! taken again.
//!
//! What an eye sees of noise depends on how many paths there are to a piece of
//! the picture, not on how many pixels it is cut into. So a large picture may
//! have less than one per pixel.

use em_base::hash::combine;
use em_base::V3;
use em_lang::{Error, Stage};
use em_post::denoise::REACH;
use em_post::{denoise, develop, Exposure, Plate};
use em_render::{render as trace, Settings, ShotCache};
use em_scene::Look;
use std::collections::BTreeMap;

/// Paths of the trial, for the whole picture: one per pixel if it is 960 by
/// 540. That is enough for many shots, and edges and textures want no less.
const FEW: f32 = 518_400.0;
/// Paths per pixel that the sampler likes. Fewer than half a one save hardly any
/// time, since every pixel is looked at anyway, and cost up to 3 dB.
const STEPS: [f32; 12] = [0.5, 0.75, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0];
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

/// Frames of a film, by their number, that wait to be cleaned and developed.
pub type Taken = BTreeMap<usize, (Plate, Look)>;

/// How frame `f` of a film is taken.
pub fn settings(f: usize, (w, h): (usize, usize), spp: f32) -> Settings {
    Settings { w, h, seed: f as u32 + 1, ..Settings::default() }.with_paths(spp)
}

/// Paths per pixel for a shot of so many `frames`, and those of them that have been
/// taken with as many to find that out.
pub fn needed(stage: &mut Stage, frames: usize, size: (usize, usize), exposure: &Exposure, cache: &mut ShotCache) -> Result<(f32, Taken), Vec<Error>> {
    let few = fewest(size.0, size.1);
    let (left, taken) = left(stage, frames, size, few, exposure, cache)?;
    let spp = grant(few, left);
    Ok((spp, if spp == few { taken } else { Taken::default() }))
}

/// How much still differs when the middle of a shot is taken twice with `few`
/// paths per pixel, and all the frames of that.
fn left(stage: &mut Stage, frames: usize, (w, h): (usize, usize), few: f32, exposure: &Exposure, cache: &mut ShotCache) -> Result<(f32, Taken), Vec<Error>> {
    let mid = frames / 2;
    let mut half = |odd: usize| -> Result<(Vec<V3>, Taken), Vec<Error>> {
        let near = (mid.saturating_sub(REACH)..frames.min(mid + REACH + 1)).filter(|f| *f == mid || f.abs_diff(mid) % 2 == odd);
        let near: Vec<usize> = near.collect();
        let (mut plates, mut looks) = (vec![], vec![]);
        for f in &near {
            let set = settings(*f, (w, h), few);
            // The one in the middle is there twice, and the film's is that of the first half.
            let seed = if *f == mid && odd == 1 { combine(set.seed, 1) } else { set.seed };
            let scene = stage.scene(*f)?;
            plates.push(Plate::new(&trace(&scene, cache, &Settings { seed, ..set })));
            looks.push(scene.look);
        }
        let at = near.iter().position(|f| *f == mid).expect("is among them");
        let seen = develop(&denoise(&plates, at), w, h, exposure, &plates[at].camera, &looks[at], mid as u32);
        Ok((seen, near.into_iter().zip(plates.into_iter().zip(looks)).collect()))
    };
    let ((a, first), (b, mut taken)) = (half(0)?, half(1)?);
    taken.extend(first);
    Ok((unlike(&a, &b, w, SQUARES), taken))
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
/// mean over squares, `cols` of them across, less where the picture itself is
/// busy.
fn unlike(a: &[V3], b: &[V3], w: usize, cols: usize) -> f32 {
    let (cols, h) = (cols.min(w), a.len() / w);
    let rows = (h * cols / w).max(1);
    // By square: pixels, the difference, and brightness and its square.
    let mut sums = vec![[0.0f32; 4]; cols * rows];
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        let (a, b) = (a.luma() * 255.0, b.luma() * 255.0);
        let mid = 0.5 * (a + b);
        let square = &mut sums[i / w * rows / h * cols + i % w * cols / w];
        square.iter_mut().zip([1.0, a - b, mid, mid * mid]).for_each(|(s, v)| *s += v);
    }
    let squares: Vec<_> = sums.iter().map(|[n, d, m, m2]| (d.abs() / n, m / n, m2 / n)).collect();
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
    use em_base::hash::Rng;
    use em_lang::{Cache, Film};
    use em_post::{meter, still};

    #[test]
    fn grain_passes_and_blotches_do_not() {
        let (w, h) = (64, 32);
        let flat = vec![V3::splat(0.5); w * h];
        let with = |f: &dyn Fn(usize, usize) -> bool| -> Vec<V3> {
            (0..w * h).map(|i| V3::splat(0.5 + if f(i % w, i / w) { 0.01 } else { -0.01 })).collect()
        };
        let (grain, blotches) = (with(&|x, y| (x + y) % 2 == 0), with(&|x, y| (x / 16 + y / 16) % 2 == 0));
        assert!(unlike(&flat, &grain, w, w / 4) < 0.01);
        let seen = unlike(&flat, &blotches, w, w / 4);
        assert!((seen - 2.55).abs() < 0.01, "{seen}");
        // The same over busy ground.
        let busy = |p: &[V3]| p.iter().enumerate().map(|(i, v)| *v + V3::splat(if i % 3 == 0 { 0.2 } else { -0.1 })).collect::<Vec<_>>();
        let hidden = unlike(&busy(&flat), &busy(&blotches), w, w / 4);
        assert!(hidden < 0.4 * seen, "{hidden} of {seen}");
    }

    #[test]
    fn large_pictures_need_fewer_paths_per_pixel() {
        let sizes = [(320, 180), (640, 360), (960, 540), (1280, 720), (1920, 1080), (3840, 2160)];
        assert_eq!(sizes.map(|(w, h)| fewest(w, h)), [8.0, 2.0, 1.0, 0.5, 0.5, 0.5]);
        assert_eq!([0.4, 1.0, 1.3, 1.6, 2.4, 9.0].map(|d| grant(1.0, d * CALM)), [1.0, 1.0, 2.0, 3.0, 8.0, 32.0]);
        assert_eq!([0.4, 1.0, 1.3, 1.6, 2.4, 9.0].map(|d| grant(0.5, d * CALM)), [0.5, 0.5, 1.0, 2.0, 4.0, 32.0]);
    }

    /// The same difference counts the same whatever the size of the picture.
    #[test]
    fn squares_grow_with_the_picture() {
        let noise = |w: usize, seed: usize| -> Vec<V3> {
            (0..w * w / 2).map(|i| V3::splat(0.5 + 0.1 * Rng::new((seed * w * w + i) as u32).f())).collect()
        };
        let seen = |w: usize| unlike(&noise(w, 0), &noise(w, 1), w, 24);
        let [below, at, above] = [94, 96, 98].map(seen);
        assert!((below / at - 1.0).abs() < 0.1 && (above / at - 1.0).abs() < 0.1, "{below} {at} {above}");
    }

    /// A ball under the sky is nearly clean from few paths, a room that is lit
    /// by what comes in at one window is not.
    #[test]
    fn rooms_need_more_paths_than_a_ball() {
        let left = |src: &str| {
            let film = Film::compile(src).unwrap();
            let (mut stage, mut cache) = (film.stage(0, Cache::default()).unwrap(), ShotCache::new(Some(still), 0));
            let scene = stage.scene(0).unwrap();
            let seen = trace(&scene, &mut cache, &Settings { w: 96, h: 54, spp: 4, ..Settings::default() });
            let exposure = meter(&[seen], &scene.look);
            // Of a shot of one frame, which nothing helps to clean.
            left(&mut stage, 1, (96, 54), 0.5, &exposure, &mut cache).unwrap().0
        };
        let (ball, room) = (left("ball 3\ntable\nsky broken\ncamera on ball"), left(include_str!("../../../bench/scenes/room.em")));
        assert!(ball > 0.05 && ball < 0.5 * room, "ball {ball}, room {room}");
    }
}
