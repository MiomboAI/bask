//! Light that does not stay where the lens focused it.
//!
//! A lens scatters a per cent or two of its light over the whole picture,
//! with a falloff between the inverse square and the inverse cube: the glow
//! around a lamp and the grey veil in front of a bright window. Film adds a
//! red rim around burnt highlights, from light that went through the
//! emulsion and came back off the base.
//!
//! What lands beside the picture is gone, and nobody knows what would come in
//! from there: as much as the picture has on average, so that only what differs
//! from that has to be followed.

use super::{burnt, star};
use em_base::{par, v3, V3};
use em_scene::{Camera, Look};

/// Share of the light an unremarkable lens scatters at `bloom` 1.
const SCATTER: f32 = 0.05;
/// Scattered light in each octave of distance, relative to the one inside it.
const FALLOFF: f32 = 0.62;
/// How far light creeps sideways inside the emulsion, mm on the film: what
/// makes the sharpest edge of a film picture softer than that of a drawing.
const EMULSION: f32 = 0.010;
/// Halation at `halation` 1 and its extent on the film, mm: a tight core and
/// a wide skirt.
const HALO: V3 = v3(0.050, 0.013, 0.001);
const HALO_SIZE: [(f32, f32); 2] = [(0.055, 0.65), (0.16, 0.35)];
/// Texels that every level of the pyramid has around the picture: as far as the
/// growing of a level looks.
const RIM: usize = 2;

/// Spread the light of a picture as lens and film would. What the grains take
/// up where it falls is limited; what is scattered on the way there is not.
pub fn spread(px: &mut Vec<V3>, w: usize, h: usize, cam: &Camera, look: &Look) {
    let scattered = scattered(px, w, h, cam, look);
    burnt::hold(px, w, h);
    let mut blur = (EMULSION / cam.sensor * w as f32).powi(2);
    while blur > 1e-2 {
        // One pass can blur by no more than this without ringing.
        let step = blur.min(0.5);
        *px = soften(px, w, h, step * 0.5);
        blur -= step;
    }
    let Some(Scattered { veil, glow }) = scattered else { return };
    let kept = 1.0 - look.bloom * SCATTER;
    par::chunks_mut(px, w, |y, row| {
        let line = glow.line(y as isize);
        // The glow of what is darker than the average is less than nothing.
        row.iter_mut().enumerate().for_each(|(x, p)| *p = (*p * kept + veil + between(&line, x as isize)).max(V3::ZERO));
    });
}

/// The light that ends up elsewhere: what is everywhere the same, and the rest
/// at half the size of the picture.
struct Scattered {
    veil: V3,
    glow: Level,
}

fn scattered(px: &[V3], w: usize, h: usize, cam: &Camera, look: &Look) -> Option<Scattered> {
    let lost = look.bloom * SCATTER;
    if lost <= 0.0 && look.halation <= 0.0 || w.min(h) < 8 {
        return None;
    }
    let mean = px.iter().copied().fold(V3::ZERO, |s, p| s + p) / px.len() as f32;
    let mut levels = vec![half(px, [w, h], 0, mean)];
    while let Some(l) = levels.last().filter(|l| l.w.min(l.h) > 5) {
        levels.push(half(&l.px, [l.w, l.h], RIM, V3::ZERO));
    }
    let n = levels.len();
    // What would go further than the coarsest level reaches stays there.
    let mut weight: Vec<V3> = (0..n).map(|i| V3::splat(FALLOFF.powi(i as i32) * (1.0 - FALLOFF) * lost)).collect();
    weight[n - 1] = weight[n - 1] / (1.0 - FALLOFF);
    for (size, share) in HALO_SIZE {
        // Level `i` blurs by about 2^i pixels; mix the two nearest.
        let at = (size / cam.sensor * w as f32).max(1.0).log2().min(n as f32 - 1.001);
        let (i, f) = (at as usize, at.fract());
        weight[i] += HALO * (look.halation * share * (1.0 - f));
        weight[(i + 1).min(n - 1)] += HALO * (look.halation * share * f);
    }
    let mut sum: Option<Level> = None;
    for (l, k) in levels.iter().zip(&weight).rev() {
        let mut px = sum.map_or_else(|| vec![V3::ZERO; l.px.len()], |s| s.grown(l.w, l.h));
        px.iter_mut().zip(&l.px).for_each(|(s, p)| *s += *p * *k);
        // So that growing it further does not show squares.
        sum = Some(Level { px: soften(&px, l.w + 2 * RIM, l.h + 2 * RIM, 0.25), w: l.w, h: l.h });
    }
    let mut glow = sum?;
    if let Some(wide) = levels.get(4) {
        let l = &levels[0];
        let around = |x: usize, y: usize| (wide.px[wide.at(x >> 4, y >> 4)] + mean).luma();
        star::draw([l.w, l.h], cam, |x, y| l.px[l.at(x, y)] + mean, around, |x, y, light| {
            let at = glow.at(x, y);
            glow.px[at] += light;
        });
    }
    let veil = mean * weight.iter().copied().fold(V3::ZERO, |s, k| s + k);
    Some(Scattered { veil, glow })
}

