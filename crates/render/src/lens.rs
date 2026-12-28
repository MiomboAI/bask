//! What a real lens does to a bundle of light: the outline of its pupil and
//! the errors that keep a point from being imaged as a point.
//!
//! Positions on the pupil are in units of its radius, positions on the film
//! in half-widths of the picture, both x right and y up as the camera sees.

use crate::dust::Dust;
use crate::polish::Polish;
use crate::ridges::Ridges;
use crate::rings::{self, Rings};
use em_base::{sampler, Fx8, Ix8, V3x8, LANES};
use em_scene::Camera;
use std::f32::consts::{PI, TAU};

/// What lenses usually are like, by their focal length in mm: the widest stop that
/// they are made for, and how far light through the rim of the pupil is thrown off
/// there, half-widths of the film.
///
/// Rays through the outer parts of a lens meet in front of the others (spherical
/// aberration, the first number): blur discs behind the focus get soft rims, discs
/// before it bright ones. Its maker makes up for that at the very rim, where the
/// error then turns round (the second number). The more so, the sharper it is in
/// focus, and the more the discs behind it look drawn with a pencil, as with an
/// ordinary 50 mm; portrait lenses are left soft for their backgrounds.
const MAKES: [(f32, f32, f32, f32); 6] = [
    (24.0, 2.0, 0.0016, 0.0014),
    (35.0, 1.8, 0.0020, 0.0024),
    (50.0, 1.4, 0.0038, 0.0046),
    (85.0, 1.4, 0.0035, 0.0012),
    (105.0, 2.0, 0.0009, 0.0004),
    (135.0, 2.0, 0.0014, 0.0005),
];
/// Nobody opens one much further than it goes.
const WIDER: f32 = 1.2;

/// The other errors of an ordinary one as displacement on the film, at f/1 with
/// light through the rim of the pupil. Each shrinks with the stop in its own way,
/// which is why lenses get better when stopped down.
///
/// Focus runs away from the film towards the sides.
const CURVATURE: f32 = 0.0045;
/// It does so up to the corners of a picture: outside of that nobody has looked.
const CORNER: f32 = 2.0;
/// Red and blue meet behind green: green rims behind the focus, magenta ones
/// in front of it. Only drawn lamps show this. Letting every ray stand for
/// one colour tripled the colour noise, for fringes of half a pixel.
const AXIAL: [f32; 3] = [-0.0008, 0.0, -0.0010];

/// So much of a small disc's radius may its errors take away on the way from its
/// middle to its rim: with all of it light from two places of the pupil would
/// meet in one.
const ROOM: f32 = 0.6;

/// How far from the middle of the glass that was pressed in a mould light for the
/// side of the picture passes, in radii of the pupil at f/2.
const MOULDED: f32 = 0.15;

/// A lens at its current stop.
pub struct Lens<'a> {
    cam: &'a Camera,
    /// Angle between iris blades and how round the opening still is.
    sector: f32,
    round: f32,
    spherical: f32,
    zonal: f32,
    curvature: f32,
    axial: [f32; 3],
    /// Area of the iris as a share of the full disc.
    iris: f32,
}

impl<'a> Lens<'a> {
    pub fn new(cam: &'a Camera) -> Lens<'a> {
        let (n, k) = (cam.fstop, cam.flaws);
        let (open, spherical, zonal) = make(cam.focal);
        let open = (open / n).min(WIDER);
        let mut lens = Lens {
            cam,
            sector: TAU / cam.blades.max(3) as f32,
            // Curved blades hold a circle for a stop or two below wide open.
            round: if cam.blades < 3 { 1.0 } else { (1.0 - (n / 2.8).log2() / 2.7).clamp(0.0, 1.0) },
            spherical: k * spherical * open.powi(3),
            zonal: k * zonal * open.powi(7),
            curvature: k * CURVATURE / n,
            axial: AXIAL.map(|a| k * a / n),
            iris: 1.0,
        };
        let angles = Ix8::from_array(std::array::from_fn(|i| i as i32)).to_float() * (lens.sector / LANES as f32);
        let (y, x) = angles.sin_cos();
        lens.iris = lens.edge(x, y).sq().sum() / LANES as f32;
        lens
    }

    /// The same lens with only this share of its errors.
    pub fn with_errors(&self, share: f32) -> Lens<'a> {
        Lens { spherical: share * self.spherical, zonal: share * self.zonal, curvature: share * self.curvature, axial: self.axial.map(|a| share * a), ..*self }
    }

