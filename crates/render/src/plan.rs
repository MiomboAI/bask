//! How many paths each pixel of a picture gets.
//!
//! Rendering goes in two rounds. In the first every pixel gets the same few
//! paths. How much they disagree, relative to the brightness of the place,
//! and how much work they are tells how to spread the others: the least error
//! is left when their number follows the root of variance over work.

use crate::path::Probe;

/// Most samples a pixel gets, in first rounds.
const MOST: f32 = 32.0;
/// Pixels to each side whose spread is taken together: a few samples of one
/// pixel say little.
const REACH: usize = 2;
/// Largest variance relative to the brightness squared that counts. Beyond it
/// are rare bright samples, which more of them would hardly even out.
const WILD: f32 = 16.0;
/// Darkness, as a share of the mean brightness, in which noise stops to show.
const DARK: f32 = 0.05;

pub struct Plan {
    w: usize,
    /// Total number of samples by pixel.
    total: Vec<u32>,
}

/// Samples per pixel in the first round, for an average of `spp`.
pub fn first_round(spp: u32) -> u32 {
    if spp < 4 {
        return spp;
    }
    1 << (spp / 2).ilog2()
}

/// `few` times a small whole number close to `ask / few`. The sampling
/// sequence is most even in blocks of that size.
fn round(ask: f32, few: u32) -> u32 {
    let k = (ask / few as f32).clamp(1.0, MOST);
    let step = 2f32.powf(k.log2().floor() - 1.0).max(1.0);
    (k / step).round() as u32 * step as u32 * few
}

impl Plan {
    /// Spread the work of `spp` samples per pixel over a picture `w` wide,
    /// after a first round of `few`.
    pub fn new(w: usize, few: u32, spp: u32, probes: &[Probe]) -> Plan {
        let mean = probes.iter().map(|p| p.light).sum::<f32>() / probes.len() as f32;
        let dark = (mean * DARK).powi(2).max(1e-30);
        let noise = blur(probes.iter().map(|p| (p.var / (p.light * p.light + dark)).min(WILD)), w);
        let work = blur(probes.iter().map(|p| p.work), w);
        let need: Vec<f32> = noise.iter().zip(&work).map(|(n, w)| (n / w).sqrt()).collect();
        // Find the scale at which the wishes add up to what there is.
        let budget = work.iter().map(|&w| w as f64).sum::<f64>() * spp as f64;
        let (mut lo, mut hi) = (1e-6f32, 1e6f32);
        for _ in 0..32 {
            let mid = (lo * hi).sqrt();
            let sum: f64 = need.iter().zip(&work).map(|(&n, &w)| round(n * mid, few) as f64 * w as f64).sum();
            if sum <= budget {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Plan { w, total: need.iter().map(|&n| round(n * lo, few)).collect() }
    }

    pub fn total(&self, x: usize, y: usize) -> u32 {
        self.total[y * self.w + x]
    }
}

/// Mean over a square of `REACH` pixels to each side.
fn blur(a: impl ExactSizeIterator<Item = f32>, w: usize) -> Vec<f32> {
    let n = a.len();
    let h = n / w;
    // Running sums from the corner, in double precision.
    let mut sum = vec![0.0f64; (w + 1) * (h + 1)];
    let mut row = 0.0;
    for (i, v) in a.enumerate() {
        let (x, y) = (i % w, i / w);
        row = if x == 0 { 0.0 } else { row } + v as f64;
        sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row;
    }
    let mean = |i: usize| {
        let (x, y) = (i % w, i / w);
        let (x0, x1) = (x.saturating_sub(REACH), (x + REACH + 1).min(w));
        let (y0, y1) = (y.saturating_sub(REACH), (y + REACH + 1).min(h));
        let at = |x: usize, y: usize| sum[y * (w + 1) + x];
        ((at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)) / ((x1 - x0) * (y1 - y0)) as f64) as f32
    };
    (0..n).map(mean).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noisy places get more, everything together gets what was asked for.
    #[test]
    fn samples_go_where_the_noise_is() {
        let (w, h) = (64, 32);
        let probe = |i: usize| Probe { light: 1.0, var: if i % w < 16 { 1.0 } else { 0.01 }, work: 5.0 };
        let p = Plan::new(w, 4, 16, &(0..w * h).map(probe).collect::<Vec<_>>());
        let sum: u32 = p.total.iter().sum();
        assert!(sum <= (16 * w * h) as u32 && sum > (12 * w * h) as u32, "{sum}");
        assert!(p.total(4, 10) >= 32 && p.total(50, 10) <= 12, "{} {}", p.total(4, 10), p.total(50, 10));
        assert_eq!([1, 2, 4, 6, 16, 24, 64].map(first_round), [1, 2, 2, 2, 8, 8, 32]);
        assert_eq!([0.0, 13.0, 27.0, 39.0, 53.0, 1e9].map(|v| round(v, 8)), [8, 16, 24, 32, 48, 256]);
    }
}
