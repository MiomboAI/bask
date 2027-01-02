//! Things touched, dropped, poured and stepped on. Struck bodies ring in
//! their own set of modes; liquids sound through the bubbles they trap.

use crate::dsp::*;
use crate::nature::{bubble_life, bubble_rise, bubbles};
use em_base::hash::{combine, Rng};
use em_scene::sound::Stuff;

/// How a material rings: lowest mode, ratios of the others, seconds to fade,
/// how much faster high modes fade, share of contact noise.
struct Body {
    hz: [f32; 2],
    modes: &'static [f32],
    fade: f32,
    slope: f32,
    noise: f32,
}

fn body(s: Stuff) -> Body {
    match s {
        // Rim modes of a cup: n(n^2-1)/sqrt(n^2+1) for n = 2 to 5. A handle or
        // an uneven wall splits every mode into a slightly detuned pair.
        Stuff::Glass => {
            Body { hz: [880.0, 1450.0], modes: &[1.0, 1.012, 2.83, 2.85, 5.42, 8.77], fade: 0.5, slope: 0.95, noise: 0.05 }
        }
        Stuff::Ceramic => {
            Body { hz: [1250.0, 1850.0], modes: &[1.0, 1.024, 2.83, 2.9, 5.42, 8.77, 1.73, 2.33], fade: 0.2, slope: 0.6, noise: 0.16 }
        }
        // A free bar, such as a spoon.
        Stuff::Metal => {
            Body { hz: [600.0, 1100.0], modes: &[1.0, 2.756, 5.404, 8.933, 13.34], fade: 0.7, slope: 0.6, noise: 0.08 }
        }
        Stuff::Wood => Body { hz: [190.0, 420.0], modes: &[1.0, 1.61, 2.4, 3.3, 4.7], fade: 0.06, slope: 0.35, noise: 0.35 },
        Stuff::Stone | Stuff::Gravel | Stuff::Snow => {
            Body { hz: [900.0, 1700.0], modes: &[1.0, 1.7, 2.6, 3.9], fade: 0.02, slope: 0.3, noise: 0.6 }
        }
    }
}

/// Two things meet: a hit and a few ever faster rebounds.
pub fn clink(stuff: Stuff, force: f32, seed: u32) -> Vec<f32> {
    let b = body(stuff);
    let mut rng = Rng::new(seed);
    let hz = rng.range(b.hz[0], b.hz[1]);
    let mut out = vec![0.0; samples(b.fade * 1.6 + 0.35)];
    let modes: Vec<(f32, f32, f32)> = b
        .modes
        .iter()
        .map(|r| {
            let r = r * rng.range(0.985, 1.015);
            // Harder blows excite more of the upper modes.
            let amp = rng.range(0.35, 1.0) / r.powf(1.3 - 0.8 * force);
            (hz * r, b.fade / r.powf(b.slope), amp)
        })
        .collect();
    let (mut t, mut gap, mut a) = (0.0, rng.range(0.035, 0.075), 1.0);
    for k in 0..1 + (rng.f() * 3.4) as usize {
        let tail = &mut out[samples(t)..];
        for (hz, fade, amp) in &modes {
            ring(tail, *hz, *fade, amp * a * rng.range(0.7, 1.0) * 0.4, 0.0);
        }
        burst(tail, combine(seed, k as u32), hz * 2.6, 0.7, 0.006, a * b.noise);
        t += gap;
        gap *= rng.range(0.45, 0.7);
        a *= rng.range(0.25, 0.5);
    }
    if stuff == Stuff::Wood {
        ring(&mut out, hz * 0.45, 0.09, 0.5, 0.0);
    }
    out
}

