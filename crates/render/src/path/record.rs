//! From finished paths to pixels: means, variances and guides.

use super::{Paths, NOWHERE};
use crate::frame::{Frame, Guides, Light, Lit, Part, Seen};
use crate::rush::{Cast, Told};
use em_base::V3;
use std::array::from_fn;

const LIT: usize = Part::LIT.len();

/// Samples of one kind of light, added up.
struct Sums {
    /// Sums where the finished light has means.
    light: Light,
    /// What the samples of a pixel count for together, and the sum of their
    /// squares over channels.
    weight: Vec<f32>,
    squares: Vec<f32>,
}

impl Sums {
    fn new(n: usize) -> Sums {
        Sums { light: Light::new(n), weight: vec![0.0; n], squares: vec![0.0; n] }
    }

    fn add(&mut self, px: usize, light: V3, weight: f32) {
        self.light.count[px] += 1;
        self.weight[px] += weight;
        if light.is_finite() {
            self.light.mean[px] += light;
            self.squares[px] += light.len2();
            keep_brightest(&mut self.light.peak, px, light);
        }
    }

    fn extend(&mut self, more: &Sums) {
        let (l, m) = (&mut self.light, &more.light);
        for i in 0..l.count.len() {
            l.count[i] += m.count[i];
            l.mean[i] += m.mean[i];
            m.peak.iter().for_each(|p| keep_brightest(&mut l.peak, i, p[i]));
        }
        sum(&mut self.weight, &more.weight);
        sum(&mut self.squares, &more.squares);
    }

    /// Means in place of the sums, with their variance.
    fn told(self) -> Seen {
        let var = |i: usize| {
            let (n, share) = (self.light.count[i] as f32, share(self.weight[i]));
            spread(self.squares[i] * (n * share).powi(2), self.light.mean[i].len2() * share.powi(2), n)
        };
        let var = (0..self.weight.len()).map(var).collect();
        Seen { light: self.finish(), var }
    }

    /// Means in place of the sums. Weights even out a pixel, so that an even
    /// field comes out without noise. The darkening by the barrel, lost here,
    /// is part of development.
    fn finish(mut self) -> Light {
        for v in std::iter::once(&mut self.light.mean).chain(&mut self.light.peak) {
            v.iter_mut().zip(&self.weight).for_each(|(v, w)| *v *= share(*w));
        }
        self.light
    }
}

/// Add up what is known by pixels.
fn sum<T: Copy + std::ops::AddAssign>(to: &mut [T], more: &[T]) {
    to.iter_mut().zip(more).for_each(|(a, b)| *a += *b);
}

fn share(weight: f32) -> f32 {
    if weight > 0.0 { 1.0 / weight } else { 0.0 }
}

/// Unbiased variance of a mean of `n`, from the sum of the squares and the
/// square of the mean. One sample says nothing.
fn spread(squares: f32, mean2: f32, n: f32) -> f32 {
    (squares / n - mean2).max(0.0) / (n - 1.0).max(1.0)
}

/// Running sums over the samples of a tile.
pub struct Record {
    w: usize,
    h: usize,
    /// Do paths bring light from the surfaces, or do they only look at them?
    lit: bool,
    air: Sums,
    shine: Sums,
    /// In the order of `Part::LIT`: light, the reflectance it met, and the sum
    /// of their products over channels.
    from: [Sums; LIT],
    met: [Vec<V3>; LIT],
    both: [Vec<f32>; LIT],
    /// Second moments where the finished guides hold variances.
    guides: Guides,
    blur: Vec<f32>,
    /// First surface hit, as in `Frame`.
    item: Vec<u32>,
    pos: Vec<V3>,
    work: Vec<f32>,
    glance: Vec<f32>,
    /// Where things that rush by are taken, what samples tell of them.
    told: Vec<Told>,
}

