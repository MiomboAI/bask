//! From finished paths to pixels: means of both halves, variances and guides.

use super::Paths;
use crate::frame::{Frame, PARTS};
use em_base::V3;

/// Running sums over the samples of a tile.
pub struct Record {
    /// Sums where the finished frame holds means, second moments where it
    /// holds variances.
    sum: Frame,
    /// What the samples in each half of a pixel count for together.
    weight: [Vec<f32>; 2],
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
        Record { sum: Frame::new(w, h), weight: [vec![0.0; n], vec![0.0; n]], work: vec![0.0; n] }
    }

    /// Add a batch of finished paths.
    pub(super) fn add(&mut self, p: &Paths) {
        let f = &mut self.sum;
        for i in 0..p.o.len() {
            let (px, half) = (p.pixel[i] as usize, p.late[i] as usize);
            f.count[half][px] += 1;
            self.weight[half][px] += p.weight[i];
            self.work[px] += p.work[i];
            for k in 0..PARTS {
                let c = p.light[k][i];
                if !c.is_finite() {
                    continue;
                }
                let l = &mut f.light[k];
                l.half[half][px] += c;
                l.var[px] += c * c;
                if c.luma() > l.peak[half][px].luma() {
                    l.peak[half][px] = c;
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

    /// Add later samples of the same tile. The sampling sequence is even in
    /// each half of its length, so where samples came in, all there were
    /// before belong to the first half.
    pub fn extend(&mut self, more: &Record) {
        let (f, m) = (&mut self.sum, &more.sum);
        for px in (0..m.count[0].len()).filter(|&px| m.count[1][px] > 0) {
            for (l, m) in f.light.iter_mut().zip(&m.light) {
                let sum = l.half[1][px] + m.half[0][px];
                l.half[0][px] += sum;
                l.half[1][px] = m.half[1][px];
                for peak in [l.peak[1][px], m.peak[0][px]] {
                    if peak.luma() > l.peak[0][px].luma() {
                        l.peak[0][px] = peak;
                    }
                }
                l.peak[1][px] = m.peak[1][px];
                l.var[px] += m.var[px];
            }
            f.count[0][px] += f.count[1][px] + m.count[0][px];
            f.count[1][px] = m.count[1][px];
            self.weight[0][px] += self.weight[1][px] + more.weight[0][px];
            self.weight[1][px] = more.weight[1][px];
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
        let n = (self.sum.count[0][px] + self.sum.count[1][px]) as f32;
        let k = n / (self.weight[0][px] + self.weight[1][px]);
        let (mut mean, mut var) = (V3::ZERO, V3::ZERO);
        for l in &self.sum.light {
            let m = (l.half[0][px] + l.half[1][px]) * (k / n);
            mean += m;
            var += (l.var[px] * (k * k / n) - m * m).max(V3::ZERO);
        }
        Probe { light: mean.luma(), var: (var.x + var.y + var.z) * n / (n - 1.0).max(1.0), work: self.work[px] / n }
    }

    pub fn finish(mut self) -> Frame {
        let f = &mut self.sum;
        for px in 0..f.count[0].len() {
            let count = [f.count[0][px], f.count[1][px]];
            let n = (count[0] + count[1]) as f32;
            // Unbiased variance of a mean of `n`; one sample says nothing.
            let var = |sq: f32, mean2: f32| (sq / n - mean2).max(0.0) / (n - 1.0).max(1.0);
            // Weights even out the pixel, so that an even field comes out
            // without noise. The darkening by the barrel, lost here, is part
            // of development.
            let k = n / (self.weight[0][px] + self.weight[1][px]);
            for l in &mut f.light {
                let (sq, m) = (l.var[px] * (k * k), (l.half[0][px] + l.half[1][px]) * (k / n));
                l.var[px] = V3::new(var(sq.x, m.x * m.x), var(sq.y, m.y * m.y), var(sq.z, m.z * m.z));
                for h in (0..2).filter(|&h| count[h] > 0) {
                    let k = 1.0 / self.weight[h][px];
                    l.half[h][px] *= k;
                    l.peak[h][px] *= k;
                }
                if count[0] == 0 {
                    (l.half[0][px], l.peak[0][px]) = (l.half[1][px], l.peak[1][px]);
                }
            }
            let g = &mut f.guides;
            g.body[px] *= k / n;
            g.gloss[px] *= k / n;
            g.normal[px] *= 1.0 / n;
            g.depth[px] /= n;
            g.var[0][px] *= k * k;
            g.var[1][px] *= k * k;
            let mean2 = [g.body[px].len2(), g.gloss[px].len2(), g.normal[px].len2(), g.depth[px] * g.depth[px]];
            for (v, m) in g.var.iter_mut().zip(mean2) {
                v[px] = var(v[px], m);
            }
        }
        self.sum
    }
}
