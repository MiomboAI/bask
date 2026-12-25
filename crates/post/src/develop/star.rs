//! Stars around lamps: light bent at the straight edges of the iris. They
//! show when the lens is stopped down, where the blades cut a polygon, and
//! only around lights far brighter than the rest of the picture.

use em_base::{hash, v3, V3};
use em_scene::Camera;
use std::f32::consts::{PI, TAU};

/// Light that one straight edge of a nine-bladed iris throws into its spike:
/// 0.0114 x wavelength x f-number / x^2 per unit of way on the film, for a
/// wavelength of 0.55 um and `x` in half-widths of a 36 mm film.
const EDGE: f32 = 3.5e-7;
/// Scene-linear light above which a pixel is a lamp, and the faintest spike
/// worth drawing.
const LAMP: f32 = 24.0;
const FAINT: f32 = 0.002;
/// Red is bent further than blue.
const BEND: V3 = v3(1.18, 1.0, 0.82);

/// Add stars to `out`, a `w` by `h` picture, for the lamps in `light`;
/// `around` tells how bright the neighbourhood of a pixel is.
pub fn draw(out: &mut [V3], light: &[V3], w: usize, h: usize, cam: &Camera, around: impl Fn(usize, usize) -> f32) {
    // Curved blades hide their edges until about f/8.
    let straight = (cam.fstop / 8.0).log2().min(1.0);
    if straight <= 0.0 || cam.blades < 3 {
        return;
    }
    // An edge throws light to both sides, so an even number of blades has
    // its spikes in common.
    let spikes = if cam.blades % 2 == 0 { cam.blades } else { cam.blades * 2 };
    let each = EDGE * straight * cam.fstop * (36.0 / cam.sensor) * w as f32 * 0.5;
    for y in 0..h {
        for x in 0..w {
            let l = light[y * w + x];
            // Lamps are small: whatever fills its surroundings is a window.
            let excess = l.luma() - LAMP - 4.0 * around(x, y);
            if excess <= 0.0 {
                continue;
            }
            let lamp = l * (excess / l.luma());
            for i in 0..spikes {
                let (s, c) = (i as f32 / spikes as f32 * TAU + 0.5 * PI / cam.blades as f32 + 0.2).sin_cos();
                // Blades are never quite alike.
                let lamp = lamp * (each * (0.6 + 0.8 * hash::unit(hash::combine(i % cam.blades, 0x7374))));
                let mut r = 0.0;
                loop {
                    r += 1.0;
                    let add = lamp * BEND * (1.0 / (r * r + 1.0));
                    if add.max_comp() < FAINT || r > w as f32 {
                        break;
                    }
                    splat(out, w, h, x as f32 + c * r, y as f32 + s * r, add);
                }
            }
        }
    }
}

/// Share light among the four pixels around a point.
fn splat(out: &mut [V3], w: usize, h: usize, x: f32, y: f32, light: V3) {
    let (x0, y0) = (x.floor(), y.floor());
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let (px, py) = (x0 + dx, y0 + dy);
        if px >= 0.0 && py >= 0.0 && px < w as f32 && py < h as f32 {
            let k = (1.0 - (x - px).abs()) * (1.0 - (y - py).abs());
            out[py as usize * w + px as usize] += light * k;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_need_a_small_stop_and_a_lamp() {
        let (w, h) = (200, 120);
        let lit = |fstop: f32, lamp: f32| {
            let mut px = vec![V3::splat(0.2); w * h];
            px[60 * w + 100] = V3::splat(lamp);
            let mut out = vec![V3::ZERO; w * h];
            draw(&mut out, &px, w, h, &Camera { fstop, ..Camera::default() }, |_, _| 0.2);
            out.iter().map(|p| p.y).sum::<f32>()
        };
        assert_eq!(lit(2.8, 5000.0), 0.0);
        assert_eq!(lit(16.0, 5.0), 0.0);
        let star = lit(16.0, 5000.0);
        assert!(star > 5.0 && star < 5000.0 * 0.1, "{star}");
    }
}
