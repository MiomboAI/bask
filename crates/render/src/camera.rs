//! Camera rays: where in a pixel, through which part of the lens and when
//! each path sets out; or a panorama.

use crate::lens::Lens;
use em_base::sampler::Sampler8;
use em_base::{Fx8, Mx8, V3x8, Xf, Xf8, V3};
use em_scene::Camera;
use std::f32::consts::{PI, TAU};

/// Dimension pairs of the sampler that camera rays use.
pub const DIMS: u32 = 3;

/// Eight camera rays.
pub struct Rays {
    pub o: V3x8,
    pub d: V3x8,
    /// Shutter time in [0, 1].
    pub s: Fx8,
    /// What light found along the ray counts for the pixel. The mean over a
    /// pixel is the share of the pupil that the barrel leaves open.
    pub weight: Fx8,
}

/// Sample of the tent filter, which reaches one pixel to either side.
#[inline(always)]
fn tent(u: Fx8) -> Fx8 {
    let a = u * 2.0;
    let lo = a.sqrt() - 1.0;
    let hi = Fx8::one() - (Fx8::splat(2.0) - a).max(Fx8::zero()).sqrt();
    a.lt(Fx8::one()).select(lo, hi)
}

/// Places on the film, in half-widths of the picture with y up, and on the
/// pupil, in radii of that, between which eight rays run.
#[derive(Copy, Clone)]
pub struct Ends {
    pub film: (Fx8, Fx8),
    pub pupil: (Fx8, Fx8),
}

/// Rays that belong to the pixels `(px, py)` of a `w` by `h` picture.
pub fn rays(cam: &Camera, lens: &Lens, w: usize, h: usize, (px, py): (Fx8, Fx8), q: &Sampler8) -> Rays {
    if cam.panorama {
        let (jx, jy) = q.get2(0);
        return all_around(cam, (px + tent(jx) + 0.5) / w as f32, (py + tent(jy) + 0.5) / h as f32, q.get1(2));
    }
    let (ends, weight) = ends(lens, w, h, (px, py), q);
    between(cam, lens, &ends, q.get1(2), weight)
}

/// Where these rays begin and end, and what light found along them counts.
pub fn ends(lens: &Lens, w: usize, h: usize, (px, py): (Fx8, Fx8), q: &Sampler8) -> (Ends, Fx8) {
    let (jx, jy) = q.get2(0);
    let k = 2.0 / w as f32;
    let hx = (px + tent(jx) + 0.5) * k - 1.0;
    let hy = (py + tent(jy) + 0.5) * -k + h as f32 / w as f32;
    let (lx, ly, weight) = lens.pupil(q.get2(1), hx, hy);
    (Ends { film: (hx, hy), pupil: (lx, ly) }, weight)
}

/// Where the lens has to send light through the pupil for it to land on the
/// film as `ends` says: a place in the plane that is in focus, in half-widths
/// of the picture there.
pub fn aim(cam: &Camera, lens: &Lens, ends: &Ends) -> (Fx8, Fx8) {
    let ((hx, hy), (lx, ly)) = (ends.film, ends.pupil);
    let e = lens.error(lx, ly, hx, hy);
    let (x, y) = (hx - lx * e, hy - ly * e);
    if cam.distortion == 0.0 {
        return (x, y);
    }
    let f = (x * x + y * y) * cam.distortion + 1.0;
    (x * f, y * f)
}

/// Where on the film light lands that the lens sends to `at`, as `aim` has it,
/// through these points of the `pupil`.
pub fn landing(cam: &Camera, lens: &Lens, at: (Fx8, Fx8), pupil: (Fx8, Fx8)) -> Ends {
    let k = stretch(cam.distortion, at.0 * at.0 + at.1 * at.1);
    let (x, y) = (at.0 * k, at.1 * k);
    let film = (0..3).fold((x, y), |(hx, hy), _| {
        let e = lens.error(pupil.0, pupil.1, hx, hy);
        (x + pupil.0 * e, y + pupil.1 * e)
    });
    Ends { film, pupil }
}

/// The rays between these places at the shutter times `s`.
pub fn between(cam: &Camera, lens: &Lens, ends: &Ends, s: Fx8, weight: Fx8) -> Rays {
    let (x, y) = aim(cam, lens, ends);
    let (lx, ly) = ends.pupil;
    let focus = s.mix(Fx8::splat(cam.focus[0]), Fx8::splat(cam.focus[1]));
    let reach = focus * cam.half_width();
    let (rx, ry) = cam.pupil_axes();
    let from = V3x8::new(lx * rx, ly * ry, Fx8::zero());
    let dir = V3x8::new(x * reach, y * reach, -focus) - from;
    let col = |f: fn(&Xf) -> V3| {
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
        s,
        weight,
    }
}