pub fn steps(n: usize, stuff: Stuff, force: f32, every: Option<f32>, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let mut rng = Rng::new(seed);
    let pace = every.unwrap_or(0.56 - 0.08 * force).max(0.15);
    let mut t = if every.is_some() { 0.0 } else { 0.15 };
    let mut k = 0u32;
    while samples(t) < n {
        let mut one = vec![0.0; samples(0.42)];
        let s = combine(seed, k);
        let a = rng.range(0.75, 1.0);
        match stuff {
            Stuff::Gravel | Stuff::Snow => {
                // Weight rolls from heel to toe over many grains.
                let (count, hz, life) = if stuff == Stuff::Snow { (420, 1100.0, 0.007) } else { (130, 2600.0, 0.011) };
                for g in 0..count {
                    let u = rng.f();
                    let when = 0.03 + 0.27 * u;
                    let push = ((u - 0.18) / 0.12).powi(2).min(((u - 0.72) / 0.2).powi(2));
                    let amp = (-push).exp() * rng.f().powi(3) * 0.5;
                    burst(&mut one[samples(when)..], combine(s, g), hz * rng.range(0.5, 1.8), 1.4, life * rng.range(0.6, 2.0), amp);
                }
            }
            _ => {
                let b = body(stuff);
                let hz = b.hz[0] * rng.range(0.55, 0.7);
                for (when, amp) in [(0.0, 1.0), (rng.range(0.085, 0.115), 0.45)] {
                    let tail = &mut one[samples(when)..];
                    ring(tail, rng.range(70.0, 95.0), 0.09, amp, 0.0);
                    ring(tail, hz, b.fade.min(0.07), amp * 0.35, 0.0);
                    ring(tail, hz * 2.3, b.fade.min(0.05), amp * 0.2, 0.0);
                    burst(tail, combine(s, 7), 1700.0, 0.6, 0.018, amp * 0.25);
                }
                // The sole drags a little: friction is brightest above 9 kHz.
                burst(&mut one[samples(0.12)..], combine(s, 8), 9000.0, 0.5, 0.12, 0.02);
            }
        }
        out.add(samples(t), &one, a, if k % 2 == 0 { -0.08 } else { 0.08 });
        t += pace * rng.range(0.96, 1.04);
        k += 1;
    }
    out
}

/// Liquid running into a vessel: bubbles heard through the shrinking column
/// of air above them.
pub fn pour(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let end = n as f32 / RATE;
    let flow = |t: f32| {
        let u = t / end;
        (u * 18.0).min(1.0) * ((1.0 - u) * 7.0).clamp(0.0, 1.0).powf(1.5)
    };
    bubbles(&mut out, seed, |t| 1.0 + (180.0 + 420.0 * force) * flow(t) * (0.55 + 0.9 * swell(seed, t * 7.0)), [0.45, 3.2], 1.6, 0.12);
    let mut jet = Noise::new(seed ^ 0x7e7);
    let (mut a, mut b) = (OnePole::new(2600.0), Svf::new(700.0, 0.6));
    let depth = 0.095;
    let mut col = [Svf::new(900.0, 9.0), Svf::new(2700.0, 7.0), Svf::new(4500.0, 6.0)];
    for i in 0..n {
        let t = i as f32 / RATE;
        if i % 64 == 0 {
            // A tube closed at one end, a little longer than it looks.
            let air = depth * (1.0 - 0.72 * (t / end)) + 0.02;
            let hz = 343.0 / (4.0 * air);
            col.iter_mut().zip([1.0, 3.0, 5.0]).zip([9.0, 7.0, 6.0]).for_each(|((c, k), q)| c.tune(hz * k, q));
        }
        let x = (out.l[i] + out.r[i]) * 0.5 + b.high(a.low(jet.next())) * 0.035 * flow(t);
        let y = 1.5 * col[0].band(x) + 0.7 * col[1].band(x) + 0.35 * col[2].band(x);
        out.l[i] = 0.45 * out.l[i] + y;
        out.r[i] = 0.45 * out.r[i] + y;
    }
    out
}

pub fn drip(force: f32, seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut out = vec![0.0; samples(0.5)];
    let hz = rng.range(700.0, 1500.0) * (1.2 - 0.4 * force);
    burst(&mut out, seed, 3500.0, 0.8, 0.004, 0.12);
    // The cavity closes a few hundredths after the impact and sings upward.
    for (when, hz, amp) in [(0.018, hz, 0.8), (rng.range(0.07, 0.12), hz * rng.range(1.5, 2.2), 0.25)] {
        let life = bubble_life(hz);
        ring(&mut out[samples(when)..], hz, life, amp, bubble_rise(life));
    }
    out
}

pub fn splash(force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(samples(1.6));
    let mut rng = Rng::new(seed);
    let mut hit = vec![0.0; samples(0.5)];
    burst(&mut hit, seed, 900.0 + 900.0 * force, 0.5, 0.16 + 0.2 * force, 0.9);
    ring(&mut hit[samples(0.03)..], rng.range(150.0, 260.0), 0.16, 0.7 * force, 2.0);
    ring(&mut hit[samples(0.06)..], rng.range(380.0, 620.0), 0.1, 0.4, 3.5);
    out.add(0, &hit, 0.8, 0.0);
    // Droplets come down again.
    let mut rain = Stereo::silent(out.len());
    bubbles(&mut rain, seed ^ 1, |t| 420.0 * force * ((t - 0.12).max(0.0) * 9.0).min(1.0) * (-t * 4.0).exp() + 0.5, [0.5, 4.0], 1.6, 0.6);
    out.mix(0, &rain, 0.9);
    out
}

