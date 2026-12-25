//! From finished paths to pixels: means, variances and guides.

use super::Paths;
use crate::frame::{Frame, Part, PARTS};
use em_base::V3;

/// Running sums over the samples of a tile.
pub struct Record {
    /// Sums where the finished frame holds means, second moments where it
    /// holds variances.
    sum: Frame,
    /// What the samples of a pixel count for together, by `Part`.
    weight: [Vec<f32>; PARTS],
    work: Vec<f32>,
}

/// What the samples of a pixel say about it so far.
#[derive(Clone, Copy, Default)]
pub struct Probe {
    /// Mean luminance.
    pub light: f32,
    /// Variance of one sample, summed over channels.
    pub var: f32,
    /// Mean work of a sample.
    pub work: f32,
}

impl Record {
    pub fn new(w: usize, h: usize) -> Record {
        let n = w * h;
        Record { sum: Frame::new(w, h), weight: [vec![0.0; n], vec![0.0; n], vec![0.0; n]], work: vec![0.0; n] }
    }

    /// Add a batch of finished paths.
    pub(super) fn add(&mut self, p: &Paths) {
        let f = &mut self.sum;
        for i in 0..p.o.len() {
            let px = p.pixel[i] as usize;
            self.work[px] += p.work[i];
            for part in Part::ALL {
                let k = part as usize;
                let (l, c) = (&mut f.light[k], p.light[k][i]);
                l.count[px] += 1;
                self.weight[k][px] += p.weight[i];
                l.under[px] += match part {
                    Part::Air => V3::ZERO,
                    Part::Body => p.body[i],
                    Part::Gloss => p.gloss[i],
                };
                if c.is_finite() {
                    l.mean[px] += c;
                    l.var[px] += c * c;
                    keep_brightest(&mut l.peak, px, c);
                }
            }
            let g = &mut f.guides;
            let depth = p.depth[i].max(1e-3).log2();
            g.body[px] += p.body[i];
            g.gloss[px] += p.gloss[i];
            g.normal[px] += p.normal[i];
            g.depth[px] += depth;
            for (v, sq) in g.var.iter_mut().zip([p.body[i].len2(), p.gloss[i].len2(), p.normal[i].len2(), depth * depth]) {
                v[px] += sq;
            }
            if p.index[i] == 0 {
                f.pos[px] = p.pos[i];
                f.item[px] = p.item[i];
            }
        }
    }

    /// Add later samples of the same tile.
    pub fn extend(&mut self, more: &Record) {
        let (f, m) = (&mut self.sum, &more.sum);
        for px in 0..self.work.len() {
            for (l, m) in f.light.iter_mut().zip(&m.light) {
                l.count[px] += m.count[px];
                l.mean[px] += m.mean[px];
                l.var[px] += m.var[px];
                l.under[px] += m.under[px];
                m.peak.iter().for_each(|p| keep_brightest(&mut l.peak, px, p[px]));
            }
            for (w, m) in self.weight.iter_mut().zip(&more.weight) {
                w[px] += m[px];
            }
            let (g, m) = (&mut f.guides, &m.guides);
            g.body[px] += m.body[px];
            g.gloss[px] += m.gloss[px];
            g.normal[px] += m.normal[px];
            g.depth[px] += m.depth[px];
            for (v, m) in g.var.iter_mut().zip(&m.var) {
                v[px] += m[px];
            }
        }
    }

    pub fn probes(&self) -> Vec<Probe> {
        (0..self.work.len()).map(|px| self.probe(px)).collect()
    }

    fn probe(&self, px: usize) -> Probe {
        let (mut mean, mut var) = (V3::ZERO, V3::ZERO);
        for (l, weight) in self.sum.light.iter().zip(&self.weight) {
            let n = l.count[px] as f32;
            let k = n / weight[px];
            let m = l.mean[px] * (k / n);
            mean += m;
            var += (l.var[px] * (k * k / n) - m * m).max(V3::ZERO) * (n / (n - 1.0).max(1.0));
        }
        let paths = self.sum.light[Part::Body as usize].count[px] as f32;
        Probe { light: mean.luma(), var: var.x + var.y + var.z, work: self.work[px] / paths }
    }

    pub fn finish(mut self) -> Frame {
        // Unbiased variance of a mean of `n`; one sample says nothing.
        let var = |sq: f32, mean2: f32, n: f32| (sq / n - mean2).max(0.0) / (n - 1.0).max(1.0);
        let f = &mut self.sum;
        // Weights even out the pixel, so that an even field comes out without
        // noise. The darkening by the barrel, lost here, is part of
        // development.
        for (l, weight) in f.light.iter_mut().zip(&self.weight) {
            for (px, weight) in weight.iter().enumerate() {
                let n = l.count[px] as f32;
                let share = 1.0 / weight;
                for v in [&mut l.mean, &mut l.under].into_iter().chain(&mut l.peak) {
                    v[px] *= share;
                }
                let (sq, m) = (l.var[px] * (n * share).powi(2), l.mean[px]);
                l.var[px] = V3::new(var(sq.x, m.x * m.x, n), var(sq.y, m.y * m.y, n), var(sq.z, m.z * m.z, n));
            }
        }
        let (g, all) = (&mut f.guides, Part::Air as usize);
        for (px, weight) in self.weight[all].iter().enumerate() {
            let n = f.light[all].count[px] as f32;
            let (share, k2) = (1.0 / weight, (n / weight).powi(2));
            g.body[px] *= share;
            g.gloss[px] *= share;
            g.normal[px] *= 1.0 / n;
            g.depth[px] /= n;
            g.var[0][px] *= k2;
            g.var[1][px] *= k2;
            let mean2 = [g.body[px].len2(), g.gloss[px].len2(), g.normal[px].len2(), g.depth[px] * g.depth[px]];
            for (v, m) in g.var.iter_mut().zip(mean2) {
                v[px] = var(v[px], m, n);
            }
        }
        self.sum
    }
}

/// `peak` holds the two brightest samples of every pixel.
fn keep_brightest(peak: &mut [Vec<V3>; 2], px: usize, mut c: V3) {
    for p in peak {
        if c.luma() > p[px].luma() {
            std::mem::swap(&mut c, &mut p[px]);
        }
    }
}
