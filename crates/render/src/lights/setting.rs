//! The shape of a low sun.
//!
//! Air bends light, and the more the lower it comes in: at the horizon by more
//! than the sun is wide. So its lower rim is lifted further than the upper one,
//! and a sun that sets is a sixth wider than it is high. Air also lies in layers
//! there, warmer and colder ones, which put small steps into its rim.

use em_base::Fx8;

/// Sine of the height above which hardly anything of this is left.
pub const LOW: f32 = 0.3;
/// How far layers of air lift things, in radians, and up to which height.
const STEPS: f32 = 1.1e-4;
const LAYERED: f32 = 0.013;

/// How high small things look against what they are without air, at a height
/// of which `y` is the sine. After Bennett (1982), within half a percent.
pub fn flatness(y: Fx8) -> Fx8 {
    let y = y.max(Fx8::zero());
    Fx8::one() - (y * (y * 2364.0 + 146.0) + 5.65).recip()
}

/// How far above the middle of the sun, which stands at `middle`, a place really
/// is that seems to be `rise` above it, at `y`; both heights are sines.
pub fn unbent(rise: Fx8, y: Fx8, middle: f32) -> Fx8 {
    let middle = Fx8::splat(middle);
    rise / flatness((y + middle) * 0.5) + layers(y) - layers(middle)
}

fn layers(y: Fx8) -> Fx8 {
    let y = y.max(Fx8::zero());
    (y * (-1.0 / LAYERED)).exp() * STEPS * ((y * 4300.0 + 1.0).sin() + (y * 7900.0 + 2.0).sin() * 0.7 + (y * 2400.0).sin() * 0.8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The differences of what Bennett's formula says about the two rims.
    #[test]
    fn low_suns_are_flat() {
        let bent = |degrees: f32| 1.0 / (degrees + 7.31 / (degrees + 4.4)).to_radians().tan() / 60.0;
        for at in [0.3f32, 1.0, 2.0, 5.0, 12.0] {
            let half = 0.2;
            let want = 1.0 / (1.0 + (bent(at - half) - bent(at + half)) / (2.0 * half));
            let got = flatness(Fx8::splat(at.to_radians().sin())).lane(0);
            assert!((got - want).abs() < 0.006, "{at}: {got} for {want}");
        }
    }

    /// Whatever the layers do, nothing is seen twice.
    #[test]
    fn heights_keep_their_order() {
        let middle = 0.012;
        let at = |y: f32| unbent(Fx8::splat(y - middle), Fx8::splat(y), middle).lane(0);
        let rows: Vec<f32> = (0..400).map(|i| at(i as f32 * 1e-4)).collect();
        assert!(rows.windows(2).all(|w| w[1] > w[0]));
        assert!(at(middle).abs() < 1e-7);
    }
}
