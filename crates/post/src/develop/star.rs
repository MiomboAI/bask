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

/// Draw stars for the lamps in a picture of `w` by `h`. `light` is what it shows
/// at a pixel, `around` how bright the neighbourhood is, and `add` takes the
/// light of the stars.
pub fn draw([w, h]: [usize; 2], cam: &Camera, light: impl Fn(usize, usize) -> V3, around: impl Fn(usize, usize) -> f32, mut add: impl FnMut(usize, usize, V3)) {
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
            let l = light(x, y);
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
                    let ray = lamp * BEND * (1.0 / (r * r + 1.0));
                    if ray.max_comp() < FAINT || r > w as f32 {
                        break;
                    }
                    for (x, y, k) in near(x as f32 + c * r, y as f32 + s * r, [w, h]) {
                        add(x, y, ray * k);
                    }
                }
            }
        }
    }
}

/// The pixels around a point, of the four those that are in the picture, and
/// the share of its light that each gets.
fn near(x: f32, y: f32, [w, h]: [usize; 2]) -> impl Iterator<Item = (usize, usize, f32)> {
    let four = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(dx, dy)| (x.floor() + dx, y.floor() + dy));
    let within = move |(px, py): &(f32, f32)| *px >= 0.0 && *py >= 0.0 && *px < w as f32 && *py < h as f32;
    four.into_iter().filter(within).map(move |(px, py)| (px as usize, py as usize, (1.0 - (x - px).abs()) * (1.0 - (y - py).abs())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_need_a_small_stop_and_a_lamp() {
        let (w, h) = (200, 120);
        let lit = |fstop: f32, lamp: f32| {
            let light = |x: usize, y: usize| V3::splat(if (x, y) == (100, 60) { lamp } else { 0.2 });
            let mut sum = 0.0;
            draw([w, h], &Camera { fstop, ..Camera::default() }, light, |_, _| 0.2, |_, _, l| sum += l.y);
            sum
        };
        assert_eq!(lit(2.8, 5000.0), 0.0);
        assert_eq!(lit(16.0, 5.0), 0.0);
        let star = lit(16.0, 5000.0);
        assert!(star > 5.0 && star < 5000.0 * 0.1, "{star}");
    }
}
