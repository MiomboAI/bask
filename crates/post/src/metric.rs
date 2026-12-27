//! How far a picture is from the truth, and how much a sequence flickers.
//!
//! The truth is rendered twice, each time with other random numbers. A picture
//! differs from either by its own error and by the grain that is left in the
//! other. As the two grains know nothing of each other, the product of the two
//! differences is on average the square of the error alone. So grain in a
//! reference neither hides an error nor passes for one.

use em_base::V3;

/// The truth, in two independent halves.
pub type Truth<'a> = [&'a [V3]; 2];

/// Relative mean squared error on linear light, robust against single
/// outliers (the largest 0.1% of pixels are ignored).
pub fn rel_mse(a: &[V3], [s, t]: Truth) -> f32 {
    let light = |i: usize| 0.5 * (s[i].luma() + t[i].luma());
    let mean = (0..a.len()).map(light).sum::<f32>() / a.len() as f32;
    let eps = (mean * 0.05).powi(2).max(1e-12);
    let mut e: Vec<f32> = (0..a.len()).map(|i| (a[i] - s[i]).dot(a[i] - t[i]) / 3.0 / (light(i).powi(2) + eps)).collect();
    let keep = e.len() - e.len() / 1000;
    e.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
    e[..keep].iter().sum::<f32>() / keep as f32
}

/// Mean over all pixels and channels of what `f` makes of a pixel.
fn mean(n: usize, f: impl Fn(usize) -> f32) -> f64 {
    (0..n).map(|i| f(i) as f64).sum::<f64>() / (3 * n) as f64
}

/// Peak signal-to-noise ratio of a developed picture.
pub fn psnr(a: &[V3], [s, t]: Truth) -> f32 {
    let mse = mean(a.len(), |i| (a[i] - s[i]).dot(a[i] - t[i]));
    (-10.0 * mse.max(1e-9).log10()) as f32
}

/// Visible flicker: how much a developed picture changes from one frame to the
/// next beyond what the truth does, as root of the mean square, of 255.
pub fn flicker(a: [&[V3]; 2], truth: [Truth; 2]) -> f32 {
    let [then, now] = a;
    let more = |i: usize, half: usize| (now[i] - then[i]) - (truth[1][half][i] - truth[0][half][i]);
    (mean(then.len(), |i| more(i, 0).dot(more(i, 1))).max(0.0).sqrt() * 255.0) as f32
}

/// Standard deviations, in pixels of a film on a screen, over which light
/// blends: for the eye of somebody in front of it, and for patches that show
/// when they are off as a whole.
pub const EYE: f32 = 2.0;
pub const PATCH: f32 = 6.0;

/// Light of a picture `w` pixels wide that has blended over `size` pixels:
/// grain finer than that is gone, blotches stay. Light beyond `white` looks the
/// same as that. Blended after it has been developed, a reference with some
/// noise left would be too dark.
pub fn blended(px: &[V3], w: usize, size: f32, white: f32) -> Vec<V3> {
    let shown: Vec<V3> = px.iter().map(|p| *p * (white / p.max_comp().max(white))).collect();
    let k = Kernel::new(size);
    both_ways(&shown, w, |v, x, n| k.gather(v, x, n))
}

/// The light of every pixel shared out among those around it, `size` pixels
/// far. None is lost at the border.
pub fn shared_out(px: &[V3], w: usize, size: f32) -> Vec<V3> {
    let k = Kernel::new(size);
    both_ways(px, w, |v, x, n| k.share(v, x, n))
}

/// Do something with every row and then with every column: it gets the values
/// of a line by their number, which one is asked for, and how many there are.
fn both_ways(px: &[V3], w: usize, f: impl Fn(&dyn Fn(usize) -> V3, usize, usize) -> V3) -> Vec<V3> {
    let n = px.len();
    let across: Vec<V3> = (0..n).map(|i| f(&|x| px[i / w * w + x], i % w, w)).collect();
    (0..n).map(|i| f(&|y| across[y * w + i % w], i / w, n / w)).collect()
}

/// Weights of a bell curve, from as far to the left as to the right.
struct Kernel(Vec<f32>);

impl Kernel {
    fn new(size: f32) -> Kernel {
        let reach = (size * 2.5) as i32;
        Kernel((-reach..=reach).map(|d| (-(d * d) as f32 / (2.0 * size * size)).exp()).collect())
    }

