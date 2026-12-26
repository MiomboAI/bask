//! How far a picture is from a reference, and how much a sequence flickers.

use em_base::V3;

/// Relative mean squared error on linear light, robust against single
/// outliers (the largest 0.1% of pixels are ignored).
pub fn rel_mse(a: &[V3], reference: &[V3]) -> f32 {
    let mean = reference.iter().map(|p| p.luma()).sum::<f32>() / reference.len() as f32;
    let eps = (mean * 0.05).powi(2).max(1e-12);
    let mut e: Vec<f32> = a
        .iter()
        .zip(reference)
        .map(|(a, r)| {
            let d = *a - *r;
            d.dot(d) / 3.0 / (r.luma().powi(2) + eps)
        })
        .collect();
    let keep = e.len() - e.len() / 1000;
    e.sort_by(f32::total_cmp);
    e[..keep].iter().sum::<f32>() / keep as f32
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
    let reach = (size * 2.5) as isize;
    let kernel: Vec<f32> = (-reach..=reach).map(|d| (-(d * d) as f32 / (2.0 * size * size)).exp()).collect();
    let all: f32 = kernel.iter().sum();
    let h = px.len() / w;
    // Mean of what lies `step` values apart on the line of `n` pixels.
    let blur = |v: &[V3], at: usize, x: usize, n: usize, step: usize| {
        let near = |d: isize| (x as isize + d).clamp(0, n as isize - 1) - x as isize;
        let sum = |s: V3, (d, k): (isize, &f32)| s + v[(at as isize + near(d) * step as isize) as usize] * *k;
        (-reach..).zip(&kernel).fold(V3::ZERO, sum) / all
    };
    let shown: Vec<V3> = px.iter().map(|p| *p * (white / p.max_comp().max(white))).collect();
    let across: Vec<V3> = (0..px.len()).map(|i| blur(&shown, i, i % w, w, 1)).collect();
    (0..px.len()).map(|i| blur(&across, i, i / w, h, w)).collect()
}

/// Peak signal-to-noise ratio of two pictures in 8-bit codes.
pub fn psnr<T: Copy + Into<f64>>(a: &[T], b: &[T]) -> f32 {
    let s: f64 = a.iter().zip(b).map(|(a, b)| ((*a).into() - (*b).into()).powi(2)).sum();
    let mse = (s / a.len() as f64).max(1e-9);
    (10.0 * (255.0f64 * 255.0 / mse).log10()) as f32
}

/// Mean absolute difference in codes that `a` adds between two frames beyond
/// what the reference pair shows: visible flicker.
pub fn flicker<T: Copy + Into<f64>>(a: [&[T]; 2], reference: [&[T]; 2]) -> f32 {
    let n = a[0].len();
    let s: f64 = (0..n)
        .map(|i| {
            let change = |v: [&[T]; 2]| v[1][i].into() - v[0][i].into();
            let (d, r) = (change(a), change(reference));
            (d - r).abs()
        })
        .sum();
    (s / n as f64) as f32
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
        let codes = |px: &[V3]| px.iter().map(|p| p.x * 100.0).collect::<Vec<f32>>();
        let off = |px: &[V3]| psnr(&codes(px), &codes(&flat));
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
}
