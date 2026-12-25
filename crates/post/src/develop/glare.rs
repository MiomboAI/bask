//! Light that does not stay where the lens focused it.
//!
//! A lens scatters a per cent or two of its light over the whole picture,
//! with a falloff between the inverse square and the inverse cube: the glow
//! around a lamp and the grey veil in front of a bright window. Film adds a
//! red rim around burnt highlights, from light that went through the
//! emulsion and came back off the base.

use super::star;
use em_base::{par, v3, V3};
use em_scene::{Camera, Look};

/// Share of the light an unremarkable lens scatters at `bloom` 1.
const SCATTER: f32 = 0.05;
/// Scattered light in each octave of distance, relative to the one inside it.
const FALLOFF: f32 = 0.62;
/// Halation at `halation` 1 and its extent on the film, mm: a tight core and
/// a wide skirt.
const HALO: V3 = v3(0.050, 0.013, 0.001);
const HALO_SIZE: [(f32, f32); 2] = [(0.055, 0.65), (0.16, 0.35)];

/// Spread the light of a picture as lens and film would.
pub fn spread(px: &mut [V3], w: usize, h: usize, cam: &Camera, look: &Look) {
    let lost = look.bloom * SCATTER;
    if lost <= 0.0 && look.halation <= 0.0 || w.min(h) < 8 {
        return;
    }
    let mut levels = vec![half(px, w, h)];
    while let Some(l) = levels.last().filter(|l| l.w.min(l.h) > 5) {
        levels.push(half(&l.px, l.w, l.h));
    }
    let n = levels.len();
    // What would fall outside the coarsest level is the veil over everything.
    let mut weight: Vec<V3> = (0..n).map(|i| V3::splat(FALLOFF.powi(i as i32) * (1.0 - FALLOFF) * lost)).collect();
    weight[n - 1] = weight[n - 1] / (1.0 - FALLOFF);
    for (size, share) in HALO_SIZE {
        // Level `i` blurs by about 2^i pixels; mix the two nearest.
        let at = (size / cam.sensor * w as f32).max(1.0).log2().min(n as f32 - 1.001);
        let (i, f) = (at as usize, at.fract());
        weight[i] += HALO * (look.halation * share * (1.0 - f));
        weight[(i + 1).min(n - 1)] += HALO * (look.halation * share * f);
    }
    let mut sum = Level { px: vec![V3::ZERO], w: 1, h: 1 };
    for (l, k) in levels.iter().zip(&weight).rev() {
        let mut px = sum.grown(l.w, l.h);
        px.iter_mut().zip(&l.px).for_each(|(s, p)| *s += *p * *k);
        sum = Level { px, w: l.w, h: l.h }.smoothed();
    }
    if let (Some(l), Some(wide)) = (levels.first(), levels.get(4)) {
        let around = |x: usize, y: usize| wide.px[(y * wide.h / l.h) * wide.w + x * wide.w / l.w].luma();
        star::draw(&mut sum.px, &l.px, l.w, l.h, cam, around);
    }
    par::chunks_mut(px, w, |y, row| {
        let line = sum.line(y, h);
        row.iter_mut().enumerate().for_each(|(x, p)| *p = *p * (1.0 - lost) + sample(&line, x, w));
    });
}

/// One step of the pyramid.
struct Level {
    px: Vec<V3>,
    w: usize,
    h: usize,
}

/// Half the size through a 4x4 binomial filter, wide enough that a small
/// lamp does not flicker as it moves.
fn half(px: &[V3], w: usize, h: usize) -> Level {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = vec![V3::ZERO; nw * nh];
    par::chunks_mut(&mut out, nw, |y, row| {
        let line = |j: usize| &px[(2 * y + j).saturating_sub(1).min(h - 1) * w..][..w];
        let (a, b, c, d) = (line(0), line(1), line(2), line(3));
        let tall: Vec<V3> = (0..w).map(|x| a[x] + d[x] + (b[x] + c[x]) * 3.0).collect();
        for (x, o) in row.iter_mut().enumerate() {
            let at = |i: usize| tall[(2 * x + i).saturating_sub(1).min(w - 1)];
            *o = (at(0) + at(3) + (at(1) + at(2)) * 3.0) * (1.0 / 64.0);
        }
    });
    Level { px: out, w: nw, h: nh }
}

