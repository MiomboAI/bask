//! A thin sheet of cloud that the wind has torn: veils, streaks and shreds with
//! wide gaps between them, thin enough for sun and moon to light them from
//! behind.
//!
//! How thick real sheets are varies on all scales, the less the finer these are,
//! and so it does here. The edges are soft and simple: crisp ones look cut out,
//! and where eddies wind up what is finer than they are, folds and curls give
//! the noise away.

use super::march::{Detail, Droplets};
use super::noise::{gradient3, gradient_slice, gradient_slice_xz, NOISE_MOST};
use em_base::{v3, Fx8, V3x8, V3};

/// Height of the middle of the sheet, and from there to its top and its base.
pub const MIDDLE: f32 = 2.6;
const HALF: f32 = 0.09;
/// Distance between its parts, about.
const SIZE: f32 = 1.6;
/// Steps that a way through it takes.
const FINE: f32 = 48.0;
/// Strength of the coarsest layer of the noise, that of each finer one
/// compared with the one before, by how much this differs from place to place,
/// and how many there are.
const FIRST: f32 = 0.42;
const FINER: f32 = 0.6;
const UNEVEN: f32 = 0.1;
const LAYERS: u32 = 9;
/// What the noise starts from if half of a low sky is to be covered, and by how
/// much this rises for every power of e that there is more of it.
const EVEN: f32 = 0.2;
const MORE: f32 = 0.18;
/// How dense the sheet is where the noise comes to 1 or more, and the power of e
/// by which that changes from place to place.
const DENSEST: f32 = 0.4;
const VEILS: f32 = 2.0;
/// Angle between the bands and a line across the way to the sun, and the place
/// of the pattern before the sun: at the edge of a veil. If anywhere, shreds are
/// seen next to the sun or the moon, and what is all behind a cloud lights
/// nothing.
const SLANT: f32 = 0.5;
const PLACE: [f32; 2] = [3.4, 42.35];

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

pub struct Sheet {
    /// What the noise starts from.
    level: f32,
    /// Point at which the pattern has its `PLACE`, and the directions in which
    /// that is counted, along the bands and across them.
    from: V3,
    axes: [V3; 2],
}

impl Sheet {
    /// One that covers this share of the sky as it is seen low above the
    /// horizon.
    pub fn new(cover: f32, to_sun: V3) -> Sheet {
        let level = EVEN + MORE * (cover / (1.0 - cover).max(1e-3)).max(1e-3).ln();
        let out = if to_sun.y < 0.999 { v3(to_sun.x, 0.0, to_sun.z).norm() } else { -V3::Z };
        let right = v3(-out.z, 0.0, out.x);
        let (s, c) = SLANT.sin_cos();
        Sheet { level, from: to_sun * (MIDDLE / to_sun.y.max(0.05)), axes: [right * c - out * s, right * -s - out * c] }
    }
}

/// Maximum positive contribution of `n` detail octaves in `Sheet::droplets`.
fn octave_most(layers: u32) -> f32 {
    let max_finer = FINER + UNEVEN * NOISE_MOST;
    FIRST * NOISE_MOST * (1.0 - em_base::power(max_finer, layers as i32)) / (1.0 - max_finer)
}

impl Droplets for Sheet {
    fn span(&self) -> [f32; 2] {
        [MIDDLE - HALF, MIDDLE + HALF]
    }

    fn size(&self) -> f32 {
        SIZE
    }

    fn fine(&self, sin: Fx8) -> Fx8 {
        splat(2.0 * HALF / FINE) / sin.max(splat(0.02))
    }

