//! How a camera is moved: travel that gathers way and settles like a dolly,
//! and the unrest of the hand that holds it.

use em_base::hash::{combine, Rng};

/// Share of a move that is done `t` seconds into a shot of `dur` seconds.
/// The camera rests a moment, gets under way, cruises, and comes to a stop
/// before the cut.
pub fn travel(t: f32, dur: f32) -> f32 {
    let (wait, rest) = ((dur * 0.04).min(0.3), (dur * 0.08).min(0.6));
    let (up, down) = ((dur * 0.25).min(1.0), (dur * 0.35).min(1.6));
    let end = dur - rest;
    let speed = 1.0 / (end - wait - 0.5 * (up + down)).max(1e-3);
    // Way made in units of the ramp while the speed rises along a smoothstep.
    let ramp = |u: f32| u * u * u * (1.0 - 0.5 * u);
    let (gone, left) = (t - wait, end - t);
    if gone < up {
        speed * up * ramp((gone / up).max(0.0))
    } else if left < down {
        1.0 - speed * down * ramp((left / down).max(0.0))
    } else {
        speed * (gone - 0.5 * up)
    }
}

/// The same by hand: whoever pushes the dolly is never quite even.
pub fn pushed(seed: u32, t: f32, dur: f32) -> f32 {
    let k = travel(t, dur);
    k + 0.12 * k * (1.0 - k) * wander(seed ^ 0x7075, t / 1.4)
}

/// Smooth random curve with a spread of one. Every unit of `x` pulls it to a
/// new place, and it turns to the next before it has got there: a curve through
/// its knots would stand still at each of them.
fn wander(seed: u32, x: f32) -> f32 {
    /// What the mean of four knots, weighed so, has less of a spread than one.
    const EVENED: f32 = 1.445;
    let (i, f) = (x.floor(), x - x.floor());
    let g = 1.0 - f;
    let near = |f: f32| 4.0 - 6.0 * f * f + 3.0 * f * f * f;
    let knot = |k: f32| Rng::new(combine(seed, (i + k) as i32 as u32)).gauss();
    let sum = g * g * g * knot(-1.0) + near(f) * knot(0.0) + near(g) * knot(1.0) + f * f * f * knot(2.0);
    sum * (EVENED / 6.0)
}

/// Pulls per second of the slowest sway of a hand, how many octaves there are
/// from there up to its tremor, and how much smaller each is than the last.
const SWAYS: f32 = 0.4;
const OCTAVES: i32 = 6;
const FALLS: f32 = 0.55;

/// Deviation of a hand-held camera along one axis at time `t`, with a spread
/// of about one. Breath, balance and muscles all pull at it, the faster the
/// less, and never do all of them rest at once.
pub fn unrest(seed: u32, t: f32) -> f32 {
    let all = (0..OCTAVES).map(|k| em_base::power(FALLS, k) * wander(combine(seed, k as u32), t * SWAYS * em_base::power(2.0, k)));
    all.sum::<f32>() * (1.0 - FALLS * FALLS).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_start_and_end_at_rest() {
        for dur in [1.0f32, 4.0, 12.0] {
            assert_eq!((travel(0.0, dur), travel(dur, dur)), (0.0, 1.0));
            let n = (dur * 100.0) as usize;
            let x: Vec<f32> = (0..=n).map(|i| travel(dur * i as f32 / n as f32, dur)).collect();
            let v: Vec<f32> = x.windows(2).map(|w| (w[1] - w[0]) * n as f32).collect();
            assert!(v[0] < 0.01 && v[n - 1] < 0.01 && v.iter().all(|v| (-1e-3..2.0).contains(v)), "{dur}");
            // No jolts: the speed changes little from step to step.
            assert!(v.windows(2).all(|w| (w[1] - w[0]).abs() < 0.12), "{dur}");
        }
    }

    #[test]
    fn hands_drift_without_jumping_or_repeating() {
        let dt = 1.0 / 48.0;
        for seed in 0..6 {
            let x: Vec<f32> = (0..4800).map(|i| unrest(seed, i as f32 * dt)).collect();
            let rms = (x.iter().map(|v| v * v).sum::<f32>() / 4800.0).sqrt();
            assert!((0.6..1.5).contains(&rms), "{seed}: {rms}");
            assert!(x.windows(2).all(|w| (w[1] - w[0]).abs() < 0.2), "{seed}");
        }
        assert!((unrest(1, 3.0) - unrest(2, 3.0)).abs() > 1e-3);
    }

    #[test]
    fn hands_are_never_still_and_do_not_shake() {
        let at = |i: usize| [1, 2].map(|axis| unrest(axis, i as f32 / 24.0));
        let gone = |i: usize, n: usize| {
            let (a, b) = (at(i), at(i + n));
            (b[0] - a[0]).hypot(b[1] - a[1])
        };
        let mean = |n: usize| (0..4800).map(|i| gone(i, n)).sum::<f32>() / 4800.0;
        let step = mean(1);
        // The least it moves in a quarter of a second, in usual steps.
        let least = (0..4800).map(|i| (i..i + 6).map(|k| gone(k, 1)).sum::<f32>() / 6.0).fold(f32::INFINITY, f32::min);
        assert!(least > 0.2 * step, "rests at {least} of {step}");
        // Slow sway is most of it: in half a second it gets nearly as far as
        // twelve steps in a row would.
        assert!(mean(12) > 0.4 * 12.0 * step, "{} in twelve steps of {step}", mean(12));
    }
}
