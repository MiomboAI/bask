//! From finished paths to pixels: means of both halves, variances and guides.

use super::Paths;
use crate::frame::{Frame, PARTS};
use em_base::V3;

/// Running sums over the samples of a tile.
pub(super) struct Record {
    /// Sums where the finished frame holds means, second moments where it
    /// holds variances.
    sum: Frame,
    done: u32,
}

impl Record {
    /// A tile that will receive `spp` samples per pixel.
    pub fn new(w: usize, h: usize, spp: u32) -> Record {
        Record { sum: Frame::new(w, h, spp), done: 0 }
    }

    /// Add a batch holding the next `spp` paths of every pixel.
    pub fn add(&mut self, p: &Paths, spp: usize) {
        let f = &mut self.sum;
        // The low-discrepancy sequence is balanced within each half.
        let split = (f.spp / 2) as usize;
        for i in 0..p.o.len() {
            let (px, nth) = (i / spp, self.done as usize + i % spp);
            let half = (nth >= split) as usize;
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
            if nth == 0 {
                f.pos[px] = p.pos[i];
                f.item[px] = p.item[i];
            }
        }
        self.done += spp as u32;
    }

    pub fn finish(mut self) -> Frame {
        let f = &mut self.sum;
        let n = f.spp as f32;
        // Unbiased variance of a mean of `n`; one sample says nothing.
        let var = |sq: f32, mean2: f32| (sq / n - mean2).max(0.0) / (n - 1.0).max(1.0);
        let count = [f.spp / 2, f.spp - f.spp / 2];
        for l in &mut f.light {
            for px in 0..l.var.len() {
                let (sq, m) = (l.var[px], (l.half[0][px] + l.half[1][px]) / n);
                l.var[px] = V3::new(var(sq.x, m.x * m.x), var(sq.y, m.y * m.y), var(sq.z, m.z * m.z));
            }
            for (h, n) in count.into_iter().enumerate().filter(|c| c.1 > 0) {
                l.half[h].iter_mut().chain(&mut l.peak[h]).for_each(|c| *c *= 1.0 / n as f32);
            }
            if count[0] == 0 {
                (l.half[0], l.peak[0]) = (l.half[1].clone(), l.peak[1].clone());
            }
        }
        let g = &mut f.guides;
        g.body.iter_mut().chain(&mut g.gloss).chain(&mut g.normal).for_each(|c| *c *= 1.0 / n);
        g.depth.iter_mut().for_each(|d| *d /= n);
        for px in 0..g.depth.len() {
            let mean2 = [g.body[px].len2(), g.gloss[px].len2(), g.normal[px].len2(), g.depth[px] * g.depth[px]];
            for (v, m) in g.var.iter_mut().zip(mean2) {
                v[px] = var(v[px], m);
            }
        }
        self.sum
    }
}