/// A sheet of paper lifted, turned and laid down.
pub fn page(seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let len = rng.range(0.55, 0.8);
    let mut out = vec![0.0; samples(len + 0.15)];
    let (mut noise, mut hp, mut lp) = (Noise::new(seed), Svf::new(900.0, 0.6), Svf::new(5200.0, 0.8));
    for (i, o) in out.iter_mut().take(samples(len)).enumerate() {
        let u = i as f32 / RATE / len;
        let sweep = (-((u - 0.35) / 0.16).powi(2)).exp() + 0.7 * (-((u - 0.86) / 0.06).powi(2)).exp();
        let crackle = 0.35 + 0.65 * swell(seed, u * 60.0).powi(2);
        *o = lp.low(hp.high(noise.next())) * sweep * crackle * 0.5;
    }
    for k in 0..26 {
        let u = rng.f();
        burst(&mut out[samples(u * len)..], combine(seed, k), rng.range(1800.0, 6000.0), 1.6, 0.006, rng.f().powi(3) * 0.35);
    }
    out
}

/// Fabric moving against itself.
pub fn cloth(force: f32, seed: u32) -> Vec<f32> {
    let len = 0.7 + 0.5 * force;
    let (mut noise, mut hp, mut lp) = (Noise::new(seed), Svf::new(260.0, 0.6), OnePole::new(1900.0));
    (0..samples(len))
        .map(|i| {
            let u = i as f32 / RATE / len;
            let sway = (u * std::f32::consts::PI).sin() * (0.3 + 0.7 * swell(seed, u * 7.0)) * (0.7 + 0.3 * wander(seed, u * 90.0));
            lp.low(hp.high(noise.next())) * sway * 0.5
        })
        .collect()
}

/// A small bronze bell: partials in the proportions bell founders tune to.
pub fn bell(force: f32, seed: u32) -> Vec<f32> {
    let hz = Rng::new(seed).range(620.0, 880.0);
    let mut out = vec![0.0; samples(5.5)];
    let set = [(0.5, 1.0, 5.0), (1.0, 0.8, 3.6), (1.19, 0.55, 2.8), (1.5, 0.35, 2.0), (2.0, 0.7, 2.2), (2.51, 0.3, 1.3), (2.66, 0.22, 1.1), (3.01, 0.25, 0.9), (4.17, 0.18, 0.6)];
    for (r, a, t) in set {
        // Never perfectly round, so every mode is a slowly beating pair.
        ring(&mut out, hz * r, t, a * 0.22 * (0.4 + 0.6 * force), 0.0);
        ring(&mut out, hz * r * 1.0016, t * 0.9, a * 0.12, 0.0);
    }
    burst(&mut out, seed, hz * 5.0, 0.8, 0.012, 0.15 * force);
    out
}

/// A mechanical clock: two ticks a second, or one every `every` seconds from
/// the very beginning, so that it can keep time with a picture.
pub fn clock(n: usize, every: Option<f32>, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let mut t = if every.is_some() { 0.0 } else { 0.3 };
    let mut k = 0u32;
    while samples(t) < n {
        let mut one = vec![0.0; samples(0.12)];
        let up = if k % 2 == 0 { 1.0 } else { 0.86 };
        for (hz, fade, a) in [(3150.0, 0.018, 0.5), (4700.0, 0.012, 0.3), (1240.0, 0.03, 0.35), (420.0, 0.05, 0.3)] {
            ring(&mut one, hz * up, fade, a, 0.0);
        }
        burst(&mut one, combine(seed, k), 3800.0 * up, 0.8, 0.004, 0.35);
        // The escapement lets go in two stages.
        burst(&mut one[samples(0.013)..], combine(seed, k ^ 0x80), 2600.0 * up, 1.2, 0.006, 0.2);
        out.add(samples(t), &one, 0.5, 0.0);
        t += every.unwrap_or(0.5).max(0.05);
        k += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loud(x: &Stereo, from: f32, to: f32) -> f32 {
        let part = &x.l[samples(from)..samples(to)];
        10.0 * (part.iter().map(|v| v * v).sum::<f32>() / part.len() as f32).log10()
    }

    #[test]
    fn a_pour_is_heard_from_its_beginning() {
        for seed in 0..20 {
            let x = pour(samples(4.0), 0.4, seed);
            let (begun, full) = (loud(&x, 0.2, 0.5), loud(&x, 1.0, 3.0));
            assert!(begun > full - 9.0, "{seed}: {begun} {full}");
        }
    }

    #[test]
    fn a_splash_rains_down_again() {
        // Single splashes differ: the droplets of many.
        let fall = |seed| {
            let x = splash(0.8, seed);
            loud(&x, 0.45, 0.8) - loud(&x, 0.05, 0.2)
        };
        let mean = (0..40).map(fall).sum::<f32>() / 40.0;
        assert!(mean > -12.0, "{mean}");
    }
}
