//! Camera rays: thin lens with a real iris, distortion and a moving body.

use em_base::{sampler, v3, Fx8, V3x8, V3};
use em_scene::Camera;

/// Eight camera rays.
pub struct Rays {
    pub o: V3x8,
    pub d: V3x8,
}

/// Rays through film positions `(x, y)` (pixels), pupil variates `lens` and
/// shutter times `s`.
pub fn rays(cam: &Camera, w: usize, h: usize, x: Fx8, y: Fx8, lens: (Fx8, Fx8), s: Fx8) -> Rays {
    let k = cam.half_width() * 2.0 / w as f32;
    let mut px = (x - w as f32 * 0.5) * k;
    let mut py = (y - h as f32 * 0.5) * -k;
    let r2 = (px * px + py * py) / cam.half_width().powi(2);
    if cam.distortion != 0.0 {
        let f = r2 * cam.distortion + 1.0;
        px = px * f;
        py = py * f;
    }
    let (mut lx, mut ly) = iris(cam, lens);
    if cam.cat_eye > 0.0 {
        // Towards the corners the barrel hides part of the pupil. Squeezing
        // the disc along the radial direction gives the lemon-shaped blur.
        let r = r2.sqrt().max(Fx8::splat(1e-4));
        let (ux, uy) = (px / (r * cam.half_width()), py / (r * cam.half_width()));
        let squeeze = Fx8::one() - r2.min(Fx8::one()) * (cam.cat_eye * 0.6);
        let along = (lx * ux + ly * uy) * (squeeze - 1.0);
        lx += ux * along;
        ly += uy * along;
    }
    let pupil = cam.pupil();
    let focus = s.mix(Fx8::splat(cam.focus[0]), Fx8::splat(cam.focus[1]));
    let at = V3x8::new(px * focus, py * focus, -focus);
    let from = V3x8::new(lx * pupil, ly * pupil, Fx8::zero());
    let dir = at - from;
    let col = |f: fn(&em_base::Xf) -> V3| {
        let (a, b) = (f(&cam.xf[0]), f(&cam.xf[1]));
        if a == b {
            V3x8::splat(a)
        } else {
            V3x8::mix(V3x8::splat(a), V3x8::splat(b), s)
        }
    };
    let (cx, cy, cz, co) = (col(|m| m.x), col(|m| m.y), col(|m| m.z), col(|m| m.o));
    Rays {
        o: co + cx * from.x + cy * from.y,
        d: (cx * dir.x + cy * dir.y + cz * dir.z).norm(),
    }
}

/// Point on the unit iris: a disc, or a polygon with slightly curved sides.
fn iris(cam: &Camera, (u, v): (Fx8, Fx8)) -> (Fx8, Fx8) {
    let (x, y) = sampler::disc(u, v);
    if cam.blades < 3 {
        return (x, y);
    }
    // Pull the disc in towards the polygon edge, keeping some roundness.
    let step = std::f32::consts::TAU / cam.blades as f32;
    let a = y.atan2(x) / step;
    let local = (a - a.round()) * step;
    let edge = Fx8::splat((step * 0.5).cos()) / local.cos();
    let k = Fx8::splat(0.5).mix(Fx8::one(), edge);
    (x * k, y * k)
}

/// Project a world point; returns pixel position and depth along the view axis.
pub fn project(cam: &Camera, w: usize, h: usize, p: V3) -> Option<(f32, f32, f32)> {
    let m = cam.xf[0].lerp(&cam.xf[1], 0.5).inverse();
    let q = m.point(p);
    if q.z > -1e-3 {
        return None;
    }
    let k = w as f32 * 0.5 / cam.half_width();
    let mut f = v3(q.x / -q.z, q.y / -q.z, 0.0);
    if cam.distortion != 0.0 {
        // Invert the radial polynomial with a few fixed-point steps.
        let target = f;
        for _ in 0..4 {
            f = target / (1.0 + f.len2() / cam.half_width().powi(2) * cam.distortion);
        }
    }
    Some((w as f32 * 0.5 + f.x * k, h as f32 * 0.5 - f.y * k, -q.z))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_inverts_ray_generation() {
        let cam = Camera { distortion: -0.05, ..Camera::default() };
        let half = Fx8::splat(0.5);
        for (x, y) in [(10.0, 20.0), (500.0, 300.0), (959.0, 539.0)] {
            let r = rays(&cam, 960, 540, Fx8::splat(x), Fx8::splat(y), (half, half), half);
            let p = r.o.lane(0) + r.d.lane(0) * 80.0;
            let (px, py, _) = project(&cam, 960, 540, p).unwrap();
            assert!((px - x).abs() < 0.6 && (py - y).abs() < 0.6, "({x},{y}) -> ({px},{py})");
        }
    }
}
