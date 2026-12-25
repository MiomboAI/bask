//! From finished paths to pixels: means, variances and filter guides.

use super::Paths;
use crate::frame::Frame;

/// Running sums over the samples of a tile.
pub(super) struct Record {
    sum: Frame,
    /// Sums of squared luminance, for the variance of each mean.
    sq_diffuse: Vec<f64>,
    sq_glossy: Vec<f64>,
    spp: usize,
}

impl Record {
    pub fn new(w: usize, h: usize) -> Record {
        Record { sum: Frame::new(w, h), sq_diffuse: vec![0.0; w * h], sq_glossy: vec![0.0; w * h], spp: 0 }
    }

    /// Add a batch holding `spp` consecutive paths per pixel.
    pub fn add(&mut self, p: &Paths, spp: usize) {
        let out = &mut self.sum;
        for i in 0..p.o.len() {
            let px = i / spp;
            let (d, g) = (p.diffuse[i], p.glossy[i]);
            if !(d.is_finite() && g.is_finite()) {
                continue;
            }
            out.diffuse[px] += d;
            out.glossy[px] += g;
            self.sq_diffuse[px] += (d.luma() as f64).powi(2);
            self.sq_glossy[px] += (g.luma() as f64).powi(2);
            out.albedo[px] += p.albedo[i];
            out.normal[px] += p.normal[i];
            if self.spp == 0 && i % spp == 0 {
                out.pos[px] = p.pos[i];
                out.depth[px] = p.depth[i];
                out.item[px] = p.item[i];
            }
        }
        self.spp += spp;
    }

    pub fn finish(mut self) -> Frame {
        let out = &mut self.sum;
        let k = 1.0 / self.spp as f32;
        let var = |sq: f64, mean: f32| {
            ((sq * k as f64 - (mean as f64).powi(2)).max(0.0) / (self.spp.max(2) - 1) as f64) as f32
        };
        for px in 0..out.diffuse.len() {
            out.diffuse[px] *= k;
            out.glossy[px] *= k;
            out.albedo[px] *= k;
            out.normal[px] *= k;
            out.var_diffuse[px] = var(self.sq_diffuse[px], out.diffuse[px].luma());
            out.var_glossy[px] = var(self.sq_glossy[px], out.glossy[px].luma());
        }
        self.sum
    }
}
