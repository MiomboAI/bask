//! Bodies of water whose shore wets whatever stands in or beside them.

use em_base::Fx8;

/// Up to this share of the horizon distance water stays flat, matching `vista::Horizon`.
const LEVEL: f32 = 0.5;
const MORE: f32 = 2e-5;

/// One body of water in the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Water {
    /// Still water surface level y, cm.
    pub level: f32,
    /// Horizontal bounds `[min_x, min_z, max_x, max_z]` in world cm, or `None`
    /// for open water extending to the horizon.
    pub span: Option<[f32; 4]>,
    /// Mean height above `level` reached by the continuous wet band, cm.
    pub reach: f32,
    /// Height of the fading damp band above the wet line, cm.
    pub damp: f32,
    /// Horizon rise parameters `[eye_x, eye_z, high, far]`; `far <= 0` means flat.
    pub horizon: [f32; 4],
    /// Stable `Item::id` of this water surface so it never wets itself.
    pub id: u64,
}

impl Water {
    /// Curved-earth rise at `(x, z)` matching `vista::Horizon::rise`, eight lanes at a time.
    #[inline(always)]
    pub fn rise8(&self, x: Fx8, z: Fx8) -> Fx8 {
        let [ex, ez, high, far] = self.horizon;
        if far <= 0.0 {
            return Fx8::zero();
        }
        let dx = x - Fx8::splat(ex);
        let dz = z - Fx8::splat(ez);
        let dist = (dx * dx + dz * dz).sqrt();
        let s = ((dist * Fx8::splat(1.0 / far) - Fx8::splat(LEVEL)) * Fx8::splat(1.0 / (1.0 - LEVEL)))
            .max(Fx8::zero())
            .min(Fx8::one());
        s * s * ((Fx8::splat(3.0) - s * 2.0) * Fx8::splat(high) + dist * Fx8::splat(MORE))
    }

    /// Highest y (including ragged splash margin and horizon lift) that this water can wet.
    pub fn ceiling(&self) -> f32 {
        let lift = if self.horizon[3] > 0.0 { self.horizon[2] + MORE * self.horizon[3] } else { 0.0 };
        self.level + lift + self.reach * 1.9 + self.damp + 2.0
    }
}