/// Rays in every direction from one point; the inverse of `env::dir_to_uv`.
fn all_around(cam: &Camera, u: Fx8, v: Fx8, s: Fx8) -> Rays {
    let ((st, ct), (sp, cp)) = ((v * PI).sin_cos(), ((u - 0.5) * TAU).sin_cos());
    let m = &cam.xf[0];
    let d = V3x8::splat(m.x) * (sp * st) + V3x8::splat(m.y) * ct - V3x8::splat(m.z) * (cp * st);
    Rays { o: V3x8::splat(m.o), d, s, weight: Fx8::one() }
}

/// A lens that bends the picture shows this many times as far from its middle
/// what an ideal one would show at squared distance `r2`.
#[inline(always)]
pub fn stretch(distortion: f32, r2: Fx8) -> Fx8 {
    if distortion == 0.0 {
        return Fx8::one();
    }
    // A few fixed-point steps invert the radial polynomial.
    (0..4).fold(Fx8::one(), |k, _| (r2 * k * k * distortion + 1.0).recip())
}

/// Where points of the world land in the picture, seen from the centre of the
/// lens.
pub struct Projection {
    view: Xf8,
    /// Half the picture, in pixels; the lens sees one half width at slope 1.
    half: (f32, f32),
    slope: f32,
    distortion: f32,
}

impl Projection {
    /// At mid-shutter.
    pub fn new(cam: &Camera, w: usize, h: usize) -> Projection {
        Projection::at(cam, 0.5, w, h)
    }

    /// At the shutter time `s`.
    pub fn at(cam: &Camera, s: f32, w: usize, h: usize) -> Projection {
        let view = cam.xf[0].lerp(&cam.xf[1], s).inverse();
        Projection { view: Xf8::load([&view; 8]), half: (w as f32 * 0.5, h as f32 * 0.5), slope: cam.half_width(), distortion: cam.distortion }
    }

    /// Pixel position of a point; none behind the camera.
    pub fn of(&self, p: V3) -> Option<(f32, f32)> {
        let (seen, x, y) = self.eight(V3x8::splat(p));
        seen.any().then(|| (x.lane(0), y.lane(0)))
    }

    /// The same for eight points; which of them lie before the camera comes
    /// first.
    #[inline(always)]
    pub fn eight(&self, p: V3x8) -> (Mx8, Fx8, Fx8) {
        let q = self.view.point(p);
        let near = Fx8::one() / (q.z * -self.slope);
        let (x, y) = (q.x * near, q.y * near);
        let k = stretch(self.distortion, x * x + y * y);
        let (w, h) = self.half;
        (q.z.le(Fx8::splat(-1e-3)), x * k * w + w, y * k * -w + h)
    }

    /// The places in the picture that are nearest to eight others.
    #[inline(always)]
    pub fn held(&self, x: Fx8, y: Fx8) -> (Fx8, Fx8) {
        let within = |v: Fx8, half: f32| v.max(Fx8::zero()).min(Fx8::splat(2.0 * half));
        (within(x, self.half.0), within(y, self.half.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::Ix8;

    fn sampler(first: i32) -> Sampler8 {
        Sampler8 { seed: Ix8::splat(77), index: Ix8::from_array(std::array::from_fn(|i| first + i as i32)) }
    }

    /// Light lands where it was aimed from.
    #[test]
    fn landing_undoes_aiming() {
        let cam = Camera { distortion: -0.05, fstop: 1.8, ..Camera::default() };
        let lens = Lens::new(&cam);
        for (x, y) in [(10.0, 20.0), (500.0, 300.0), (959.0, 539.0)] {
            let (ends, _) = ends(&lens, 960, 540, (Fx8::splat(x), Fx8::splat(y)), &sampler(5));
            let back = landing(&cam, &lens, aim(&cam, &lens, &ends), ends.pupil);
            for l in 0..8 {
                let off = (back.film.0.lane(l) - ends.film.0.lane(l)).hypot(back.film.1.lane(l) - ends.film.1.lane(l));
                // A pixel is 2 / 960 wide.
                assert!(off < 5e-5, "({x},{y}): {off}");
            }
        }
    }

    /// Rays of a pixel meet where the pixel's image lies in the plane of
    /// focus, to within the filter and the errors of the lens.
    #[test]
    fn projection_inverts_ray_generation() {
        let cam = Camera { distortion: -0.05, ..Camera::default() };
        let lens = Lens::new(&cam);
        for (x, y) in [(10.0, 20.0), (500.0, 300.0), (959.0, 539.0)] {
            let r = rays(&cam, &lens, 960, 540, (Fx8::splat(x), Fx8::splat(y)), &sampler(0));
            for i in 0..8 {
                let (o, d) = (r.o.lane(i), r.d.lane(i));
                let p = o + d * (cam.focus[0] / -d.dot(cam.xf[0].z));
                let (px, py) = Projection::new(&cam, 960, 540).of(p).unwrap();
                assert!((px - x - 0.5).abs() < 2.0 && (py - y - 0.5).abs() < 2.0, "({x},{y}) -> ({px},{py})");
            }
        }
    }
}
