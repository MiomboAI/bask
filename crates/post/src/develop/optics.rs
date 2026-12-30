//! What the lens does to the picture as a whole: corners darken and colours
//! part towards the sides.

use super::lines::{self, Line};
use em_base::{Fx8, V3x8, LANES, V3};
use em_scene::{Camera, Look};
use std::array::from_fn;

/// How much larger than the green image an ordinary lens makes the red and
/// the blue one.
const RED: f32 = 0.0004;
const BLUE: f32 = -0.0005;

/// The light on the film times `gain`, red and blue enlarged and moved aside as the
/// lens does.
pub fn fringe(px: &mut [V3], w: usize, h: usize, cam: &Camera, gain: V3) {
    // Where a pixel's colour came from, as the pixels to mix: `c` is the middle of the
    // picture, `n` its size, `e` the enlargement and `off` the way aside.
    let from = |i: usize, n: usize, e: f32, off: f32| {
        let c = n as f32 * 0.5;
        let x = (i as f32 - ((i as f32 + 0.5 - c) * e + off * w as f32 * 0.5) * cam.flaws).clamp(0.0, n as f32 - 1.0);
        (x as usize, (x as usize + 1).min(n - 1), x.fract())
    };
    let make = &cam.make;
    let parts = [(RED * make.lateral[0], make.aside[0]), (BLUE * make.lateral[1], make.aside[1])];
    let down = parts.map(|(e, [_, up])| (0..h).map(|y| from(y, h, e, -up)).collect::<Vec<_>>());
    let across = parts.map(|(e, [side, _])| (0..w).step_by(LANES).map(|x| Eight::new(|l| from((x + l).min(w - 1), w, e, side))).collect::<Vec<_>>());
    let reach = down.iter().flat_map(|d| d.iter().enumerate()).map(|(y, d)| y.abs_diff(d.0).max(y.abs_diff(d.1))).max();
    let gain = V3x8::splat(gain);
    lines::change(px, w, reach.unwrap_or(0), || (), |_, y, old, line| {
        let [red, blue] = [&down[0][y], &down[1][y]].map(|(a, b, t)| (old.line(*a), old.line(*b), *t));
        let own = old.line(y);
        for (g, out) in line.chunks_mut(LANES).enumerate() {
            let c = V3x8 {
                x: across[0][g].of(red, |c| c.x),
                y: own.at((g * LANES) as isize).y,
                z: across[1][g].of(blue, |c| c.z),
            };
            (c * gain).store(out);
        }
    });
}

/// Where eight pixels of a line find one of their colours: two pixels for each, and how far it is
/// from the first to the second.
struct Eight {
    first: [u32; LANES],
    second: [u32; LANES],
    t: Fx8,
    /// Do the first ones lie side by side, and the second ones next to them? Most do.
    run: bool,
}

impl Eight {
    fn new(from: impl Fn(usize) -> (usize, usize, f32)) -> Eight {
        let all: [_; LANES] = from_fn(from);
        let (first, second) = (all.map(|p| p.0 as u32), all.map(|p| p.1 as u32));
        let run = (0..LANES).all(|l| first[l] == first[0] + l as u32 && second[l] == first[l] + 1);
        Eight { first, second, t: Fx8::from_array(all.map(|p| p.2)), run }
    }

    /// One `colour` out of two lines, between which it is so far from the first to the second.
    #[inline(always)]
    fn of(&self, (a, b, t): (&Line, &Line, f32), colour: impl Fn(V3x8) -> Fx8) -> Fx8 {
        let mix = |line: &Line| {
            let from = self.first[0] as isize;
            let [i, j] = if self.run { [line.at(from), line.at(from + 1)] } else { [line.of(&self.first), line.of(&self.second)] };
            let (i, j) = (colour(i), colour(j));
            i + (j - i) * self.t
        };
        let (a, b) = (mix(a), mix(b));
        a + (b - a) * t
    }
}

