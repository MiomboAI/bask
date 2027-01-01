//! Stars around lamps: light bent at the straight edges of the iris. They
//! show when the lens is stopped down, where the blades cut a polygon, and
//! only around lights far brighter than the rest of the picture.

use em_base::{hash, par, v3, Fx8, V3x8, LANES, V3};
use em_scene::Camera;
use std::f32::consts::{PI, TAU};

/// Light that one straight edge of a nine-bladed iris throws into its spike:
/// 0.0114 x wavelength x f-number / x^2 per unit of way on the film, for a
/// wavelength of 0.55 um and `x` in half-widths of a 36 mm film.
const EDGE: f32 = 3.5e-7;
/// Scene-linear light, summed over all the pixels that a point shows in, above
/// which that is a lamp, and the faintest spike worth drawing.
const LAMP: f32 = 24.0;
const FAINT: f32 = 0.002;
/// Red is bent further than blue.
const BEND: V3 = v3(1.18, 1.0, 0.82);

/// A pixel with a lamp in it, and the light that makes its star.
pub struct Lamp {
    x: usize,
    y: usize,
    light: V3,
}

/// The lamps in a picture `w` pixels wide; `around` tells how bright the
/// neighbourhood is.
pub fn lamps(px: &[V3], w: usize, cam: &Camera, around: impl Fn(usize, usize) -> f32 + Sync) -> Vec<Lamp> {
    if straight(cam) <= 0.0 {
        return vec![];
    }
    let h = px.len() / w;
    let row = |y: usize| {
        // Together with the pixels beside it, or a lamp that moves from one to
        // the next would flash.
        let nine = |x: usize| {
            let near = |i: usize, n: usize| i.saturating_sub(1)..(i + 2).min(n);
            near(y, h).flat_map(|y| near(x, w).map(move |x| px[y * w + x].luma())).sum::<f32>()
        };
        let line = &px[y * w..][..w];
        let of = |x: usize| {
            // Lamps are small: whatever fills its surroundings is a window.
            let all = nine(x);
            let excess = if all > LAMP { all - LAMP - 36.0 * around(x, y) } else { 0.0 };
            (excess > 0.0).then(|| Lamp { x, y, light: line[x] * (excess / all) })
        };
        // Nearly everything in a picture is too dark for more than a glance.
        let bright = |(g, c): (usize, &[V3])| {
            let luma = (V3x8::load(c) * V3x8::splat(V3::LUMA)).total();
            luma.ge(Fx8::splat(0.03 * LAMP)).each().map(move |l| g * LANES + l)
        };
        line.chunks(LANES).enumerate().flat_map(bright).filter_map(of).collect::<Vec<_>>()
    };
    let rows = if px.len() < 32_768 || par::threads() <= 1 {
        (0..h).map(row).collect()
    } else {
        par::map(h, row)
    };
    rows.into_iter().flatten().collect()
}

/// How far the blades are from hiding their edges: they are curved, and make a
/// circle until about f/8.
fn straight(cam: &Camera) -> f32 {
    if cam.blades < 3 { 0.0 } else { (cam.fstop / 8.0).log2().clamp(0.0, 1.0) }
}

/// Draw the stars of `lamps` in a picture `w` pixels wide.
pub fn draw(px: &mut [V3], w: usize, cam: &Camera, lamps: &[Lamp]) {
    let size = [w, px.len() / w];
    // An edge throws light to both sides, so an even number of blades has
    // its spikes in common.
    let spikes = if cam.blades % 2 == 0 { cam.blades } else { cam.blades * 2 };
    let each = EDGE * straight(cam) * cam.fstop * (36.0 / cam.sensor) * w as f32 * 0.5;
    for lamp in lamps {
        for i in 0..spikes {
            let (s, c) = (i as f32 / spikes as f32 * TAU + 0.5 * PI / cam.blades as f32 + 0.2).sin_cos();
            // Blades are never quite alike.
            let light = lamp.light * BEND * (each * (0.6 + 0.8 * hash::unit(hash::combine(i % cam.blades, 0x7374))));
            let mut r = 0.0;
            loop {
                r += 1.0;
                let ray = light * (1.0 / (r * r + 1.0));
                if ray.max_comp() < FAINT || r > w as f32 {
                    break;
                }
                for (x, y, k) in near(lamp.x as f32 + c * r, lamp.y as f32 + s * r, size) {
                    px[y * w + x] += ray * k;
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
            let mut px = vec![V3::splat(0.2); w * h];
            px[60 * w + 100] = V3::splat(lamp);
            let before: f32 = px.iter().map(|p| p.y).sum();
            let cam = Camera { fstop, ..Camera::default() };
            let lamps = lamps(&px, w, &cam, |_, _| 0.2);
            draw(&mut px, w, &cam, &lamps);
            px.iter().map(|p| p.y).sum::<f32>() - before
        };
        assert_eq!(lit(2.8, 5000.0), 0.0);
        assert_eq!(lit(16.0, 5.0), 0.0);
        let star = lit(16.0, 5000.0);
        assert!(star > 5.0 && star < 5000.0 * 0.1, "{star}");
    }

    /// The light of a point is shared by the pixels around it.
    #[test]
    fn a_lamp_that_moves_keeps_its_star() {
        let (w, h) = (200, 120);
        let lit = |x: f32, y: f32| {
            let mut px = vec![V3::ZERO; w * h];
            near(x, y, [w, h]).for_each(|(x, y, k)| px[y * w + x] = V3::splat(60.0 * k));
            lamps(&px, w, &Camera { fstop: 16.0, ..Camera::default() }, |_, _| 0.0).iter().map(|l| l.light.y).sum::<f32>()
        };
        let all: Vec<f32> = (0..25).map(|i| lit(100.0 + 0.2 * (i % 5) as f32, 60.0 + 0.2 * (i / 5) as f32)).collect();
        let (least, most) = all.iter().fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
        assert!(least > 30.0 && most < 1.02 * least, "from {least} to {most}");
    }

    /// Wherever it stands, also at the very end of a line.
    #[test]
    fn no_lamp_is_overlooked() {
        let (w, h) = (45, 6);
        for (x, y) in [(0, 0), (7, 1), (8, 3), (40, 2), (44, 5)] {
            let mut px = vec![V3::ZERO; w * h];
            px[y * w + x] = V3::splat(100.0);
            let found = lamps(&px, w, &Camera { fstop: 16.0, ..Camera::default() }, |_, _| 0.0);
            assert!(found.iter().map(|l| (l.x, l.y)).eq([(x, y)]), "the one at {x},{y}");
        }
    }
}
