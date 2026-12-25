//! Lens and film: glare, vignetting, the tone curve, halation and grain.

use crate::expose::Exposure;
use em_base::{hash, par, v3, V3};
use em_scene::Look;

/// Turn linear light into 8-bit sRGB. `frame` animates the grain.
pub fn develop(px: &[V3], w: usize, h: usize, e: &Exposure, look: &Look, frame: u32) -> Vec<u8> {
    let mut lin: Vec<V3> = px.iter().map(|p| *p * e.balance * e.scale).collect();
    glare(&mut lin, w, h, look);
    let grain = Grain::new(w, h, frame, look.grain);
    let mut out = vec![0u8; w * h * 3];
    let aspect = h as f32 / w as f32;
    par::chunks_mut(&mut out, w * 3, |y, row| {
        for x in 0..w {
            let mut c = lin[y * w + x];
            if look.vignette > 0.0 {
                // Natural fall-off, cos^4 of the field angle.
                let (u, v) = (x as f32 / w as f32 * 2.0 - 1.0, (y as f32 / h as f32 * 2.0 - 1.0) * aspect);
                let r2 = (u * u + v * v) * 0.22 * look.vignette;
                c = c / ((1.0 + r2) * (1.0 + r2));
            }
            let c = tone(c, look);
            let g = grain.at(x, y);
            for k in 0..3 {
                let v = (c[k] + g[k] * Grain::strength(c[k])).clamp(0.0, 1.0);
                // Half a code of noise hides banding in smooth gradients.
                let d = hash::unit(hash::combine(hash::combine(frame, (y * w + x) as u32), k as u32)) - 0.5;
                row[x * 3 + k] = (v * 255.0 + d + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

/// Scene-linear to display code: per-channel film response with a long
/// shoulder and lifted, soft blacks, blended with a hue-keeping version.
pub fn tone(c: V3, look: &Look) -> V3 {
    // Dye crosstalk: strong colours desaturate towards the highlights.
    let l = c.luma();
    let c = (V3::splat(l) * 0.06 + c * 0.94).max(V3::ZERO);
    let per = c.map(|x| curve(x, look.contrast));
    // The same curve on brightness alone, colour ratios kept.
    let m = curve(l, look.contrast);
    let keep = (c * (m / l.max(1e-6))).map(|x| x.min(1.0));
    let mixed = per * 0.72 + keep * 0.28;
    let l = mixed.luma();
    let c = V3::splat(l) + (mixed - V3::splat(l)) * look.saturation;
    c.map(|x| srgb(x.clamp(0.0, 1.0)))
}

/// Hill-type response: `0.18` maps to `0.18 * 0.98`, the shoulder ends near
/// 16 times that and never clips hard.
fn curve(x: f32, contrast: f32) -> f32 {
    let n = 1.22 * contrast;
    let mid = 0.18f32;
    let out = 0.165f32;
    // y = a x^n / (x^n + b) through (mid, out) with a slightly above 1.
    let a = 1.035;
    let p = mid.powf(n);
    let b = p * (a / out - 1.0);
    let xn = x.max(0.0).powf(n);
    let y = a * xn / (xn + b);
    // Film base: black is never quite black.
    0.0035 + y * 0.9965
}

pub fn srgb(x: f32) -> f32 {
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

/// Light scattered inside the lens (all colours, wide) and in the film base
/// (red, tight around highlights).
fn glare(px: &mut [V3], w: usize, h: usize, look: &Look) {
    if look.bloom <= 0.0 && look.halation <= 0.0 {
        return;
    }
    // Work on a pyramid: each level is half the size, blurred once.
    let mut levels: Vec<(Vec<V3>, usize, usize)> = vec![];
    let mut cur = (px.to_vec(), w, h);
    while cur.1.min(cur.2) > 8 && levels.len() < 7 {
        cur = half(&cur.0, cur.1, cur.2);
        levels.push(cur.clone());
    }
    // Energy per level falls off slowly, like the flare of a real lens.
    let mut acc = (vec![V3::ZERO; 1], 1, 1);
    let bloom: Vec<f32> = (0..levels.len()).map(|i| 0.62f32.powi(i as i32)).collect();
    let total: f32 = bloom.iter().sum();
    for (i, l) in levels.iter().enumerate().rev() {
        let up = grow(&acc.0, acc.1, acc.2, l.1, l.2);
        let px = up.iter().zip(&l.0).map(|(a, b)| *a + *b * (bloom[i] / total)).collect();
        acc = (px, l.1, l.2);
    }
    let wide = grow(&acc.0, acc.1, acc.2, w, h);
    // Halation radius follows the picture: about 0.4% of its width.
    let lvl = ((w as f32 * 0.004).log2().round().max(0.0) as usize).min(levels.len() - 1);
    let red = grow(&levels[lvl].0, levels[lvl].1, levels[lvl].2, w, h);
    let (kb, kh) = (look.bloom * 0.05, look.halation * 0.10);
    par::chunks_mut(px, w, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let glow = (red[i].luma() - 0.9).max(0.0);
            *p = *p * (1.0 - kb) + wide[i] * kb + v3(1.0, 0.22, 0.05) * (glow * kh);
        }
    });
}

fn half(px: &[V3], w: usize, h: usize) -> (Vec<V3>, usize, usize) {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = vec![V3::ZERO; nw * nh];
    // 4x4 binomial footprint, so small lights do not shimmer.
    let k = [1.0f32, 3.0, 3.0, 1.0];
    par::chunks_mut(&mut out, nw, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let mut s = V3::ZERO;
            for (j, kj) in k.iter().enumerate() {
                for (i, ki) in k.iter().enumerate() {
                    let sx = (2 * x + i).saturating_sub(1).min(w - 1);
                    let sy = (2 * y + j).saturating_sub(1).min(h - 1);
                    s += px[sy * w + sx] * (ki * kj);
                }
            }
            *o = s / 64.0;
        }
    });
    (out, nw, nh)
}

fn grow(px: &[V3], w: usize, h: usize, nw: usize, nh: usize) -> Vec<V3> {
    let mut out = vec![V3::ZERO; nw * nh];
    par::chunks_mut(&mut out, nw, |y, row| {
        let fy = ((y as f32 + 0.5) * h as f32 / nh as f32 - 0.5).max(0.0);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for (x, o) in row.iter_mut().enumerate() {
            let fx = ((x as f32 + 0.5) * w as f32 / nw as f32 - 0.5).max(0.0);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            let a = px[y0 * w + x0].mix(px[y0 * w + x1], tx);
            let b = px[y1 * w + x0].mix(px[y1 * w + x1], tx);
            *o = a.mix(b, ty);
        }
    });
    out
}

/// Film grain: soft-edged clumps slightly larger than a pixel, new in every
/// frame, mostly in brightness and a little in colour.
struct Grain {
    px: Vec<V3>,
    w: usize,
}

impl Grain {
    fn new(w: usize, h: usize, frame: u32, amount: f32) -> Grain {
        if amount <= 0.0 {
            return Grain { px: vec![V3::ZERO; w * h], w };
        }
        let raw = |x: isize, y: isize, c: u32| {
            let s = hash::combine(hash::combine(frame.wrapping_mul(0x9E37), (y as u32) << 16 ^ x as u32), c);
            hash::unit(s) + hash::unit(hash::mix32(s ^ 0x51ab)) - 1.0
        };
        let mut px = vec![V3::ZERO; w * h];
        // 3x3 binomial blur keeps unit-less noise at about 0.6 px sigma.
        par::chunks_mut(&mut px, w, |y, row| {
            for (x, p) in row.iter_mut().enumerate() {
                let mut s = [0.0f32; 4];
                for (j, kj) in [(-1, 0.18f32), (0, 0.64), (1, 0.18)] {
                    for (i, ki) in [(-1, 0.18f32), (0, 0.64), (1, 0.18)] {
                        for (c, s) in s.iter_mut().enumerate() {
                            *s += raw(x as isize + i, y as isize + j, c as u32) * ki * kj;
                        }
                    }
                }
                let k = amount * 0.075;
                *p = v3(s[0] + s[1] * 0.45, s[0] + s[2] * 0.4, s[0] + s[3] * 0.55) * k;
            }
        });
        Grain { px, w }
    }
    fn at(&self, x: usize, y: usize) -> V3 {
        self.px[y * self.w + x]
    }
    /// Grain shows in mid-tones and vanishes in clear and dense film.
    fn strength(code: f32) -> f32 {
        (4.0 * code * (1.0 - code)).max(0.0).sqrt() * 0.85 + 0.15
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_curve_is_monotonic_and_keeps_mid_grey() {
        let look = Look::default();
        let mut last = -1.0;
        for i in 0..200 {
            let y = curve(1e-4 * 1.08f32.powi(i), look.contrast);
            assert!(y >= last && y <= 1.05);
            last = y;
        }
        let g = tone(V3::splat(0.18), &look).x;
        assert!((0.40..0.48).contains(&g), "mid grey lands at code {g}");
    }

    #[test]
    fn glare_conserves_light() {
        let (w, h) = (64, 64);
        let mut px = vec![V3::splat(0.2); w * h];
        px[32 * w + 32] = V3::splat(50.0);
        let before: f32 = px.iter().map(|p| p.x).sum();
        glare(&mut px, w, h, &Look { halation: 0.0, bloom: 1.0, ..Look::default() });
        let after: f32 = px.iter().map(|p| p.x).sum();
        assert!((after / before - 1.0).abs() < 0.03, "{before} -> {after}");
    }
}
