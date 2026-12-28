//! Pictures compared: how far one is from the truth, and whether two show the
//! same scene.

use std::path::Path;
use std::process::Command;

/// Width to which pictures are brought down before they are compared by what
/// they show, so that neither noise nor fine patterns count.
const SMALL: usize = 96;

/// Values from 0 to 1, three to a pixel.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f64>,
}

/// How far two pictures show the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agreement {
    /// Correlation of brightness, and of how it changes from place to place.
    pub light: f64,
    pub outlines: f64,
    /// Mean brightness of the first by that of the second.
    pub level: f64,
}

impl Agreement {
    /// The gate that a pair of scenes has to pass, and a preview beside its
    /// tool's own final picture.
    pub fn holds(&self) -> bool {
        self.light >= 0.85 && self.outlines >= 0.60 && (0.80..=1.25).contains(&self.level)
    }
}

impl Picture {
    pub fn read(path: &Path, w: usize, h: usize) -> Result<Picture, String> {
        let done = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-i"])
            .arg(path)
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
        if !done.status.success() || done.stdout.len() != w * h * 3 {
            return Err(format!("{}: no picture of {w}x{h}: {}", path.display(), String::from_utf8_lossy(&done.stderr)));
        }
        Ok(Picture { w, h, v: done.stdout.iter().map(|b| *b as f64 / 255.0).collect() })
    }

    /// How near it is to the truth, in dB. That comes in two halves which share
    /// no chance, so that what is left of noise in them counts for nothing.
    pub fn near(&self, truth: &[Picture; 2]) -> f64 {
        let off = |((a, s), t): ((&f64, &f64), &f64)| (a - s) * (a - t);
        let sum: f64 = self.v.iter().zip(&truth[0].v).zip(&truth[1].v).map(off).sum();
        decibels(sum / self.v.len() as f64)
    }

    /// The same between two pictures as they are.
    pub fn apart(&self, other: &Picture) -> f64 {
        decibels(self.v.iter().zip(&other.v).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / self.v.len() as f64)
    }

    pub fn agrees(&self, other: &Picture) -> Agreement {
        let (a, b) = (self.small(), other.small());
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        Agreement { light: correlation(&a, &b), outlines: correlation(&changes(&a), &changes(&b)), level: mean(&a) / mean(&b).max(1e-9) }
    }

    /// Brightness, brought down to a small size by means over what falls into a
    /// pixel there.
    fn small(&self) -> Vec<f64> {
        let (w, h) = (SMALL, SMALL * self.h / self.w);
        let mut sums = vec![(0.0, 0.0); w * h];
        for (i, c) in self.v.chunks_exact(3).enumerate() {
            let (x, y) = (i % self.w * w / self.w, i / self.w * h / self.h);
            let s = &mut sums[y * w + x];
            *s = (s.0 + 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2], s.1 + 1.0);
        }
        sums.iter().map(|(sum, n)| sum / f64::max(*n, 1.0)).collect()
    }
}

fn decibels(square: f64) -> f64 {
    -10.0 * square.max(1e-9).log10()
}

/// How steeply a small picture changes.
fn changes(v: &[f64]) -> Vec<f64> {
    let inner = |i: &usize| i % SMALL + 1 < SMALL && i + SMALL < v.len();
    (0..v.len()).filter(inner).map(|i| (v[i + 1] - v[i]).hypot(v[i + SMALL] - v[i])).collect()
}

fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (a - ma, b - mb);
        (ab, aa, bb) = (ab + a * b, aa + a * a, bb + b * b);
    }
    if aa * bb > 0.0 { ab / (aa * bb).sqrt() } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;

    /// A bright board before a dark wall, `shift` pixels from the left.
    fn board(shift: usize, noise: f64, seed: u32) -> Picture {
        let (w, h, mut rng) = (192, 108, Rng::new(seed));
        let at = |i: usize| if (shift..shift + 60).contains(&(i % w)) && i / w > 30 { 0.7 } else { 0.2 };
        let v = (0..w * h).flat_map(|i| [at(i); 3]).map(|v| v + noise * rng.gauss() as f64).collect();
        Picture { w, h, v }
    }

    #[test]
    fn noise_in_the_truth_does_not_count() {
        let truth = [board(40, 0.05, 1), board(40, 0.05, 2)];
        // Off by .02 everywhere: 34 dB, though either half is noisier than that.
        let near = board(40, 0.02, 3).near(&truth);
        assert!((near - 33.98).abs() < 0.7, "{near}");
        assert!(board(40, 0.02, 3).apart(&truth[0]) < 26.0);
    }

    #[test]
    fn the_same_scene_is_known_by_what_it_shows() {
        let first = board(40, 0.0, 1);
        let same = board(40, 0.1, 2).agrees(&first);
        assert!(same.holds(), "{same:?}");
        let moved = board(90, 0.0, 1).agrees(&first);
        assert!(!moved.holds(), "{moved:?}");
        let mut dark = board(40, 0.0, 1);
        dark.v.iter_mut().for_each(|v| *v *= 0.5);
        let dark = dark.agrees(&first);
        assert!(dark.light > 0.99 && (dark.level - 0.5).abs() < 0.01 && !dark.holds(), "{dark:?}");
    }
}
