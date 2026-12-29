//! From light on the film to a finished picture.
//!
//! `optics` and `glare` are what lens and film base do to the light, `sensor`
//! is what photosites see of it, `burnt` and `grain` are the texture of either,
//! `print` is the response.

mod around;
mod burnt;
mod glare;
mod grain;
mod optics;
mod print;
mod sensor;
mod star;

pub use print::tone;

use crate::expose::Exposure;
use em_base::{hash, par, Fx8, Ix8, V3x8, LANES, V3};
use em_scene::{Camera, Look, Response};
use grain::Grain;
use print::Print;
use sensor::Sensor;

/// Lines developed in one go.
const ROWS: usize = 8;

/// The picture as sRGB code values in [0, 1]. `frame` renews the grain.
pub fn develop(light: &[V3], w: usize, h: usize, e: &Exposure, cam: &Camera, look: &Look, frame: u32) -> Vec<V3> {
    let scale = e.scale * 2f32.powf(look.ev);
    let mut px = optics::fringe(light, w, h, cam, e.balance * scale);
    glare::spread(&mut px, w, h, cam, look);
    let (grain, print) = (Grain::new(cam, look, w, frame, scale), Print::new(look, e.paper));
    let mut corners = optics::Corners::new(cam, look);
    let film = look.response == Response::Film;
    if !film {
        // In a dark corner it takes more light to fill a photosite.
        corners.darken(&mut px, w, h);
        corners = optics::Corners::even();
        if print.veil != V3::ZERO {
            par::chunks_mut(&mut px, w, |_, row| row.iter_mut().for_each(|p| *p += print.veil));
        }
        Sensor::new(e.balance).expose(&mut px, w, h, &grain);
    }
    let columns = Fx8::from_array(std::array::from_fn(|l| l as f32 + 0.5));
    let groups = w.div_ceil(LANES);
    par::chunks_mut(&mut px, w * ROWS, |part, lines| {
        let y0 = part * ROWS;
        let clumps = film.then(|| grain.block(y0, lines.len() / w, groups));
        for (j, row) in lines.chunks_exact_mut(w).enumerate() {
            let v = ((y0 + j) as f32 + 0.5 - h as f32 * 0.5) * 2.0 / w as f32;
            for (g, out) in row.chunks_mut(LANES).enumerate() {
                let u = (columns + (g * LANES) as f32) * (2.0 / w as f32) - 1.0;
                let c = V3x8::from_lanes(|l| out[l.min(out.len() - 1)]) * corners.at(u * u + v * v);
                let mut stops = print.expose(c);
                if let Some(clumps) = &clumps {
                    stops += grain.at(stops, clumps[j * groups + g]);
                }
                let c = print.show(stops).to_lanes();
                out.iter_mut().zip(c).for_each(|(o, c)| *o = c);
            }
        }
    });
    px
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
    par::chunks_mut(&mut out, N * 3, |part, bytes| {
        let steps = Ix8::from_array(std::array::from_fn(|l| l as i32));
        for (g, out) in bytes.chunks_mut(LANES * 3).enumerate() {
            let first = part * N + g * LANES;
            let key = Ix8::splat(hash::combine(frame, 0x6469_7468) as i32);
            let h = hash::mix8((steps + Ix8::splat(first as i32)) ^ key);
            // One draw for all channels: noise in brightness, not in colour.
            let noise = (h.shr::<16>() + (h & Ix8::splat(0xffff))).to_float() * (1.0 / 65_536.0);
            let c = V3x8::from_lanes(|l| px[(first + l).min(px.len() - 1)]) * 255.0 + V3x8::gray(noise - 0.5);
            let code = |v: Fx8| v.clamp(0.0, 255.0).to_int().to_array();
            let c = [code(c.x), code(c.y), code(c.z)];
            out.iter_mut().enumerate().for_each(|(i, o)| *o = c[i % 3][i / 3] as u8);
        }
    });
    out
}

/// Code values to 16 bits, little-endian, 256 to each of the 8-bit codes, as
/// video tools count: deep enough to do without noise.
pub fn to_words(px: &[V3]) -> Vec<u8> {
    let mut out = vec![0u8; px.len() * 6];
    const N: usize = 1 << 14;
    par::chunks_mut(&mut out, N * 6, |part, bytes| {
        for (b, p) in bytes.chunks_exact_mut(6).zip(&px[part * N..]) {
            for (b, v) in b.chunks_exact_mut(2).zip(p.to_array()) {
                b.copy_from_slice(&((v.clamp(0.0, 1.0) * (255.0 * 256.0) + 0.5) as u16).to_le_bytes());
            }
        }
    });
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