/// What the samples of some pixels say about them so far.
#[derive(Clone, Copy, Default)]
pub struct Probe {
    /// Mean luminance.
    pub light: f32,
    /// Variance of one sample, summed over channels: of what is seen directly,
    /// of the sun in smooth surfaces, and of all other light from surfaces.
    pub seen: f32,
    pub shine: f32,
    pub lit: f32,
    /// Variance of the reflectance that samples met, and how it goes along with
    /// their light, by kind.
    pub met: [f32; LIT],
    pub both: [f32; LIT],
    /// Mean work of a sample, and of one that only has a look.
    pub work: f32,
    pub glance: f32,
}

impl Record {
    /// For paths that show `cast`, and bring light from the surfaces if `lit`.
    pub fn new(w: usize, h: usize, lit: bool, cast: Cast) -> Record {
        let n = w * h;
        Record {
            w,
            h,
            lit,
            air: Sums::new(n),
            shine: Sums::new(n),
            from: from_fn(|_| Sums::new(n)),
            met: from_fn(|_| vec![V3::ZERO; n]),
            both: from_fn(|_| vec![0.0; n]),
            guides: Guides::new(n),
            blur: vec![f32::INFINITY; n],
            item: vec![u32::MAX; n],
            pos: vec![V3::ZERO; n],
            work: vec![0.0; n],
            glance: vec![0.0; n],
            told: vec![Told::default(); if cast == Cast::Rush { n } else { 0 }],
        }
    }

    /// Add a batch of finished paths.
    pub(super) fn add(&mut self, p: &Paths) {
        for i in 0..p.own {
            let px = p.pixel[i] as usize;
            self.work[px] += p.work[i];
            self.glance[px] += p.glance_work(i);
            self.air.add(px, p.light[Part::Air as usize][i], p.weight[i]);
            self.shine.add(px, p.light[Part::Shine as usize][i], p.weight[i]);
            if self.lit {
                self.add_lit(p, i, px);
            }
            if let (Some(told), Some(more)) = (self.told.get_mut(px), p.told.get(i)) {
                told.add(more, p.weight[i]);
                if p.item[i] == NOWHERE {
                    continue;
                }
            }
            let g = &mut self.guides;
            let depth = p.depth[i].max(1e-3).log2();
            g.body[px] += p.body[i];
            g.gloss[px] += p.gloss[i];
            g.normal[px] += p.normal[i];
            g.depth[px] += depth;
            for (v, sq) in g.var.iter_mut().zip([p.body[i].len2(), p.gloss[i].len2(), p.normal[i].len2(), depth * depth]) {
                v[px] += sq;
            }
            self.blur[px] = self.blur[px].min(p.sharpest(i));
            if p.index[i] == 0 {
                (self.item[px], self.pos[px]) = (p.item[i], p.pos[i]);
            }
        }
    }

    /// Add what path `i` brought from the surfaces to its pixel.
    fn add_lit(&mut self, p: &Paths, i: usize, px: usize) {
        for (k, met) in [p.body[i], p.gloss[i]].into_iter().enumerate() {
            let light = p.light[Part::LIT[k] as usize][i];
            self.from[k].add(px, light, p.weight[i]);
            self.met[k][px] += met;
            if light.is_finite() {
                self.both[k][px] += light.dot(met);
            }
        }
    }

    /// Add later samples of the same tile.
    pub fn extend(&mut self, more: &Record) {
        for i in (0..self.item.len()).filter(|i| self.air.light.count[*i] == 0) {
            (self.item[i], self.pos[i]) = (more.item[i], more.pos[i]);
        }
        self.air.extend(&more.air);
        self.shine.extend(&more.shine);
        self.from.iter_mut().zip(&more.from).for_each(|(s, m)| s.extend(m));
        self.met.iter_mut().zip(&more.met).for_each(|(s, m)| sum(s, m));
        let (g, m) = (&mut self.guides, &more.guides);
        sum(&mut g.body, &m.body);
        sum(&mut g.gloss, &m.gloss);
        sum(&mut g.normal, &m.normal);
        sum(&mut g.depth, &m.depth);
        g.var.iter_mut().zip(&m.var).for_each(|(s, m)| sum(s, m));
        self.blur.iter_mut().zip(&more.blur).for_each(|(b, m)| *b = b.min(*m));
        self.told.iter_mut().zip(&more.told).for_each(|(s, m)| s.add(m, 1.0));
    }