    /// The share of its errors that can be seen in the disc of something small,
    /// `blur` in radius and negative in front of the focus, `h2` as below. Closer to
    /// the focus than its errors are large, several places of the pupil throw light
    /// on one place of the disc, and `trace_back` finds but one of them.
    pub fn shown(&self, blur: f32, h2: f32) -> f32 {
        let h2 = h2.min(CORNER);
        // How much closer together than without errors they are on the film.
        let closer = (0..=8).map(|i| i as f32 / 8.0).map(|r2| {
            let wider = self.spherical * (3.0 * r2 - 2.0 / 3.0) - self.zonal * (7.0 * r2.powi(3) - 0.4);
            if blur > 0.0 { -wider } else { wider }
        });
        let most = closer.fold(0.0, f32::max) + if blur > 0.0 { -self.axial[2] } else { self.curvature * h2 };
        // Of `room` or all, whichever is less, but never with a jolt.
        let room = ROOM * blur.abs() / most.max(1e-9);
        if room > 100.0 { 1.0 } else { room / (1.0 + room.powi(4)).powf(0.25) }
    }

    /// Distance from the centre to the edge of the iris in the direction of
    /// `(x, y)`.
    #[inline(always)]
    pub fn edge(&self, x: Fx8, y: Fx8) -> Fx8 {
        if self.round >= 1.0 {
            return Fx8::one();
        }
        let a = y.atan2(x) / self.sector + 0.2;
        let straight = Fx8::splat((self.sector * 0.5).cos()) / ((a - a.round()) * self.sector).cos();
        Fx8::splat(self.round).mix(straight, Fx8::one())
    }

    /// Point of the open pupil for the variates `(u, v)`, seen from the film
    /// position `(hx, hy)`, and the share of light it stands for.
    #[inline(always)]
    pub fn pupil(&self, (u, v): (Fx8, Fx8), hx: Fx8, hy: Fx8) -> (Fx8, Fx8, Fx8) {
        let (x, y) = sampler::disc(u, v);
        let k = self.edge(x, y);
        let (x, y) = (x * k, y * k);
        // Squeeze every chord along the direction to the middle of the
        // picture into what the rim of the barrel leaves of it.
        let field = (hx * hx + hy * hy).max(Fx8::splat(1e-12)).sqrt();
        let (cx, cy) = (hx / field, hy / field);
        let (along, across) = (x * cx + y * cy, y * cx - x * cy);
        let (rim, shift) = self.cam.barrel(1.0);
        let half = |r: f32| (Fx8::splat(r * r) - across * across).max(Fx8::splat(1e-6)).sqrt();
        let (chord, reach) = (half(1.0), half(rim) - field * shift);
        let left = ((chord + reach) / (chord * 2.0)).clamp(1e-3, 1.0);
        let along = (along + chord) * left - chord;
        (along * cx - across * cy, along * cy + across * cx, left * k * k)
    }

    /// The share of light that `pupil` has the points `(x, y)` stand for; none
    /// where it leads to no such point.
    #[inline(always)]
    pub fn weight(&self, x: Fx8, y: Fx8, hx: Fx8, hy: Fx8) -> Fx8 {
        let field = (hx * hx + hy * hy).max(Fx8::splat(1e-12)).sqrt();
        let (cx, cy) = (hx / field, hy / field);
        let (along, across) = (x * cx + y * cy, y * cx - x * cy);
        let (rim, shift) = self.cam.barrel(1.0);
        let half = |r: f32| (Fx8::splat(r * r) - across * across).max(Fx8::splat(1e-6)).sqrt();
        let (chord, reach) = (half(1.0), half(rim) - field * shift);
        let left = ((chord + reach) / (chord * 2.0)).clamp(1e-3, 1.0);
        let along = (along + chord) / left - chord;
        let (x, y) = (along * cx - across * cy, along * cy + across * cx);
        let k = self.edge(x, y);
        (x * x + y * y).le(k * k).select(left * k * k, Fx8::zero())
    }

