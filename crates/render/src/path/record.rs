//! From finished paths to pixels: means, variances and guides.

use super::Paths;
use crate::frame::{Frame, Part, PARTS};
use em_base::V3;

/// The parts of a picture that come from a rough surface: they are as patterned
/// as its body and its gloss are.
const LIT: [Part; 2] = [Part::Body, Part::Gloss];

/// Running sums over the samples of a tile.
pub struct Record {
    /// Sums where the finished frame holds means, second moments where it
    /// holds variances.
    sum: Frame,
    /// Do paths bring light from the surfaces, or do they only look at them?
    lit: bool,
    /// What the samples of a pixel count for together, by `Part`, and the sum
    /// of their squares over channels.
    weight: [Vec<f32>; PARTS],
    squares: [Vec<f32>; PARTS],
    /// Light of the `LIT` parts times what it met there, summed over channels.
    both: [Vec<f32>; LIT.len()],
    work: Vec<f32>,
    glance: Vec<f32>,
}

/// What the samples of some pixels say about them so far.
#[derive(Clone, Copy, Default)]
pub struct Probe {
    /// Mean luminance.
    pub light: f32,
    /// Variance of one sample, summed over channels: of what is seen directly,
    /// and of light from surfaces.
    pub seen: f32,
    pub lit: f32,
    /// Variance of the reflectance that samples met, and how it goes along with
    /// their light, by kind.
    pub met: [f32; LIT.len()],
    pub both: [f32; LIT.len()],
    /// Mean work of a sample, and of one that only has a look.
    pub work: f32,
    pub glance: f32,
}

impl Record {
    /// For paths that bring light from the surfaces if `lit`.
    pub fn new(w: usize, h: usize, lit: bool) -> Record {
        let f = || vec![0.0; w * h];
        Record { sum: Frame::new(w, h), lit, weight: [f(), f(), f()], squares: [f(), f(), f()], both: [f(), f()], work: f(), glance: f() }
    }

    /// Add a batch of finished paths.
    pub(super) fn add(&mut self, p: &Paths) {
        let f = &mut self.sum;
        for i in 0..p.own {
            let px = p.pixel[i] as usize;
            self.work[px] += p.work[i];
            self.glance[px] += p.glance_work(i);
            for part in Part::ALL.into_iter().filter(|part| self.lit || *part == Part::Air) {
                let k = part as usize;
                let (l, c) = (&mut f.light[k], p.light[k][i]);
                l.count[px] += 1;
                self.weight[k][px] += p.weight[i];
                if c.is_finite() {
                    l.mean[px] += c;
                    self.squares[k][px] += c.len2();
                    keep_brightest(&mut l.peak, px, c);
                }
            }
            let g = &mut f.guides;
            if self.lit {
                for (k, met) in [p.body[i], p.gloss[i]].into_iter().enumerate() {
                    g.met[k][px] += met;
                    let light = p.light[LIT[k] as usize][i];
                    if light.is_finite() {
                        self.both[k][px] += light.dot(met);
                    }
                }
            }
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
            if f.light[Part::Air as usize].count[px] == 0 {
                (f.pos[px], f.item[px]) = (m.pos[px], m.item[px]);
            }
            for (l, m) in f.light.iter_mut().zip(&m.light) {
                l.count[px] += m.count[px];
                l.mean[px] += m.mean[px];
                m.peak.iter().for_each(|p| keep_brightest(&mut l.peak, px, p[px]));
            }
            for (s, m) in self.weight.iter_mut().chain(&mut self.squares).zip(more.weight.iter().chain(&more.squares)) {
                s[px] += m[px];
            }
            let (g, m) = (&mut f.guides, &m.guides);
            g.body[px] += m.body[px];
            g.gloss[px] += m.gloss[px];
            g.normal[px] += m.normal[px];
            g.depth[px] += m.depth[px];
            for (v, m) in g.var.iter_mut().zip(&m.var) {
                v[px] += m[px];
            }
            for (v, m) in g.met.iter_mut().zip(&m.met) {
                v[px] += m[px];
            }
        }
    }

    /// What the samples say so far, by squares of `side` pixels, if all of them
    /// have brought light.
    pub fn probes(&self, side: usize) -> Vec<Probe> {
        let (w, h) = (self.sum.w, self.sum.h);
        let corners = (0..h).step_by(side).flat_map(|y| (0..w).step_by(side).map(move |x| (x, y)));
        let square = |(x, y): (usize, usize)| (y..(y + side).min(h)).flat_map(move |y| (x..(x + side).min(w)).map(move |x| y * w + x));
        corners.map(|corner| self.probe(square(corner))).collect()
    }

    fn probe(&self, pixels: impl Iterator<Item = usize> + Clone) -> Probe {
        let (f, all) = (&self.sum, Part::Air as usize);
        let sum = |v: &[f32]| pixels.clone().map(|px| v[px]).sum::<f32>();
        let total = |v: &[V3]| pixels.clone().fold(V3::ZERO, |s, px| s + v[px]);
        let n = pixels.clone().map(|px| f.light[all].count[px]).sum::<u32>() as f32;
        let weight = sum(&self.weight[all]);
        let (per, square) = (1.0 / weight, n / weight.powi(2));
        let often = n / (n - 1.0).max(1.0);
        // How two things go along, from the sum of their products and their sums.
        let along = |ab: f32, a: V3, b: V3| (ab * square - a.dot(b) * per * per) * often;
        let var = |k: usize| {
            let mean = total(&f.light[k].mean);
            along(sum(&self.squares[k]), mean, mean).max(0.0)
        };
        let g = &f.guides;
        let light = f.light.iter().fold(V3::ZERO, |s, l| s + total(&l.mean)) * per;
        let met = g.met.each_ref().map(|v| total(v));
        Probe {
            light: light.luma(),
            seen: var(all),
            lit: LIT.iter().map(|k| var(*k as usize)).sum(),
            met: [0, 1].map(|k| along(sum(&g.var[k]), met[k], met[k]).max(0.0)),
            both: [0, 1].map(|k| along(sum(&self.both[k]), total(&f.light[LIT[k] as usize].mean), met[k])),
            work: sum(&self.work) / n,
            glance: sum(&self.glance) / n,
        }
    }

    pub fn finish(mut self) -> Frame {
        // Unbiased variance of a mean of `n`; one sample says nothing.
        let var = |sq: f32, mean2: f32, n: f32| (sq / n - mean2).max(0.0) / (n - 1.0).max(1.0);
        let f = &mut self.sum;
        // Weights even out the pixel, so that an even field comes out without
        // noise. The darkening by the barrel, lost here, is part of
        // development.
        let share = |weight: f32| if weight > 0.0 { 1.0 / weight } else { 0.0 };
        for (l, weight) in f.light.iter_mut().zip(&self.weight) {
            for (px, weight) in weight.iter().enumerate() {
                for v in std::iter::once(&mut l.mean).chain(&mut l.peak) {
                    v[px] *= share(*weight);
                }
            }
        }
        let (g, all) = (&mut f.guides, Part::Air as usize);
        for (met, part) in g.met.iter_mut().zip(LIT) {
            met.iter_mut().zip(&self.weight[part as usize]).for_each(|(m, w)| *m *= share(*w));
        }
        for (px, weight) in self.weight[all].iter().enumerate() {
            let n = f.light[all].count[px] as f32;
            let (share, k2) = (1.0 / weight, (n / weight).powi(2));
            f.var[px] = var(self.squares[all][px] * k2, f.light[all].mean[px].len2(), n);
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