/// One step of the pyramid: a picture of `w` by `h` texels in a `RIM`.
struct Level {
    px: Vec<V3>,
    w: usize,
    h: usize,
}

/// Half the size of a picture in a rim, through a 4x4 binomial filter: wide
/// enough that a small lamp does not flicker as it moves. Counted from `zero`,
/// which is also what lies outside.
fn half(px: &[V3], [w, h]: [usize; 2], rim: usize, zero: V3) -> Level {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let (across, down) = (w + 2 * rim, h + 2 * rim);
    // The first of the four texels under one of the new ones.
    let first = |i: usize| (i as isize - RIM as isize) * 2 - 1 + rim as isize;
    const TAPS: [f32; 4] = [0.125, 0.375, 0.375, 0.125];
    let mut out = vec![V3::ZERO; (nw + 2 * RIM) * (nh + 2 * RIM)];
    par::chunks_mut(&mut out, nw + 2 * RIM, |y, row| {
        let mut tall = vec![V3::ZERO; across];
        for (j, k) in TAPS.iter().enumerate() {
            let Some(line) = usize::try_from(first(y) + j as isize).ok().filter(|y| *y < down) else { continue };
            tall.iter_mut().zip(&px[line * across..]).for_each(|(t, p)| *t += (*p - zero) * *k);
        }
        for (x, o) in row.iter_mut().enumerate() {
            let at = |i: usize| usize::try_from(first(x) + i as isize).ok().and_then(|x| tall.get(x)).copied().unwrap_or(V3::ZERO);
            *o = (at(0) + at(3)) * TAPS[0] + (at(1) + at(2)) * TAPS[1];
        }
    });
    Level { px: out, w: nw, h: nh }
}

/// Every pixel gives the share `side` to each neighbour, first up and down,
/// then left and right.
fn soften(px: &[V3], w: usize, h: usize, side: f32) -> Vec<V3> {
    let mut out = vec![V3::ZERO; w * h];
    let keep = 1.0 - 2.0 * side;
    par::chunks_mut(&mut out, w, |y, row| {
        let line = |y: usize| &px[y * w..][..w];
        let (a, b, c) = (line(y.saturating_sub(1)), line(y), line((y + 1).min(h - 1)));
        let tall: Vec<V3> = (0..w).map(|x| (a[x] + c[x]) * side + b[x] * keep).collect();
        for (x, o) in row.iter_mut().enumerate() {
            *o = (tall[x.saturating_sub(1)] + tall[(x + 1).min(w - 1)]) * side + tall[x] * keep;
        }
    });
    out
}

/// The texels of a level in which pixel `i` of the next larger one lies, and
/// beside which: three parts of the one and one of the other. Grown like this
/// again and again, a dot becomes a smooth hill.
#[inline(always)]
fn parents(i: isize) -> (usize, usize) {
    let at = |i: isize| (i + RIM as isize) as usize;
    let within = i >> 1;
    (at(within), at(within + if i & 1 == 1 { 1 } else { -1 }))
}

#[inline(always)]
fn between(line: &[V3], x: isize) -> V3 {
    let (a, b) = parents(x);
    line[a] * 0.75 + line[b] * 0.25
}

impl Level {
    /// Where a texel of the picture is stored.
    #[inline(always)]
    fn at(&self, x: usize, y: usize) -> usize {
        (y + RIM) * (self.w + 2 * RIM) + x + RIM
    }