    /// Places around `x` with their weights, also beyond both ends.
    fn around(&self, x: usize) -> impl Iterator<Item = (isize, f32)> + '_ {
        let first = x as isize - (self.0.len() / 2) as isize;
        self.0.iter().enumerate().map(move |(i, k)| (first + i as isize, *k))
    }

    /// Mean of the `n` values around `x`. Beyond the ends all are like the last.
    fn gather(&self, v: &dyn Fn(usize) -> V3, x: usize, n: usize) -> V3 {
        let sum = self.around(x).fold(V3::ZERO, |s, (at, k)| s + v(at.clamp(0, n as isize - 1) as usize) * k);
        sum / self.0.iter().sum::<f32>()
    }

    /// What `x` gets if each of the `n` values is shared out among those
    /// around it.
    fn share(&self, v: &dyn Fn(usize) -> V3, x: usize, n: usize) -> V3 {
        let inside = |at: &(isize, f32)| (0..n as isize).contains(&at.0);
        let all = |x: usize| self.around(x).filter(inside).map(|(_, k)| k).sum::<f32>();
        self.around(x).filter(inside).fold(V3::ZERO, |s, (at, k)| s + v(at as usize) * (k / all(at as usize)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// Grain and blotches of the same strength are the same to a sum of
    /// squares, but not to an eye.
    #[test]
    fn eyes_see_blotches_not_grain() {
        let (w, h) = (96, 64);
        let picture = |size: usize| -> Vec<V3> {
            let of = |i: usize| Rng::new((i % w / size + i / w / size * w) as u32).f() * 0.4 + 0.8;
            (0..w * h).map(|i| V3::splat(of(i))).collect()
        };
        let flat = vec![V3::ONE; w * h];
        let off = |px: &[V3]| psnr(px, [&flat, &flat]);
        let (grain, blotches) = (picture(1), picture(12));
        assert!((off(&grain) - off(&blotches)).abs() < 1.0);
        let seen = |px: &[V3]| off(&blended(px, w, EYE, 8.0));
        assert!(seen(&grain) > seen(&blotches) + 10.0, "{} {}", seen(&grain), seen(&blotches));
    }

    /// Light that few of many paths bring is as bright as the same light from
    /// all of them, and a spark is no brighter than white.
    #[test]
    fn rare_light_is_not_darker() {
        let (w, h) = (96, 64);
        let some = |every: usize, light: f32| (0..w * h).map(|i| V3::splat(if (i % w + 3 * (i / w)) % every == 0 { light } else { 0.0 })).collect::<Vec<_>>();
        for (px, light) in [(some(5, 5.0), 1.0), (some(5, 1e6), 1.6)] {
            let out = blended(&px, w, PATCH, 8.0);
            let mid = out[h / 2 * w + w / 2].x;
            assert!((mid / light - 1.0).abs() < 0.01, "{mid}");
        }
    }

    /// Two references that are far grainier than the picture still tell how
    /// far off it is, and how much it flickers.
    #[test]
    fn grain_of_the_truth_does_not_count() {
        let n = 200_000;
        let grainy = |seed: u32, level: f32| -> Vec<V3> {
            let mut rng = Rng::new(seed);
            (0..n).map(|_| V3::splat(level) + (v(&mut rng) - V3::splat(0.5)) * 0.1).collect()
        };
        fn v(rng: &mut Rng) -> V3 {
            V3::new(rng.f(), rng.f(), rng.f())
        }
        let truth = [[grainy(1, 0.5), grainy(2, 0.5)], [grainy(3, 0.6), grainy(4, 0.6)]];
        let truth = [[&truth[0][0][..], &truth[0][1]], [&truth[1][0][..], &truth[1][1]]];
        // Off by .01 in the first frame and by .02 the other way in the next.
        let (then, now) = (vec![V3::splat(0.51); n], vec![V3::splat(0.58); n]);
        assert!((psnr(&then, truth[0]) - 40.0).abs() < 0.5, "{}", psnr(&then, truth[0]));
        assert!((rel_mse(&then, truth[0]) / 4e-4 - 1.0).abs() < 0.1, "{}", rel_mse(&then, truth[0]));
        let shakes = flicker([&then, &now], truth);
        assert!((shakes - 0.03 * 255.0).abs() < 0.2, "{shakes}");
        // Less than a code is not nothing.
        let (flat, near) = (vec![V3::splat(0.5); n], vec![V3::splat(0.5 + 0.3 / 255.0); n]);
        assert!((psnr(&near, [&flat, &flat]) - 58.6).abs() < 0.1);
    }

    /// Wherever a light is, all of it is still there once it is shared out.
    #[test]
    fn shared_light_stays_in_the_picture() {
        let (w, h) = (96, 64);
        for (x, y) in [(0, 0), (0, 30), (1, 63), (4, 9), (48, 32)] {
            let mut px = vec![V3::ZERO; w * h];
            px[y * w + x] = V3::ONE;
            let sum: f32 = shared_out(&px, w, PATCH).iter().map(|p| p.x).sum();
            assert!((sum - 1.0).abs() < 1e-3, "{x} {y}: {sum}");
        }
    }
}
