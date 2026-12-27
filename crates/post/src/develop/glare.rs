//! Light that does not stay where the lens focused it.
//!
//! A lens scatters a per cent or two of its light over the whole picture,
//! with a falloff between the inverse square and the inverse cube: the glow
//! around a lamp and the grey veil in front of a bright window. Film adds a
//! red rim around burnt highlights, from light that went through the
//! emulsion and came back off the base.
//!
//! A sensor is as shiny as a mirror, and some of what it throws back comes off
//! the lens a second time: a ghost of every lamp, upside down and as far on the
//! other side of the middle.
//!
//! What lands beside the picture is gone. What comes in from there is taken for
//! what the picture has at that edge, see `around`. All is counted from what it
//! has there in the mean, so that only what differs from that has to be followed.

use super::around::Around;
use super::star::{self, Lamp};
use super::burnt;
use em_base::{par, v3, V3};
use em_scene::{Camera, Look, Response};

/// Share of the light an unremarkable lens scatters at `bloom` 1 beyond a pixel
/// of a picture that is `WIDTH` pixels wide. In a larger one, whose pixels are
/// finer, more of the light goes beyond them.
const SCATTER: f32 = 0.05;
const WIDTH: f32 = 1280.0;
/// Scattered light in each octave of distance, relative to the one inside it.
const FALLOFF: f32 = 0.62;
/// How far light creeps sideways inside the emulsion, mm on the film: what
/// makes the sharpest edge of a film picture softer than that of a drawing.
const EMULSION: f32 = 0.010;
/// Halation at `halation` 1 and its extent on the film, mm: a tight core and
/// a wide skirt.
const HALO: V3 = v3(0.050, 0.013, 0.001);
const HALO_SIZE: [(f32, f32); 2] = [(0.055, 0.65), (0.16, 0.35)];
/// Share of the light in the ghosts at `ghost` 1: purple, as the coats on glass
/// let green through best. Measured beside a candle flame. And how far out of
/// focus they are, for a picture of width 1.
const GHOST: V3 = v3(1.8e-4, 1.0e-4, 8.0e-4);
const GHOST_BLUR: f32 = 0.006;
/// Texels that every level of the pyramid has around the picture: as far as the
/// growing of a level looks.
const RIM: usize = 2;

/// Spread the light of a picture as lens and film would. What the grains of a
/// film take up where it falls is limited; what is scattered on the way there is
/// not.
pub fn spread(px: &mut Vec<V3>, w: usize, h: usize, cam: &Camera, look: &Look) {
    let scattered = scattered(px, w, h, cam, look);
    if look.response == Response::Film {
        burnt::hold(px, w, h, burnt::FILM);
        let mut blur = (EMULSION / cam.sensor * w as f32).powi(2);
        while blur > 1e-2 {
            // One pass can blur by no more than this without ringing.
            let step = blur.min(0.5);
            *px = soften(px, w, h, step * 0.5);
            blur -= step;
        }
    }
    let Some(Scattered { kept, veil, glow, lamps, ghost }) = scattered else { return };
    par::chunks_mut(px, w, |y, row| {
        let line = glow.line(y as isize);
        // The glow of what is darker than the edges is less than nothing.
        row.iter_mut().enumerate().for_each(|(x, p)| *p = (*p * kept + veil + between(&line, x as isize)).max(V3::ZERO));
    });
    if let Some(ghost) = ghost {
        let tint = GHOST * look.ghost;
        par::chunks_mut(px, w, |y, row| {
            let line = ghost.line((h - 1 - y) as isize);
            row.iter_mut().enumerate().for_each(|(x, p)| *p = (*p + tint * between(&line, (w - 1 - x) as isize)).max(V3::ZERO));
        });
    }
    star::draw(px, w, cam, &lamps);
}

/// The share of light that is `kept` where it fell, and that which ends up
/// elsewhere: what is everywhere the same, and the rest at half the size of the
/// picture; lamps that are to have a star; and what ghosts are made of, the right
/// way up.
struct Scattered {
    kept: f32,
    veil: V3,
    glow: Level,
    lamps: Vec<Lamp>,
    ghost: Option<Level>,
}

