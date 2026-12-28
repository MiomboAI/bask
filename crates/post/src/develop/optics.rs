//! What the lens does to the picture as a whole: corners darken and colours
//! part towards the sides.

use em_base::{par, v3, Fx8, V3};
use em_scene::{Camera, Look};

/// How much larger than the green image an ordinary lens makes the red and
/// the blue one.
const RED: f32 = 0.0004;
const BLUE: f32 = -0.0005;

/// The light on the film times `gain`, red and blue enlarged and moved aside as the
/// lens does.
pub fn fringe(light: &[V3], w: usize, h: usize, cam: &Camera, gain: V3) -> Vec<V3> {
    let mut out = vec![V3::ZERO; light.len()];
    // Where a pixel's colour came from, as the pixels to mix: `c` is the middle of the
    // picture, `n` its size, `e` the enlargement and `off` the way aside.
    let from = |i: usize, n: usize, e: f32, off: f32| {
        let c = n as f32 * 0.5;
        let x = (i as f32 - ((i as f32 + 0.5 - c) * e + off * w as f32 * 0.5) * cam.flaws).clamp(0.0, n as f32 - 1.0);
        (x as usize, (x as usize + 1).min(n - 1), x.fract())
    };
    let make = &cam.make;
    let parts = [(RED * make.lateral[0], make.aside[0]), (BLUE * make.lateral[1], make.aside[1])];
    par::chunks_mut(&mut out, w, |y, row| {
        let line = |k: usize| &light[k * w..][..w];
        let rows = parts.map(|(e, [_, up])| from(y, h, e, -up)).map(|(a, b, t)| (line(a), line(b), t));
        let green = line(y);
        for (x, o) in row.iter_mut().enumerate() {
            let at = |k: usize, c: fn(V3) -> f32| {
                let ((a, b, t), (i, j, s)) = (rows[k], from(x, w, parts[k].0, parts[k].1[0]));
                let mix = |r: &[V3]| c(r[i]) + (c(r[j]) - c(r[i])) * s;
                mix(a) + (mix(b) - mix(a)) * t
            };
            *o = v3(at(0, |p| p.x), green[x].y, at(1, |p| p.z)) * gain;
        }
    });
    out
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

    /// Corners as bright as the middle.
    pub fn even() -> Corners {
        Corners { slope: 0.0, hidden: 0.0, amount: 0.0 }
    }

    /// The light of a picture as it falls on film or sensor.
    pub fn darken(&self, px: &mut [V3], w: usize, h: usize) {
        par::chunks_mut(px, w, |y, row| {
            let along = |i: usize, n: usize| (i as f32 + 0.5 - n as f32 * 0.5) * 2.0 / w as f32;
            let v = along(y, h);
            row.iter_mut().enumerate().for_each(|(x, p)| *p = *p * self.at(Fx8::splat(along(x, w).powi(2) + v * v)).lane(0));
        });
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
        let mut px = vec![V3::ZERO; w * h];
        for y in 0..h {
            px[y * w + 960] = V3::ONE;
            px[y * w + 1800] = V3::ONE;
        }
        let out = fringe(&px, w, h, &Camera::default(), V3::ONE);
        let centre = |lo: usize, c: fn(V3) -> f32| {
            let v = |x: usize| c(out[4 * w + x]);
            (lo..lo + 40).map(|x| x as f32 * v(x)).sum::<f32>() / (lo..lo + 40).map(v).sum::<f32>()
        };
        assert!((centre(940, |p| p.x) - 960.0).abs() < 0.01);
        let (r, b) = (centre(1780, |p| p.x) - 1800.0, centre(1780, |p| p.z) - 1800.0);
        assert!((0.25..0.45).contains(&r) && (-0.55..-0.3).contains(&b), "{r} {b}");
    }
}
