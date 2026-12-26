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

/// Seconds between corrections, and how long one takes.
const BEAT: f32 = 1.5;
const TURN: f32 = 0.6;

/// Minimum-jerk step from 0 to 1, the profile of a deliberate movement.
fn reach(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (10.0 - u * (15.0 - 6.0 * u))
}

/// Smooth random curve through one normal variate per unit of `x`.
fn wander(seed: u32, x: f32) -> f32 {
    let knot = |i: f32| Rng::new(combine(seed, i as i32 as u32)).gauss();
    let i = x.floor();
    knot(i) + (knot(i + 1.0) - knot(i)) * reach(x - i)
}

/// Deviation of a hand-held camera along one axis at time `t`, with a spread
/// of about one. The body sways, the aim drifts off, and every second or two
/// the operator brings it back, never quite to the same place. A trace of
/// tremor lies on top.
pub fn unrest(seed: u32, t: f32) -> f32 {
    let at = |i: f32| {
        let mut r = Rng::new(combine(seed ^ 0x6869, i as i32 as u32));
        let start = (i + 0.5 * r.f()) * BEAT;
        (start, 0.45 * r.gauss() + 0.5 * r.gauss() * (t - start))
    };
    let mut i = (t / BEAT).floor();
    if t < at(i).0 {
        i -= 1.0;
    }
    let ((start, new), (_, old)) = (at(i), at(i - 1.0));
    let aim = old + (new - old) * reach((t - start) / TURN);
    0.75 * wander(seed ^ 0x7377, t / 2.7) + aim + 0.025 * wander(seed ^ 0x7472, t * 14.0)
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
            assert!(x.windows(2).all(|w| (w[1] - w[0]).abs() < 0.35), "{seed}");
        }
        assert!((unrest(1, 3.0) - unrest(2, 3.0)).abs() > 1e-3);
    }
}