fn scattered(px: &[V3], w: usize, h: usize, cam: &Camera, look: &Look) -> Option<Scattered> {
    let lost = look.bloom * SCATTER;
    if lost <= 0.0 && look.halation <= 0.0 && look.ghost <= 0.0 || w.min(h) < 8 {
        return None;
    }
    let around = Around::new(px, w, h);
    let edges = around.mean;
    let mut levels = vec![half(px, [w, h], 0, 1, &around)];
    while let Some(l) = levels.last().filter(|l| l.w.min(l.h) > 5) {
        levels.push(half(&l.px, [l.w, l.h], RIM, 1 << levels.len(), &around));
    }
    let n = levels.len();
    // What would go further than the coarsest level reaches stays there.
    let finer = (w as f32 / WIDTH).log2();
    let mut octaves: Vec<f32> = (0..n).map(|i| FALLOFF.powf(i as f32 - finer) * (1.0 - FALLOFF) * lost).collect();
    octaves[n - 1] /= 1.0 - FALLOFF;
    let kept = 1.0 - octaves.iter().sum::<f32>();
    let mut weight: Vec<V3> = octaves.into_iter().map(V3::splat).collect();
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
    let glow = sum?;
    let lamps = levels.get(4).map_or_else(Vec::new, |wide| star::lamps(px, w, cam, |x, y| (wide.px[wide.at(x >> 5, y >> 5)] + edges).luma()));
    let mut veil = edges * weight.iter().copied().fold(V3::ZERO, |s, k| s + k);
    let ghost = (look.ghost > 0.0).then(|| blurred(&levels, GHOST_BLUR * w as f32));
    veil += edges * GHOST * look.ghost;
    Some(Scattered { kept, veil, glow, lamps, ghost })
}

/// The first of the levels, blurred by about so many pixels of the picture.
fn blurred(levels: &[Level], pixels: f32) -> Level {
    let at = ((pixels.max(2.0).log2().round() as usize) - 1).min(levels.len() - 1);
    let coarse = &levels[at];
    let mut px = coarse.px.clone();
    for i in (0..at).rev() {
        let (from, to) = (&levels[i + 1], &levels[i]);
        px = Level { px, w: from.w, h: from.h }.grown(to.w, to.h);
    }
    Level { px, w: levels[0].w, h: levels[0].h }
}

/// One step of the pyramid: a picture of `w` by `h` texels in a `RIM`.
struct Level {
    px: Vec<V3>,
    w: usize,
    h: usize,
}