    /// Light through pupil point `(x, y)` lands on the film near `(hx, hy)`
    /// this many times `(x, y)` away from its ideal place.
    #[inline(always)]
    pub fn error(&self, x: Fx8, y: Fx8, hx: Fx8, hy: Fx8) -> Fx8 {
        self.defocus(x * x + y * y, hx * hx + hy * hy)
    }

    /// Pupil point whose light in colour `c` lands `(qx, qy)` away from the
    /// ideal image, where defocus alone spreads the pupil by `(bx, by)` on the
    /// film; and the film area that a unit of pupil area there spreads over.
    /// Needs a lens with no more errors than are `shown` in such a disc.
    #[inline(always)]
    pub fn trace_back(&self, c: usize, (qx, qy): (Fx8, Fx8), (bx, by): (f32, f32), h2: Fx8) -> (Fx8, Fx8, Fx8) {
        // No light comes from beyond the rim: a patch that lies across it sees what
        // the rim shows.
        let one = Fx8::one();
        let at = |r2: Fx8| self.defocus(r2.min(one), h2) + self.axial[c];
        let from = |k: Fx8| (qx / (k + bx), qy / (k + by));
        let (x, y) = (qx * (1.0 / bx), qy * (1.0 / by));
        // How far out it is, squared, by Newton's method.
        let mut r2 = (x * x + y * y).min(Fx8::splat(1.5));
        for _ in 0..4 {
            let k = at(r2);
            let (x, y) = from(k);
            let (x2, y2) = (x * x, y * y);
            let growth = r2.lt(one).select(self.growth(r2), Fx8::zero());
            let slope = (x2 / (k + bx) + y2 / (k + by)) * growth * 2.0 + 1.0;
            r2 = (r2 + (x2 + y2 - r2) / slope.max(Fx8::splat(0.1))).clamp(0.0, 1.5);
        }
        let (x, y) = from(at(r2));
        let r2 = r2.min(one);
        let k = at(r2);
        let (kx, ky) = (k + bx, k + by);
        let inside = (x * x + y * y).max(Fx8::one()).recip();
        (x, y, (kx * ky + (y * y * kx + x * x * ky) * inside * self.growth(r2) * 2.0).abs())
    }

    /// How far inside the open pupil the point `(x, y)` is, as seen from `(hx, hy)` on
    /// the film. The nearer of its two edges decides: they nearly coincide in the
    /// middle of the picture.
    #[inline(always)]
    pub fn inside(&self, x: Fx8, y: Fx8, hx: Fx8, hy: Fx8) -> Fx8 {
        let (rim, shift) = self.cam.barrel(1.0);
        let (ox, oy) = (x + hx * shift, y + hy * shift);
        (self.edge(x, y) - (x * x + y * y).sqrt()).min(Fx8::splat(rim) - (ox * ox + oy * oy).sqrt())
    }

    /// The marks that it leaves in the disc of something small, `blur` in radius, whose
    /// own image is `soft` in radius, as a share of that of the disc.
    pub fn marks(&self, blur: f32, soft: f32) -> Marks {
        let per_stop = blur.abs() * 0.5 * self.cam.sensor / self.cam.fstop;
        // The glasses stay the same when the iris closes.
        let stop = 2.0 / self.cam.fstop;
        let number = rings::number(per_stop) / (stop * stop);
        let wide = soft * stop;
        Marks { stop, rings: Rings::new(per_stop, soft), ridges: Ridges::new(number, wide), polish: Polish::new(number, wide), dust: Dust::new(number, wide) }
    }

    /// Area of the open pupil at `field` half-widths from the middle.
    pub fn area(&self, field: f32) -> f32 {
        PI * self.iris * self.cam.open_share(field)
    }

    /// Largest blur radius the lens adds by itself.
    pub fn worst(&self) -> f32 {
        self.spherical + 0.6 * self.zonal + self.curvature * 1.4 + self.axial[2].abs()
    }

    /// What the errors do to light that is nearly in focus, `h2` as below: how
    /// much they add to its blur radius, and the radius of the disc that they
    /// make of a point even so.
    pub fn near_focus(&self, h2: f32) -> (f32, f32) {
        let (h2, s, z) = (h2.min(CORNER), self.spherical, self.zonal);
        // From the mean of its square over the pupil.
        (h2 * self.curvature, (s * s / 18.0 + z * z * 0.09 - s * z * (2.0 / 15.0)).max(0.0).sqrt())
    }