    /// What row `y` of the next larger level has between the texels of this one.
    fn line(&self, y: isize) -> Vec<V3> {
        let across = self.w + 2 * RIM;
        let (a, b) = parents(y);
        let (a, b) = (&self.px[a * across..][..across], &self.px[b * across..][..across]);
        a.iter().zip(b).map(|(a, b)| *a * 0.75 + *b * 0.25).collect()
    }

    /// Twice the size, a texel less where `w` and `h` say so.
    fn grown(&self, w: usize, h: usize) -> Vec<V3> {
        let across = w + 2 * RIM;
        let mut out = vec![V3::ZERO; across * (h + 2 * RIM)];
        par::chunks_mut(&mut out, across, |y, row| {
            let line = self.line(y as isize - RIM as isize);
            row.iter_mut().enumerate().for_each(|(x, o)| *o = between(&line, x as isize - RIM as isize));
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softening_spreads_light_by_the_width_asked_for() {
        let mut px = vec![V3::ZERO; 15 * 15];
        px[7 * 15 + 7] = V3::ONE;
        let out = soften(&soften(&px, 15, 15, 0.25), 15, 15, 0.1);
        let sum: f32 = out.iter().map(|p| p.y).sum();
        let var: f32 = out.iter().enumerate().map(|(i, p)| p.y * ((i % 15) as f32 - 7.0).powi(2)).sum();
        assert!((sum - 1.0).abs() < 1e-5 && (var - 0.7).abs() < 1e-5, "{sum} {var}");
    }

    fn lamp(w: usize, h: usize, light: f32) -> Vec<V3> {
        let mut px = vec![V3::splat(0.2); w * h];
        px[h / 2 * w + w / 2] = V3::splat(light);
        px
    }

    #[test]
    fn a_lens_loses_no_light() {
        let (w, h) = (128, 72);
        let mut px = lamp(w, h, 10.0);
        let before: f32 = px.iter().map(|p| p.x).sum();
        spread(&mut px, w, h, &Camera::default(), &Look { halation: 0.0, bloom: 1.0, ..Look::default() });
        let after: f32 = px.iter().map(|p| p.x).sum();
        assert!((after / before - 1.0).abs() < 0.001, "{before} -> {after}");
    }

    /// The glow of a lamp is round, also where it is near the edge of the
    /// picture, and wherever it stands between the texels of the pyramid.
    #[test]
    fn a_glow_is_round() {
        let (w, h) = (480usize, 270usize);
        for (x, y) in [(298, 28), (240, 135), (171, 90)] {
            let mut px = vec![V3::ZERO; w * h];
            px[y * w + x] = V3::splat(1e5);
            spread(&mut px, w, h, &Camera { sensor: 6000.0, ..Camera::default() }, &Look { halation: 0.0, bloom: 1.0, ..Look::default() });
            for r in [16.0, 32.0, 64.0, 100.0] {
                // On half a circle that stays in the picture.
                let on: Vec<f32> = (0..=12)
                    .map(|k| (k as f32 / 12.0 * std::f32::consts::PI).sin_cos())
                    .map(|(s, c)| px[(y as f32 + s * r) as usize * w + (x as f32 + c * r) as usize].y)
                    .collect();
                let (least, most) = on.iter().fold((f32::MAX, 0f32), |(a, b), v| (a.min(*v), b.max(*v)));
                println!("lamp at {x},{y}, {r} away: {least} to {most}, {}", most / least);
                assert!(most / least < 1.35, "{r} pixels from a lamp at {x},{y}: {least} to {most}");
            }
        }
    }

    #[test]
    fn film_glows_red_near_a_lamp() {
        let (w, h) = (256, 144);
        let mut px = lamp(w, h, 500.0);
        // A small format, so that the pixels resolve the glow.
        let cam = Camera { sensor: 6.0, ..Camera::default() };
        spread(&mut px, w, h, &cam, &Look { halation: 1.0, bloom: 0.0, ..Look::default() });
        let near = px[(h / 2) * w + w / 2 + 3];
        let glow = near - V3::splat(0.2);
        assert!(glow.x > 0.08 && glow.x > 2.5 * glow.y && glow.y > glow.z, "{near:?}");
        assert!((px[0].x - 0.2).abs() < 0.03);
    }
}
