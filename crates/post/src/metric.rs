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

/// Peak signal-to-noise ratio of two 8-bit pictures.
pub fn psnr(a: &[u8], b: &[u8]) -> f32 {
    let s: f64 = a.iter().zip(b).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum();
    let mse = (s / a.len() as f64).max(1e-9);
    (10.0 * (255.0f64 * 255.0 / mse).log10()) as f32
}

/// Mean absolute difference in codes that `a` adds between two frames beyond
/// what the reference pair shows: visible flicker.
pub fn flicker(a: [&[u8]; 2], reference: [&[u8]; 2]) -> f32 {
    let n = a[0].len();
    let s: f64 = (0..n)
        .map(|i| {
            let d = a[1][i] as f64 - a[0][i] as f64;
            let r = reference[1][i] as f64 - reference[0][i] as f64;
            (d - r).abs()
        })
        .sum();
    (s / n as f64) as f32
}