    /// Blur radius the lens adds for light at squared pupil radius `r2` and
    /// squared distance `h2` from the middle, best focus taken out.
    #[inline(always)]
    fn defocus(&self, r2: Fx8, h2: Fx8) -> Fx8 {
        (r2 - 2.0 / 3.0) * self.spherical - (r2 * r2 * r2 - 0.4) * self.zonal + h2 * self.curvature
    }

    /// How fast that grows with `r2`.
    #[inline(always)]
    fn growth(&self, r2: Fx8) -> Fx8 {
        -(r2 * r2) * (3.0 * self.zonal) + self.spherical
    }
}

/// Share of a small patch of the pupil, `soft` in radius and so far `inside`, that is
/// open.
#[inline(always)]
pub fn open(inside: Fx8, soft: Fx8) -> Fx8 {
    // All over the patch the rim curves away from a straight cut. Taken together,
    // the discs of patches of any size are as bright as they should be.
    (inside - soft * soft * 0.1).smoothstep(-soft, soft)
}

/// What a lens leaves in one disc: rings from its iris and from the mould of a
/// glass, marks of polishing, and dust.
pub struct Marks {
    /// Radius of the pupil, by that at f/2.
    stop: f32,
    rings: Rings,
    ridges: Ridges,
    polish: Polish,
    dust: Dust,
}

impl Marks {
    /// How much brighter than on the whole it is where light comes to `(hx, hy)`
    /// through the pupil point `(x, y)` of `lens`, so far `inside`.
    pub fn at(&self, lens: &Lens, (x, y): (Fx8, Fx8), inside: Fx8, (hx, hy): (Fx8, Fx8)) -> V3x8 {
        let (px, py) = (x * self.stop, y * self.stop);
        let (gx, gy) = (px + hx * MOULDED, py + hy * MOULDED);
        let (uneven, moved) = self.polish.at((px, py), (hx, hy));
        let far = ((gx * gx + gy * gy).sqrt() + moved).abs();
        let glass = self.ridges.at(far) * uneven * self.dust.passes((px, py), (hx, hy));
        // A perfect lens has none of that, but the iris is there even so.
        let glass = V3x8::one() + (glass - V3x8::one()) * lens.cam.flaws;
        self.rings.at(inside.max(Fx8::zero())) * glass.max(V3x8::zero())
    }
}