    fn droplets(&self, p: V3x8, width: Fx8, look: Detail) -> (Fx8, Fx8) {
        let y = (p.y - MIDDLE) * (1.0 / HALF);
        let y2 = y * y;
        let layers = if look.rags { LAYERS } else { look.bubbles + 1 };
        let oct_max = octave_most(layers);
        // When lighting probes leave the thin sheet vertically, density is
        // guaranteed zero before any noise is evaluated.
        if !look.rags && !y2.lt(splat(self.level + 1.6 * NOISE_MOST + oct_max)).any() {
            return (Fx8::zero(), y2 * -1.0);
        }
        let on = |axis: V3, at: f32| (p - V3x8::splat(self.from)).dot(V3x8::splat(axis)) + at;
        let (mut x, mut z) = (on(self.axes[0], PLACE[0]), on(self.axes[1], PLACE[1]));
        // Slow eddies pull all of it about.
        let (bx, bz) = gradient_slice_xz(x * 0.09, 1.3, z * 0.13);
        (x, z) = (x + bx, z + bz);
        let slow = |along: f32, across: f32, slice: f32| gradient_slice(x * along, slice, z * across);
        // Where there is more of it and where less, and in which bands.
        let much = slow(0.055, 0.07, 7.7) * 0.9 + slow(0.07, 0.26, 11.2) * 0.7 + self.level;
        let mut sum = much - y2;
        if !look.rags && !(sum + oct_max).gt(Fx8::zero()).any() {
            return (Fx8::zero(), sum);
        }
        let finer = slow(0.12, 0.2, 15.9) * UNEVEN + FINER;
        let mut highs = [Fx8::zero(); LAYERS as usize];
        let mut rem = [Fx8::zero(); LAYERS as usize + 1];
        let (mut wide, mut high) = (width * 0.75, splat(FIRST));
        let mut active = 0usize;
        for k in 0..layers as usize {
            let shown = (splat(1.5) - wide * 2.0).saturate();
            if !shown.gt(Fx8::zero()).any() {
                break;
            }
            highs[k] = high * shown;
            active = k + 1;
            wide = wide * 2.07;
            high = high * finer;
        }
        let mut tail = Fx8::zero();
        for k in (0..active).rev() {
            tail = highs[k].mul_add(splat(NOISE_MOST), tail);
            rem[k] = tail;
        }
        let mut q = V3x8::new(x * 0.5, y * (0.9 * HALF), z * 0.75);
        for k in 0..active {
            let done = if look.rags {
                (sum - rem[k]).ge(Fx8::one())
            } else {
                (sum + rem[k]).le(Fx8::zero()) | (sum - rem[k]).ge(Fx8::one())
            };
            if done.all() {
                break;
            }
            sum = gradient3::<false>(q).0.mul_add(highs[k], sum);
            // Each is turned, or their lattices would show together.
            q = V3x8::new(q.x * 1.63 - q.z * 1.27, q.y * 2.07 + 5.3, q.x * 1.27 + q.z * 1.63);
        }
        if !sum.gt(Fx8::zero()).any() {
            return (Fx8::zero(), sum);
        }
        let thick = (slow(0.21, 0.33, 21.4) * VEILS).exp();
        (sum.saturate().sq() * thick * DENSEST, sum)
    }
}

#[cfg(test)]
mod tests {
    use super::super::light::DENSE;
    use super::*;

    /// How much of the light from eight directions of the elevation `up` gets
    /// lost in the sheet, if they pass its middle at the points `at`.
    fn hidden(sheet: &Sheet, up: f32, at: V3x8) -> Fx8 {
        let (s, c) = up.to_radians().sin_cos();
        let step = 2.0 * HALF / s / 24.0;
        let on = |i: usize| at + V3x8::splat(v3(0.0, s, -c) * (step * (i as f32 - 11.5)));
        let look = Detail::FULL;
        let sum = (0..24).fold(Fx8::zero(), |sum, i| sum + sheet.droplets(on(i), Fx8::zero(), look).0);
        Fx8::one() - (sum * (step * -DENSE)).exp()
    }

    /// The disc shines through the edge of a veil, wherever it stands.
    #[test]
    fn a_veil_hangs_before_the_disc() {
        for up in [4.0f32, 10.0, 25.0, 60.0] {
            let (s, c) = up.to_radians().sin_cos();
            let sun = v3(0.0, s, -c);
            // Within a degree around it.
            let there = V3x8::from_lanes(|l| sun * (MIDDLE / s) + v3(l as f32 / 3.5 - 1.0, 0.0, 0.0) * (0.02 * MIDDLE / s));
            let some = hidden(&Sheet::new(0.08, sun), up, there).sum() / 8.0;
            assert!(some > 0.005 && some < 0.6, "{some} of the light, {up} degrees up");
        }
    }