/// Half the size of a picture in a rim, through a 4x4 binomial filter: wide
/// enough that a small lamp does not flicker as it moves. The first one, which
/// has no rim, is counted from the mean of what lies `around`. A texel of `px` is
/// `size` pixels wide.
fn half(px: &[V3], [w, h]: [usize; 2], rim: usize, size: usize, around: &Around) -> Level {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let (across, down) = (w + 2 * rim, h + 2 * rim);
    // The first of the four texels under one of the new ones.
    let first = |i: usize| (i as isize - RIM as isize) * 2 - 1 + rim as isize;
    const TAPS: [f32; 4] = [0.125, 0.375, 0.375, 0.125];
    let zero = if rim == 0 { around.mean } else { V3::ZERO };
    let mut out = vec![V3::ZERO; (nw + 2 * RIM) * (nh + 2 * RIM)];
    par::chunks_mut(&mut out, nw + 2 * RIM, |y, row| {
        let mut tall = vec![V3::ZERO; across];
        for (j, k) in TAPS.iter().enumerate() {
            // Only the picture itself has nothing beyond its last line.
            let line = usize::try_from(first(y) + j as isize).unwrap_or(0).min(down - 1);
            tall.iter_mut().zip(&px[line * across..]).for_each(|(t, p)| *t += (*p - zero) * *k);
        }
        let beside = |i: usize, n: usize| i < RIM || i >= n + RIM;
        let middle = |i: usize| (i as f32 - RIM as f32 + 0.5) * (2 * size) as f32;
        for (x, o) in row.iter_mut().enumerate() {
            *o = if beside(x, nw) || beside(y, nh) {
                around.at(middle(x), middle(y)) - around.mean
            } else {
                let at = |i: usize| tall[usize::try_from(first(x) + i as isize).unwrap_or(0).min(across - 1)];
                (at(0) + at(3)) * TAPS[0] + (at(1) + at(2)) * TAPS[1]
            };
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

    /// A flame in the dark does not light the frame of its picture.
    #[test]
    fn the_glow_of_a_lamp_ends_before_the_edges() {
        let (w, h) = (320usize, 180usize);
        let mut px = vec![V3::ZERO; w * h];
        for y in 70..110 {
            px[y * w + 155..][..10].fill(V3::splat(1e4));
        }
        spread(&mut px, w, h, &Camera { sensor: 6000.0, ..Camera::default() }, &Look { halation: 0.0, bloom: 1.0, ..Look::default() });
        let at = |x: usize| px[90 * w + x].y;
        let row: Vec<f32> = [0, 2, 8, 20, 40].map(at).to_vec();
        assert!(row.windows(2).all(|p| p[0] <= p[1] * 1.02), "{row:?}");
    }

    /// However large a picture is made, a lamp in it has the same glow around it.
    #[test]
    fn a_glow_is_as_wide_and_bright_in_a_large_picture() {
        let glow = |size: usize| {
            let (w, h) = (320 * size, 180 * size);
            let mut px = vec![V3::ZERO; w * h];
            let lit = |x: usize, y: usize| (150..154).contains(&(x / size)) && (80..88).contains(&(y / size));
            (0..w * h).filter(|i| lit(i % w, i / w)).for_each(|i| px[i] = V3::splat(900.0));
            spread(&mut px, w, h, &Camera { sensor: 6000.0, ..Camera::default() }, &Look { halation: 0.0, bloom: 1.0, ..Look::default() });
            [6, 12, 25, 50].map(|away| {
                let block = (0..size * size).map(|i| px[(84 * size + i / size) * w + (154 + away) * size + i % size].y);
                block.sum::<f32>() / (size * size) as f32
            })
        };
        let (small, large) = (glow(1), glow(4));
        for (s, l) in small.iter().zip(large) {
            assert!((l / s - 1.0).abs() < 0.15, "{small:?} {large:?}");
        }
    }

    /// Nor does a red thing that is cut off by one edge redden the others.
    #[test]
    fn what_ends_at_one_edge_does_not_shine_in_from_all() {
        let (w, h) = (320usize, 180usize);
        let mut px = vec![V3::splat(0.002); w * h];
        for y in 100..h {
            px[y * w + 120..][..160].fill(v3(3.0, 0.1, 0.05));
        }
        spread(&mut px, w, h, &Camera { sensor: 6000.0, ..Camera::default() }, &Look { halation: 0.0, bloom: 3.0, ghost: 1.0, ..Look::default() });
        let of = |x: usize, y: usize| px[y * w + x].x;
        for (rim, within) in [((0, 90), (12, 90)), ((160, 0), (160, 12)), ((0, 0), (9, 9))] {
            let (rim, within) = (of(rim.0, rim.1), of(within.0, within.1));
            assert!(rim < 1.05 * within, "{rim} at the edge, {within} further in");
        }
    }

    /// A lamp at one side of the middle has its ghost at the other, as far away
    /// and as large, and nowhere else.
    #[test]
    fn ghosts_are_upside_down() {
        let (w, h) = (320usize, 180usize);
        let look = Look { halation: 0.0, bloom: 0.0, ghost: 1.0, ..Look::default() };
        let mut px = vec![V3::ZERO; w * h];
        for y in 40..60 {
            px[y * w + 90..][..10].fill(V3::splat(1e4));
        }
        spread(&mut px, w, h, &Camera { sensor: 6000.0, ..Camera::default() }, &look);
        let at = |x: usize, y: usize| px[y * w + x].y / (1e4 * GHOST.y);
        println!("{} {} {} {}", at(225, 130), at(225, 45), at(95, 130), at(225, 160));
        assert!((0.8..1.1).contains(&at(225, 130)));
        assert!([at(225, 45), at(95, 130), at(225, 160)].iter().all(|k| k.abs() < 0.01));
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