    /// What the samples say so far, by squares of `side` pixels, if all of them
    /// have brought light.
    pub fn probes(&self, side: usize) -> Vec<Probe> {
        let (across, down) = (self.w.div_ceil(side), self.h.div_ceil(side));
        let near = |k: usize, n: usize| k * side..((k + 1) * side).min(n);
        let probe = |i: usize| self.probe(near(i / across, self.h).flat_map(move |y| near(i % across, self.w).map(move |x| y * self.w + x)));
        (0..across * down).map(probe).collect()
    }

    fn probe(&self, pixels: impl Iterator<Item = usize> + Clone) -> Probe {
        fn all<T: Copy + std::iter::Sum>(at: &(impl Iterator<Item = usize> + Clone), v: &[T]) -> T {
            at.clone().map(|i| v[i]).sum()
        }
        fn colour(at: &(impl Iterator<Item = usize> + Clone), v: &[V3]) -> V3 {
            at.clone().fold(V3::ZERO, |s, i| s + v[i])
        }
        let n = all(&pixels, &self.air.light.count) as f32;
        if n == 0.0 {
            // The path of a square that the edge of the picture cuts may have
            // been outside.
            return Probe::default();
        }
        let weight = all(&pixels, &self.air.weight);
        let (per, square) = (1.0 / weight, n / weight.powi(2));
        let often = n / (n - 1.0).max(1.0);
        // How two things go along, from the sum of their products and their sums.
        let along = |ab: f32, a: V3, b: V3| (ab * square - a.dot(b) * per * per) * often;
        let [air, shine] = [&self.air, &self.shine].map(|s| colour(&pixels, &s.light.mean));
        let from = self.from.each_ref().map(|s| colour(&pixels, &s.light.mean));
        let met = self.met.each_ref().map(|m| colour(&pixels, m));
        Probe {
            light: ((air + shine + from[0] + from[1]) * per).luma(),
            seen: along(all(&pixels, &self.air.squares), air, air).max(0.0),
            shine: along(all(&pixels, &self.shine.squares), shine, shine).max(0.0),
            lit: (0..LIT).map(|k| along(all(&pixels, &self.from[k].squares), from[k], from[k]).max(0.0)).sum(),
            met: from_fn(|k| along(all(&pixels, &self.guides.var[k]), met[k], met[k]).max(0.0)),
            both: from_fn(|k| along(all(&pixels, &self.both[k]), from[k], met[k])),
            work: all(&pixels, &self.work) / n,
            glance: all(&pixels, &self.glance) / n,
        }
    }

    /// The picture, and the means of what was told of things that rush by.
    pub fn finish(self) -> (Frame, Vec<Told>) {
        let Record { w, h, air, shine, from, met, guides, blur, item, pos, told, .. } = self;
        let mut g = Guides { blur, ..guides };
        let mut met = met.into_iter();
        let lit = from.map(|from| {
            let mut met = met.next().unwrap_or_default();
            met.iter_mut().zip(&from.weight).for_each(|(m, w)| *m *= share(*w));
            Lit { light: from.finish(), met }
        });
        let told = told.iter().zip(&air.weight).map(|(t, w)| t.scaled(share(*w))).collect();
        for (px, (n, weight)) in air.light.count.iter().zip(&air.weight).enumerate().filter(|(_, (n, _))| **n > 0) {
            let n = *n as f32;
            let (share, k2) = (1.0 / weight, (n / weight).powi(2));
            g.body[px] *= share;
            g.gloss[px] *= share;
            g.normal[px] *= 1.0 / n;
            g.depth[px] /= n;
            g.var[0][px] *= k2;
            g.var[1][px] *= k2;
            let mean2 = [g.body[px].len2(), g.gloss[px].len2(), g.normal[px].len2(), g.depth[px] * g.depth[px]];
            for (v, m) in g.var.iter_mut().zip(mean2) {
                v[px] = spread(v[px], m, n);
            }
        }
        (Frame { w, h, air: air.told(), shine: shine.told(), lit, guides: g, item, pos, ..Frame::default() }, told)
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
