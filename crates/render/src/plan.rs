//! How many paths each pixel of a picture gets.
//!
//! Rendering goes in two rounds. In the first every pixel gets the same few
//! paths. How much they disagree, relative to the brightness of the place,
//! and how much work they are tells how to spread the others: the least error
//! is left when their number follows the root of variance over work.
//!
//! Only what the pixels around it have found decides about a pixel. If it had
//! a say itself, one that has met a rare glint would get more paths that water
//! it down, one that has missed it would not get another chance, and glints
//! would come out too dark.

use crate::path::Probe;
use em_base::par;

/// Most samples a pixel gets, in first rounds.
const MOST: f32 = 32.0;
/// Pixels to each side that decide about the one in the middle.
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
    if spp < 3 {
        return spp;
    }
    1 << (spp / 2).ilog2().max(1)
}

/// `few` times a small whole number close to `ask / few`. The sampling
/// sequence is most even in blocks of that size.
fn round(ask: f32, few: u32) -> u32 {
    let k = (ask / few as f32).clamp(1.0, MOST);
    let step = 2f32.powf(k.log2().floor() - 1.0).max(1.0);
    (k / step).round() as u32 * step as u32 * few
}

/// Wishes are sorted into bins, so that adding them up is a small matter.
const BINS: usize = 2048;
/// Bins to a doubling: wishes that agree to one part in 90 count as the same.
const STEPS: f32 = 64.0;
/// Wishes below 2^-24 are as good as none.
const LEAST: f32 = -24.0;

fn bin(wish: f32) -> u16 {
    (((wish.log2().max(LEAST) - LEAST) * STEPS) as usize).min(BINS - 1) as u16
}

/// Samples for each bin when all wishes are scaled alike.
fn grant(scale: f32, few: u32) -> [u32; BINS] {
    std::array::from_fn(|k| round(2f32.powf((k as f32 + 0.5) / STEPS + LEAST) * scale, few))
}

impl Plan {
    /// Spread the work of `spp` samples per pixel over a picture `w` wide,
    /// after a first round of `few`.
    pub fn new(w: usize, few: u32, spp: u32, probes: &[Probe]) -> Plan {
        let mean = probes.iter().map(|p| p.light).sum::<f32>() / probes.len() as f32;
        let dark = (mean * DARK).powi(2).max(1e-30);
        let noise = around(w, probes, |p| (p.var / (p.light * p.light + dark)).min(WILD));
        let work = around(w, probes, |p| p.work);
        let bins = rows(w, probes.len(), |y, x| bin((noise[y * w + x] / work[y * w + x]).sqrt()));
        let mut sums = [0.0f64; BINS];
        bins.iter().zip(probes).for_each(|(k, p)| sums[*k as usize] += p.work as f64);
        // Find the scale at which the wishes add up to what there is.
        let budget = sums.iter().sum::<f64>() * spp as f64;
        let (mut lo, mut hi) = (1e-6f32, 1e6f32);
        for _ in 0..32 {
            let mid = (lo * hi).sqrt();
            let used: f64 = grant(mid, few).iter().zip(&sums).map(|(n, w)| *n as f64 * w).sum();
            if used <= budget {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let grant = grant(lo, few);
        Plan { w, total: rows(w, bins.len(), |y, x| grant[bins[y * w + x] as usize]) }
    }

    pub fn total(&self, x: usize, y: usize) -> u32 {
        self.total[y * self.w + x]
    }
}

/// `f(y, x)` for a picture of `n` pixels.
fn rows<T: Default + Copy + Send>(w: usize, n: usize, f: impl Fn(usize, usize) -> T + Sync) -> Vec<T> {
    let mut out = vec![T::default(); n];
    par::chunks_mut(&mut out, w, |y, row| row.iter_mut().enumerate().for_each(|(x, v)| *v = f(y, x)));
    out
}

/// Mean of `f` over the pixels up to `REACH` to each side, but for the one in
/// the middle.
fn around(w: usize, probes: &[Probe], f: impl Fn(&Probe) -> f32 + Sync) -> Vec<f32> {
    let near = |i: usize, n: usize| i.saturating_sub(REACH)..(i + REACH + 1).min(n);
    let (n, h) = (probes.len(), probes.len() / w);
    let own = rows(w, n, |y, x| f(&probes[y * w + x]));
    let across = rows(w, n, |y, x| near(x, w).map(|x| own[y * w + x]).sum::<f32>());
    rows(w, n, |y, x| {
        let all = near(y, h).map(|y| across[y * w + x]).sum::<f32>();
        let others = near(x, w).len() * near(y, h).len() - 1;
        (all - own[y * w + x]).max(0.0) / others.max(1) as f32
    })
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
        assert_eq!([1, 2, 3, 4, 6, 16, 24, 64].map(first_round), [1, 2, 2, 2, 2, 8, 8, 32]);
        assert_eq!([0.0, 13.0, 27.0, 39.0, 53.0, 1e9].map(|v| round(v, 8)), [8, 16, 24, 32, 48, 256]);
    }

    /// A pixel that has met a glint gets as many as one that has not.
    #[test]
    fn nobody_judges_himself() {
        let (w, h, at, far) = (64, 32, 8 * 64 + 9, 20 * 64 + 40);
        let mut probes = vec![Probe { light: 1.0, var: 0.01, work: 5.0 }; w * h];
        probes[at] = Probe { light: 9.0, var: 700.0, work: 5.0 };
        let total = Plan::new(w, 8, 16, &probes).total;
        assert_eq!(total[at], total[far]);
        assert!(total[at + 1] > total[far], "{} {}", total[at + 1], total[far]);
    }
}