/// What `MAKES` has for a focal length.
fn make(focal: f32) -> (f32, f32, f32) {
    let next = MAKES.iter().position(|m| m.0 >= focal).unwrap_or(MAKES.len() - 1).max(1);
    let (a, b) = (MAKES[next - 1], MAKES[next]);
    let t = ((focal / a.0).ln() / (b.0 / a.0).ln()).clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| a + (b - a) * t;
    (mix(a.1, b.1), mix(a.2, b.2), mix(a.3, b.3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash;

    fn variates(i: u32) -> (Fx8, Fx8) {
        let one = |k: u32| Fx8::from_array(std::array::from_fn(|l| hash::unit(hash::combine(i * 8 + l as u32, k))));
        (one(1), one(2))
    }

    /// The light that gets through agrees with the overlap of iris and barrel.
    #[test]
    fn pupil_shrinks_as_the_camera_says() {
        for (fstop, field) in [(1.8, 0.0), (2.8, 1.0), (4.0, 1.1), (8.0, 1.0)] {
            let cam = Camera { fstop, blades: 0, ..Camera::default() };
            let lens = Lens::new(&cam);
            let mut sum = 0.0;
            for i in 0..4096 {
                let (x, y, w) = lens.pupil(variates(i), Fx8::splat(field * 0.8), Fx8::splat(field * 0.6));
                sum += w.sum();
                let (rim, d) = cam.barrel(field);
                let (bx, by) = (x + d * 0.8, y + d * 0.6);
                assert!((x * x + y * y).le(Fx8::splat(1.001)).all());
                // Chords the barrel hides entirely keep a trace of light.
                assert!(((bx * bx + by * by).le(Fx8::splat(rim * rim + 0.002)) | w.lt(Fx8::splat(0.0011))).all());
            }
            let (got, want) = (sum / 32_768.0, cam.open_share(field));
            assert!((got - want).abs() < 0.01, "f/{fstop} at {field}: {got} for {want}");
        }
    }

    /// Points of the pupil weigh as much when they are asked as when they were
    /// drawn, and those that are never drawn nothing.
    #[test]
    fn weights_are_known_afterwards() {
        for (fstop, blades, field) in [(1.8, 0, 0.0), (2.8, 9, 1.0), (4.0, 7, 1.1), (8.0, 5, 1.0)] {
            let cam = Camera { fstop, blades, ..Camera::default() };
            let lens = Lens::new(&cam);
            let (hx, hy) = (Fx8::splat(field * 0.8), Fx8::splat(field * 0.6));
            let mut open = 0.0;
            for i in 0..4096 {
                let (u, v) = variates(i);
                let (x, y, w) = lens.pupil((u, v), hx, hy);
                // Just inside the rim, where rounding does not decide.
                let within = u.lt(Fx8::splat(0.99)) & w.gt(Fx8::splat(0.01));
                let off = (lens.weight(x * 0.9999, y * 0.9999, hx, hy) - w).abs();
                assert!((off.lt(Fx8::splat(0.02)) | !within).all(), "f/{fstop}: {off:?}");
                let (x, y) = sampler::disc(u, v);
                open += lens.weight(x, y, hx, hy).gt(Fx8::zero()).select(Fx8::one(), Fx8::zero()).sum();
            }
            let (got, want) = (open / 32_768.0, lens.area(field) / PI);
            assert!((got - want).abs() < 0.01, "f/{fstop}: {got} for {want}");
        }
    }

    /// `trace_back` undoes the errors, and its area is the Jacobian.
    #[test]
    fn light_can_be_traced_back_to_the_pupil() {
        let cam = Camera { fstop: 1.8, squeeze: 1.6, ..Camera::default() };
        let whole = Lens::new(&cam);
        let (hx, hy) = (Fx8::splat(0.7), Fx8::splat(-0.3));
        let h2 = hx * hx + hy * hy;
        // Large discs, and small ones that show the errors in part.
        for (bx, by) in [(0.05, 0.08), (-0.05, -0.08), (0.004, 0.0064), (-0.004, -0.0064), (0.001, 0.0016), (-0.001, -0.0016)] {
            let l = whole.with_errors(whole.shown(bx, 0.58));
            for i in 0..64 {
                let (u, v) = variates(i);
                let (x, y) = sampler::disc(u, v);
                let land = |x: Fx8, y: Fx8, c: usize| {
                    let k = l.error(x, y, hx, hy) + l.axial[c];
                    (x * (k + bx), y * (k + by))
                };
                for c in 0..3 {
                    let q = land(x, y, c);
                    let (bx2, by2, area) = l.trace_back(c, q, (bx, by), h2);
                    let off = (bx2 - x).abs().max((by2 - y).abs());
                    assert!(off.lt(Fx8::splat(3e-3)).all(), "{bx}, colour {c}: {off:?}");
                    let d = 1e-2;
                    let across = |dx: f32, dy: f32| {
                        let (a, b) = (land(x + dx, y + dy, c), land(x - dx, y - dy, c));
                        (a.0 - b.0, a.1 - b.1)
                    };
                    let (a, b) = (across(d, 0.0), across(0.0, d));
                    let want = (a.0 * b.1 - a.1 * b.0).abs() * (0.25 / (d * d));
                    let off = (area / want - 1.0).abs();
                    assert!(off.lt(Fx8::splat(0.03)).all(), "{bx}, colour {c}: {off:?}");
                }
            }
        }
    }

    #[test]
    fn stopping_down_shows_the_blades_and_cures_the_lens() {
        let at = |fstop: f32| {
            let cam = Camera { fstop, ..Camera::default() };
            let l = Lens::new(&cam);
            let a = Ix8::from_array(std::array::from_fn(|i| i as i32)).to_float() * 0.7;
            let (y, x) = a.sin_cos();
            let e = l.edge(x, y).to_array();
            let flat = e.iter().fold(1.0f32, |m, v| m.min(*v));
            let blur = l.error(Fx8::one(), Fx8::zero(), Fx8::one(), Fx8::zero()).lane(0);
            (flat, blur)
        };
        let (open, down) = (at(2.0), at(16.0));
        assert!(open.0 == 1.0 && down.0 < 0.96, "{open:?} {down:?}");
        assert!(down.1 < 0.25 * open.1);
    }
}