/// Position of pixel `i` of `n` between the samples of a line of length `m`.
#[inline(always)]
fn between(i: usize, n: usize, m: usize) -> (usize, usize, f32) {
    let f = ((i as f32 + 0.5) * m as f32 / n as f32 - 0.5).max(0.0);
    (f as usize, (f as usize + 1).min(m - 1), f.fract())
}

#[inline(always)]
fn sample(line: &[V3], x: usize, w: usize) -> V3 {
    let (a, b, t) = between(x, w, line.len());
    line[a].mix(line[b], t)
}

impl Level {
    /// Row `y` of a picture `h` high, interpolated from this level.
    fn line(&self, y: usize, h: usize) -> Vec<V3> {
        let (a, b, t) = between(y, h, self.h);
        let (a, b) = (&self.px[a * self.w..][..self.w], &self.px[b * self.w..][..self.w]);
        a.iter().zip(b).map(|(a, b)| a.mix(*b, t)).collect()
    }

    /// Blurred by one pixel, so that growing it does not show squares.
    fn smoothed(self) -> Level {
        let Level { px, w, h } = &self;
        let mut out = vec![V3::ZERO; w * h];
        par::chunks_mut(&mut out, *w, |y, row| {
            let line = |y: usize| &px[y * w..][..*w];
            let (a, b, c) = (line(y.saturating_sub(1)), line(y), line((y + 1).min(h - 1)));
            let tall = |x: usize| a[x] + b[x] * 2.0 + c[x];
            for (x, o) in row.iter_mut().enumerate() {
                *o = (tall(x.saturating_sub(1)) + tall(x) * 2.0 + tall((x + 1).min(w - 1))) * (1.0 / 16.0);
            }
        });
        Level { px: out, ..self }
    }

    fn grown(&self, w: usize, h: usize) -> Vec<V3> {
        let mut out = vec![V3::ZERO; w * h];
        par::chunks_mut(&mut out, w, |y, row| {
            let line = self.line(y, h);
            row.iter_mut().enumerate().for_each(|(x, o)| *o = sample(&line, x, w));
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(w: usize, h: usize) -> Vec<V3> {
        let mut px = vec![V3::splat(0.2); w * h];
        px[h / 2 * w + w / 2] = V3::splat(500.0);
        px
    }

    #[test]
    fn a_lens_loses_no_light() {
        let (w, h) = (128, 72);
        let mut px = lamp(w, h);
        let before: f32 = px.iter().map(|p| p.x).sum();
        spread(&mut px, w, h, &Camera::default(), &Look { halation: 0.0, bloom: 1.0, ..Look::default() });
        let after: f32 = px.iter().map(|p| p.x).sum();
        assert!((after / before - 1.0).abs() < 0.03, "{before} -> {after}");
    }

    #[test]
    fn film_glows_red_near_a_lamp() {
        let (w, h) = (256, 144);
        let mut px = lamp(w, h);
        // A small format, so that the pixels resolve the glow.
        let cam = Camera { sensor: 6.0, ..Camera::default() };
        spread(&mut px, w, h, &cam, &Look { halation: 1.0, bloom: 0.0, ..Look::default() });
        let near = px[(h / 2) * w + w / 2 + 3];
        let glow = near - V3::splat(0.2);
        assert!(glow.x > 0.08 && glow.x > 2.5 * glow.y && glow.y > glow.z, "{near:?}");
        assert!((px[0].x - 0.2).abs() < 0.03);
    }
}
