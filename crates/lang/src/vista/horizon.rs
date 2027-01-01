//! Where land and water end.
//!
//! The earth is round, so one sees only as far as one stands high: 5 km from the eyes of
//! somebody on a beach, 21 km from a cliff of 35 m. Here both are planes, and a plane that
//! ends somewhere ends below the height of the eye, where the sky has not begun yet. So
//! they rise on the last half of the way, up to that height, and end there as they should.

use super::{Viewpoint, REACH};
use em_base::V3;

/// Twice the radius of the earth, cm.
const EARTH: f32 = 1.274e9;
/// Nobody's eyes count as lower than this, cm.
const LEAST: f32 = 100.0;
/// Up to this share of the way they are planes. Nothing that anybody puts there stands farther off.
const LEVEL: f32 = 0.5;
/// So much more they rise for each cm, less than any pixel shows, to leave no gap.
const MORE: f32 = 2e-5;

#[derive(Copy, Clone)]
pub struct Horizon {
    /// The middle of all places of the lens, and the highest above the plane.
    eye: V3,
    high: f32,
    far: f32,
}

impl Horizon {
    /// Of a plane around `at`.
    pub fn new(view: &Viewpoint, at: V3) -> Horizon {
        let eye = view.middle();
        let high = view.eyes().map(|e| e.y - at.y).fold(LEAST, f32::max);
        let aside = (eye - at).map(f32::abs);
        Horizon { eye, high, far: (EARTH * high).sqrt().min(REACH - aside.x.max(aside.z)) }
    }

    /// How far above the plane they lie at `p`.
    pub fn rise(&self, p: V3) -> f32 {
        let far = (p.x - self.eye.x).hypot(p.z - self.eye.z);
        let s = ((far / self.far - LEVEL) / (1.0 - LEVEL)).clamp(0.0, 1.0);
        s * s * ((3.0 - 2.0 * s) * self.high + MORE * far)
    }

    /// Conservative `[lo, hi]` bounds on `rise()` across the rectangle `x × z`.
    pub fn rise_bounds(&self, x: [f32; 2], z: [f32; 2]) -> [f32; 2] {
        let cx = self.eye.x.clamp(x[0], x[1]);
        let cz = self.eye.z.clamp(z[0], z[1]);
        let lo = self.rise(em_base::v3(cx, 0.0, cz));
        let fx = if (x[0] - self.eye.x).abs() >= (x[1] - self.eye.x).abs() { x[0] } else { x[1] };
        let fz = if (z[0] - self.eye.z).abs() >= (z[1] - self.eye.z).abs() { z[0] } else { z[1] };
        let hi = self.rise(em_base::v3(fx, 0.0, fz));
        [lo, hi]
    }

    /// What tells it from others for one camera.
    pub fn key(&self) -> u64 {
        self.high.to_bits() as u64
    }

    /// Parameters `[eye_x, eye_z, high, far]` for reconstructing `rise` on a `Water`.
    pub(crate) fn params(&self) -> [f32; 4] {
        [self.eye.x, self.eye.z, self.high, self.far]
    }
}
