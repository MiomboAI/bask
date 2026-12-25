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

/// Standard deviation, in pixels of a film on a screen, of what an eye in front
/// of it sees as one.
const EYE: f32 = 2.0;

/// An 8-bit picture `w` pixels wide as an eye sees it: grain finer than that
/// blends together, blotches stay.
pub fn by_eye(a: &[u8], w: usize) -> Vec<f32> {
    let reach = (EYE * 2.5) as isize;
    let kernel: Vec<f32> = (-reach..=reach).map(|d| (-(d * d) as f32 / (2.0 * EYE * EYE)).exp()).collect();
    let h = a.len() / (3 * w);
    // Mean of what lies `step` values apart on the line of `n` pixels.
    let blur = |v: &[f32], at: usize, x: usize, n: usize, step: usize| {
        let near = |d: isize| (x as isize + d).clamp(0, n as isize - 1) - x as isize;
        let sum = |(d, k): (isize, &f32)| k * v[(at as isize + near(d) * step as isize) as usize];
        (-reach..).zip(&kernel).map(sum).sum::<f32>() / kernel.iter().sum::<f32>()
    };
    let across = |v: &[f32]| (0..v.len()).map(|i| blur(v, i, i / 3 % w, w, 3)).collect::<Vec<_>>();
    let down = |v: &[f32]| (0..v.len()).map(|i| blur(v, i, i / 3 / w, h, 3 * w)).collect::<Vec<_>>();
    down(&across(&a.iter().map(|v| *v as f32).collect::<Vec<_>>()))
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
        let picture = |size: usize| -> Vec<u8> {
            let of = |i: usize| Rng::new((i / 3 % w / size + i / 3 / w / size * w) as u32).f() * 40.0 + 100.0;
            (0..3 * w * h).map(|i| of(i) as u8).collect()
        };
        let flat = vec![120u8; 3 * w * h];
        let (grain, blotches) = (picture(1), picture(12));
        assert!((psnr(&grain, &flat) - psnr(&blotches, &flat)).abs() < 1.0);
        let seen = |a: &[u8]| psnr(&by_eye(a, w), &by_eye(&flat, w));
        assert!(seen(&grain) > seen(&blotches) + 10.0, "{} {}", seen(&grain), seen(&blotches));
    }
}