/// Darkening towards the corners: cos^4 of the angle to the axis, and what
/// the barrel cuts off the pupil.
pub struct Corners {
    /// Squared tangent at the side edge of the picture.
    slope: f32,
    /// Light the barrel hides at the side edge, as a share that grows about
    /// linearly with the distance from the middle.
    hidden: f32,
    amount: f32,
}

impl Corners {
    pub fn new(cam: &Camera, look: &Look) -> Corners {
        Corners { slope: cam.half_width().powi(2), hidden: 1.0 - cam.open_share(1.0), amount: look.vignette }
    }

    /// The light of line `y` of a picture of `w` by `h` pixels as it falls on a sensor.
    pub fn darken(&self, line: &mut [V3x8], y: usize, [w, h]: [usize; 2]) {
        let steps = Fx8::from_array(from_fn(|l| l as f32));
        let along = |i: Fx8, n: usize| (i + 0.5 - n as f32 * 0.5) * 2.0 / w as f32;
        let v = along(Fx8::splat(y as f32), h);
        for (g, c) in line.iter_mut().enumerate() {
            let u = along(steps + (g * LANES) as f32, w);
            *c = *c * self.at(u * u + v * v);
        }
    }

    /// Light left at squared distance `r2`, in half-widths.
    #[inline(always)]
    pub fn at(&self, r2: Fx8) -> Fx8 {
        let cos2 = Fx8::one() / (r2 * self.slope + 1.0);
        let full = cos2 * cos2 * (Fx8::one() - r2.sqrt() * self.hidden);
        Fx8::splat(self.amount).mix(Fx8::one(), full)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_part_outwards_and_stay_in_the_middle() {
        let (w, h) = (1920, 8);
        // Two white lines, one in the middle and one near the right edge.
        let mut out = vec![V3::ZERO; w * h];
        for y in 0..h {
            out[y * w + 960] = V3::ONE;
            out[y * w + 1800] = V3::ONE;
        }
        fringe(&mut out, w, h, &Camera::default(), V3::ONE);
        let centre = |lo: usize, c: fn(V3) -> f32| {
            let v = |x: usize| c(out[4 * w + x]);
            (lo..lo + 40).map(|x| x as f32 * v(x)).sum::<f32>() / (lo..lo + 40).map(v).sum::<f32>()
        };
        assert!((centre(940, |p| p.x) - 960.0).abs() < 0.01);
        let (r, b) = (centre(1780, |p| p.x) - 1800.0, centre(1780, |p| p.z) - 1800.0);
        assert!((0.25..0.45).contains(&r) && (-0.55..-0.3).contains(&b), "{r} {b}");
    }

    /// Where brightness grows evenly, a colour tells from where it came: from as far aside as the
    /// lens is flawed, but never from beyond the edge, and with pixels of the picture alone.
    #[test]
    fn every_pixel_has_its_colours_from_where_the_lens_puts_them() {
        let cam = Camera { flaws: 40.0, ..Camera::default() };
        for (w, h) in [(3, 5), (75, 38), (160, 9)] {
            let of = |x: f32, y: f32| V3::splat(1.0 + x + 1000.0 * y);
            let mut px: Vec<V3> = (0..w * h).map(|i| of((i % w) as f32, (i / w) as f32)).collect();
            fringe(&mut px, w, h, &cam, V3::splat(0.5));
            let make = &cam.make;
            let parts = [(RED * make.lateral[0], make.aside[0]), (BLUE * make.lateral[1], make.aside[1])];
            for (i, p) in px.iter().enumerate() {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let [red, blue] = parts.map(|(larger, [side, up])| {
                    let from = |x: f32, n: usize, off: f32| (x - ((x + 0.5 - n as f32 * 0.5) * larger + off * w as f32 * 0.5) * cam.flaws).clamp(0.0, n as f32 - 1.0);
                    of(from(x, w, side), from(y, h, -up)).x * 0.5
                });
                let want = V3::new(red, of(x, y).y * 0.5, blue);
                assert!((*p - want).len() < 1e-3 * want.len(), "{p:?} instead of {want:?} at {x},{y} of {w}x{h}");
            }
        }
    }
}