    /// At 15 degrees up as much of the sky has some of it before it as was asked
    /// for.
    #[test]
    fn it_covers_its_share() {
        for cover in [0.08, 0.3, 0.6, 0.9] {
            let sheet = Sheet::new(cover, v3(0.0, 0.2, -1.0).norm());
            let far = |k: usize| v3((k % 50) as f32 * 3.1 - 80.0, MIDDLE, (k / 50) as f32 * 3.3 - 60.0);
            let some = |k: usize| hidden(&sheet, 15.0, V3x8::from_lanes(|l| far(k * 8 + l))).gt(splat(0.1)).select(Fx8::one(), Fx8::zero()).sum();
            let share = (0..250).map(some).sum::<f32>() / 2000.0;
            assert!((share - cover).abs() < 0.05, "{share} for {cover}");
        }
    }

    /// Vertical, coarse and per-octave early exits agree with full noise
    /// evaluation across every detail level.
    #[test]
    fn early_exits_match_full_sheet() {
        use em_field::noise::gradient;
        let sheet = Sheet::new(0.7, v3(0.0, 0.17, -1.0).norm());
        let mut r = em_base::hash::Rng::new(23);
        for look in [
            Detail { bubbles: 0, rags: false, over: [0.1, 0.1] },
            Detail { bubbles: 1, rags: false, over: [0.1, 0.1] },
            Detail { bubbles: 4, rags: false, over: [0.1, 0.1] },
            Detail::FULL,
        ] {
            let layers = if look.rags { LAYERS } else { look.bubbles + 1 };
            for _ in 0..400 {
                let pts: [V3; 8] = std::array::from_fn(|_| v3(r.range(-40.0, 40.0), MIDDLE + r.range(-1.2, 1.2), r.range(-40.0, 40.0)));
                let p = V3x8::from_lanes(|l| pts[l]);
                let w = splat(r.range(0.0, 0.2));
                let got = sheet.droplets(p, w, look).0;
                // Evaluate without early exits.
                let y = (p.y - MIDDLE) * (1.0 / HALF);
                let on = |axis: V3, at: f32| (p - V3x8::splat(sheet.from)).dot(V3x8::splat(axis)) + at;
                let (mut x, mut z) = (on(sheet.axes[0], PLACE[0]), on(sheet.axes[1], PLACE[1]));
                let bend = gradient::<true>(V3x8::new(x * 0.09, splat(1.3), z * 0.13)).1;
                (x, z) = (x + bend.x, z + bend.z);
                let slow = |along: f32, across: f32, slice: f32| gradient::<false>(V3x8::new(x * along, splat(slice), z * across)).0;
                let much = slow(0.055, 0.07, 7.7) * 0.9 + slow(0.07, 0.26, 11.2) * 0.7 + sheet.level;
                let finer = slow(0.12, 0.2, 15.9) * UNEVEN + FINER;
                let thick = (slow(0.21, 0.33, 21.4) * VEILS).exp();
                let mut sum = much - y * y;
                let mut q = V3x8::new(x * 0.5, y * (0.9 * HALF), z * 0.75);
                let (mut wide, mut high) = (w * 0.75, splat(FIRST));
                for _ in 0..layers {
                    let shown = (splat(1.5) - wide * 2.0).saturate();
                    if !shown.gt(Fx8::zero()).any() {
                        break;
                    }
                    sum += gradient::<false>(q).0 * high * shown;
                    q = V3x8::new(q.x * 1.63 - q.z * 1.27, q.y * 2.07 + 5.3, q.x * 1.27 + q.z * 1.63);
                    (wide, high) = (wide * 2.07, high * finer);
                }
                let want = sum.saturate().sq() * thick * DENSEST;
                assert!((got - want).abs().lt(splat(2e-5)).all(), "{got:?} vs {want:?}");
            }
        }
    }
}
