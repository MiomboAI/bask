//! From light on the film to a finished picture.
//!
//! `optics` and `glare` are what lens and film base do to the light, `sensor`
//! is what photosites see of it, `burnt` and `grain` are the texture of either,
//! `print` is the response, `crisp` what a camera makes of its own picture after that.

mod around;
mod burnt;
mod crisp;
mod glare;
mod grain;
mod lines;
mod optics;
mod print;
mod sensor;
mod star;

pub use print::{tone, tones};

use crate::expose::Exposure;
use em_base::{hash, par, Fx8, Ix8, V3x8, LANES, V3};
use em_scene::{Camera, Look, Response};
use grain::Grain;
use print::Print;
use sensor::Sensor;
use std::borrow::Cow;

/// The picture as sRGB code values in [0, 1]. `frame` renews the grain. Light that is given away
/// is changed where it lies.
pub fn develop<'a>(light: impl Into<Cow<'a, [V3]>>, w: usize, h: usize, e: &Exposure, cam: &Camera, look: &Look, frame: u32) -> Vec<V3> {
    let mut px = light.into().into_owned();
    finish(&mut px, w, h, e, cam, look, frame);
    px
}

fn finish(px: &mut [V3], w: usize, h: usize, e: &Exposure, cam: &Camera, look: &Look, frame: u32) {
    let scale = e.scale * 2f32.powf(look.ev);
    optics::fringe(px, w, h, cam, e.balance * scale);
    glare::spread(px, w, h, cam, look);
    let (grain, print) = (Grain::new(cam, look, w, frame, scale), Print::new(look, e.paper));
    let corners = optics::Corners::new(cam, look);
    match look.response {
        Response::Film => {
            let columns = Fx8::from_array(std::array::from_fn(|l| l as f32 + 0.5));
            lines::eights(px, w, |y| grain.from(y, w), |noise, y, line| {
                // What `Corners::darken` does for a sensor, but for the last digits.
                let v = (y as f32 + 0.5 - h as f32 * 0.5) * 2.0 / w as f32;
                for (g, c) in line.iter_mut().enumerate() {
                    let u = (columns + (g * LANES) as f32) * (2.0 / w as f32) - 1.0;
                    *c = *c * corners.at(u * u + v * v);
                }
                print.expose(line);
                if let Some(noise) = noise {
                    noise.grow(line);
                }
                print.show(line);
            });
        }
        Response::Sensor => {
            let sensor = Sensor::new(e.balance);
            sensor.count(px, w, h, &grain, |y, line| {
                // In a dark corner it takes more light to fill a photosite.
                corners.darken(line, y, [w, h]);
                line.iter_mut().for_each(|c| *c += print.veil);
            });
            lines::eights(px, w, |_| (), |_, _, line| {
                line.iter_mut().for_each(|c| *c = sensor.told(*c));
                print.expose(line);
                print.show(line);
            });
        }
    }
    crisp::sharpen(px, w, look.sharpen * cam.make.crisp);
}

/// Darken a finished picture towards black, evenly to the eye.
pub fn fade(px: &mut [V3], k: f32) {
    if k < 1.0 {
        px.iter_mut().for_each(|p| *p = *p * k);
    }
}

/// Code values to bytes. A code of noise, renewed every frame, takes the
/// place of the steps that smooth gradients would show.
pub fn to_bytes(px: &[V3], frame: u32) -> Vec<u8> {
    let mut out = vec![0u8; px.len() * 3];
    const N: usize = 1 << 14;
    let pack = |part: usize, bytes: &mut [u8]| {
        let steps = Ix8::from_array(std::array::from_fn(|l| l as i32));
        for (g, out) in bytes.chunks_mut(LANES * 3).enumerate() {
            let first = part * N + g * LANES;
            let key = Ix8::splat(hash::combine(frame, 0x6469_7468) as i32);
            let h = hash::mix8((steps + Ix8::splat(first as i32)) ^ key);
            // One draw for all channels: noise in brightness, not in colour.
            let noise = (h.shr::<16>() + (h & Ix8::splat(0xffff))).to_float() * (1.0 / 65_536.0);
            let c = V3x8::load(&px[first..]) * 255.0 + V3x8::gray(noise - 0.5);
            let code = |v: Fx8| v.clamp(0.0, 255.0).to_int();
            (code(c.x) | code(c.y).shl::<8>() | code(c.z).shl::<16>()).store24(out);
        }
    };
    if px.len() <= N || par::threads() <= 1 {
        out.chunks_mut(N * 3).enumerate().for_each(|(part, bytes)| pack(part, bytes));
    } else {
        par::chunks_mut(&mut out, N * 3, pack);
    }
    out
}

/// Code values to 16 bits, little-endian, 256 to each of the 8-bit codes, as
/// video tools count: deep enough to do without noise.
pub fn to_words(px: &[V3]) -> Vec<u8> {
    let mut out = vec![0u8; px.len() * 6];
    const N: usize = 1 << 14;
    let pack = |part: usize, bytes: &mut [u8]| {
        for (out, px) in bytes.chunks_mut(LANES * 6).zip(px[part * N..].chunks(LANES)) {
            let c = V3x8::load(px);
            let code = |v: Fx8| (v.saturate() * (255.0 * 256.0) + 0.5).to_int();
            let (two, third) = ((code(c.x) | code(c.y).shl::<16>()).to_array(), code(c.z).to_array());
            for (out, (two, third)) in out.chunks_exact_mut(6).zip(two.into_iter().zip(third)) {
                out[..4].copy_from_slice(&two.to_le_bytes());
                out[4..].copy_from_slice(&third.to_le_bytes()[..2]);
            }
        }
    };
    if px.len() <= N || par::threads() <= 1 {
        out.chunks_mut(N * 6).enumerate().for_each(|(part, bytes)| pack(part, bytes));
    } else {
        par::chunks_mut(&mut out, N * 6, pack);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expose::Paper;
    use em_base::v3;

    #[test]
    fn dither_keeps_the_mean() {
        let px = vec![v3(0.1003, 0.5, 0.9); 80_000];
        let b = to_bytes(&px, 3);
        for (k, want) in [0.1003, 0.5, 0.9].into_iter().enumerate() {
            let mean = b.iter().skip(k).step_by(3).map(|b| *b as f64).sum::<f64>() / 80_000.0;
            assert!((mean - want * 255.0).abs() < 0.02, "{mean} for {}", want * 255.0);
        }
    }

    /// Two bytes for each of the three colours, the lower one first, however many pixels there are.
    #[test]
    fn words_are_deep_and_in_order() {
        for n in [1, 8, 21] {
            let of = |i: usize| v3(i as f32 / 21.0, 0.5, if i % 2 == 0 { 1.5 } else { -0.5 });
            let words = to_words(&(0..n).map(of).collect::<Vec<_>>());
            let word = |i: usize, c: usize| u16::from_le_bytes([words[i * 6 + c * 2], words[i * 6 + c * 2 + 1]]) as f32;
            assert_eq!(words.len(), n * 6);
            assert!((0..n).all(|i| (0..3).all(|c| (word(i, c) - 65_280.0 * of(i)[c].clamp(0.0, 1.0)).abs() <= 0.5)), "{n}: {words:?}");
        }
    }

    /// Whether light is lent or given away and however many threads there are, the picture is the
    /// same, also where the lines end in the middle of eight pixels.
    #[test]
    fn a_picture_is_the_same_whoever_makes_it() {
        let (w, h) = (203, 117);
        let mut light: Vec<V3> = (0..w * h).map(|i| v3(0.3, 0.2, 0.1) * (1.0 + (i % w / 9 + i / w / 7) as f32 % 3.0)).collect();
        light[60 * w + 90..][..9].fill(V3::splat(900.0));
        let e = Exposure { scale: 0.7, balance: v3(0.9, 1.0, 1.2), paper: Paper { grade: 1.2, middle: -0.3, ends: [0.02, 0.97] } };
        for response in [Response::Film, Response::Sensor] {
            let look = Look { response, grain: 0.4, ..Look::default() };
            let many = develop(&light, w, h, &e, &Camera::default(), &look, 3);
            // Loops inside of one that has all threads at work have one each.
            let each = par::map(par::threads(), |_| develop(light.clone(), w, h, &e, &Camera::default(), &look, 3));
            assert!(each.iter().all(|one| *one == many), "{response:?}");
        }
    }

    #[test]
    fn compensation_is_in_stops() {
        let print = |light: f32, ev: f32| {
            let e = Exposure { scale: 0.7, balance: V3::ONE, paper: Paper::default() };
            develop(&[V3::splat(light); 64], 8, 8, &e, &Camera::default(), &Look { ev, ..Look::default() }, 0)[27].y
        };
        assert!((print(0.4, -1.0) - print(0.2, 0.0)).abs() < 1e-5 && print(0.2, 1.0) > print(0.2, 0.0));
    }

    /// Dark ground that is not black has been seen by the sensor, and that shows: it is as
    /// noisy as anything so dark.
    #[test]
    fn a_lifted_black_has_noise() {
        let (w, h) = (256, 128);
        let e = Exposure { scale: 1.0, balance: V3::ONE, paper: Paper::default() };
        let shown = |light: f32, black: f32| {
            let look = Look { response: em_scene::Response::Sensor, black: V3::splat(black), paper: V3::ONE, grain: 0.3, bloom: 0.0, vignette: 0.0, ..Look::default() };
            let px = develop(&vec![V3::splat(light); w * h], w, h, &e, &Camera::default(), &look, 0);
            let mean = px.iter().map(|p| p.y).sum::<f32>() / px.len() as f32;
            (mean * 255.0, (px.iter().map(|p| (p.y - mean).powi(2)).sum::<f32>() / px.len() as f32).sqrt() * 255.0)
        };
        // 18 of 255, from nothing but the black of the look, and from light.
        let (lifted, seen) = (shown(0.0, 0.006), shown(0.0125, 0.0));
        assert!((lifted.0 - 18.0).abs() < 1.0 && (lifted.0 - seen.0).abs() < 1.0, "{lifted:?} {seen:?}");
        assert!((lifted.1 / seen.1 - 1.0).abs() < 0.1 && lifted.1 > 0.5, "{lifted:?} {seen:?}");
    }

    /// On film as on a sensor one side of the picture is as dark as the other, to the last pixel.
    #[test]
    fn corners_are_alike() {
        let (w, h) = (61, 34);
        let (e, cam) = (Exposure { scale: 1.0, balance: V3::ONE, paper: Paper::default() }, Camera { focal: 24.0, fstop: 8.0, ..Camera::default() });
        for response in [Response::Film, Response::Sensor] {
            let look = Look { response, grain: 0.0, vignette: 1.0, bloom: 0.0, halation: 0.0, ..Look::default() };
            let px = develop(vec![V3::splat(0.18); w * h], w, h, &e, &cam, &look, 0);
            let at = |x: usize, y: usize| px[y * w + x].y;
            for (x, y) in (0..h / 2).flat_map(|y| (0..w / 2).map(move |x| (x, y))) {
                let four = [at(x, y), at(w - 1 - x, y), at(x, h - 1 - y), at(w - 1 - x, h - 1 - y)];
                assert!(four.iter().all(|c| (c - four[0]).abs() < 1e-5), "{response:?}, {x},{y}: {four:?}");
            }
            assert!(at(0, 0) < 0.8 * at(w / 2, h / 2), "{response:?}");
        }
    }

    #[test]
    fn corners_darken_with_wide_lenses() {
        let (w, h) = (64, 36);
        let look = Look { grain: 0.0, vignette: 1.0, bloom: 0.0, halation: 0.0, ..Look::default() };
        let light = vec![V3::splat(0.18); w * h];
        let e = Exposure { scale: 1.0, balance: V3::ONE, paper: Paper::default() };
        let corner = |focal: f32| develop(&light, w, h, &e, &Camera { focal, fstop: 8.0, ..Camera::default() }, &look, 0)[0].y;
        let (wide, long) = (corner(24.0), corner(200.0));
        assert!(wide < long - 0.1 && (long - tone(V3::splat(0.18), &look, Paper::default(), V3::ONE).y).abs() < 0.01, "{wide} {long}");
    }
}
