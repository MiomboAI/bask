//! Weather, water, fire and animals.

use crate::dsp::*;
use em_base::hash::{combine, Rng};
use std::f32::consts::TAU;

/// Loudness of the nearest of many scattered sources: few close, many far.
fn nearness(u: f32) -> f32 {
    (0.03 / (1.0 - u).max(1e-4).sqrt()).min(1.0)
}

/// Seconds for a bubble of pitch `hz` to fade: heat lost to the water and
/// sound radiated, after Moss and others 2010.
pub(crate) fn bubble_life(hz: f32) -> f32 {
    2.199 / (hz * ((2.25e-7 * hz).sqrt() + 0.0139))
}

/// How fast its pitch climbs as it nears the surface, per second.
pub(crate) fn bubble_rise(life: f32) -> f32 {
    0.69 / life
}

/// Bubbles closing in water: the sound of every small splash. Radii follow a
/// power law; pitch is inversely proportional to radius.
pub(crate) fn bubbles(out: &mut Stereo, seed: u32, rate: impl Fn(f32) -> f32, [small, large]: [f32; 2], slope: f32, width: f32) {
    let n = out.len();
    let mut rng = Rng::new(seed ^ 0xb0b);
    let mut one = vec![0.0; samples(0.4)];
    for at in events(seed, n, rate) {
        let u = rng.f();
        let e = 1.0 - slope;
        let mm = (small.powf(e) + (large.powf(e) - small.powf(e)) * u).powf(1.0 / e);
        let hz = 3280.0 / mm;
        let life = bubble_life(hz).min(0.35);
        let len = samples(life * 1.1).min(one.len());
        one[..len].fill(0.0);
        ring(&mut one[..len], hz, life, (mm / large).powf(0.8) * rng.range(0.15, 1.0).powi(2), rng.range(0.3, 1.7) * bubble_rise(life));
        out.add(at, &one[..len], 1.0, rng.range(-width, width));
    }
}

/// Noise for each ear, partly shared, through `f`.
fn wash(out: &mut Stereo, seed: u32, shared: f32, mut f: impl FnMut(usize, usize, f32) -> f32) {
    for (k, side) in out.sides().into_iter().enumerate() {
        let (mut own, mut both) = (Noise::new(combine(seed, k as u32 + 1)), Noise::new(combine(seed, 9)));
        for (i, o) in side.iter_mut().enumerate() {
            let x = own.next() * (1.0 - shared).sqrt() + both.next() * shared.sqrt();
            *o += f(k, i, x);
        }
    }
}

pub fn rain(n: usize, force: f32, seed: u32) -> Stereo {
    // Drops too far away to be told apart. Spectrum and evenness follow
    // field recordings (see examples/texture.rs).
    let mut far = Stereo::silent(n);
    let mut f = [(); 2].map(|_| (OnePole::new(380.0), OnePole::new(9000.0), OnePole::new(16_000.0)));
    wash(&mut far, seed, 0.2, |k, _, x| {
        let (hp, lp, air) = &mut f[k];
        air.low(lp.low(hp.high(x) + 0.12 * x))
    });
    far.shape(|t| 0.8 + 0.4 * swell(seed ^ 3, t * 0.35));
    let mut out = far.level(-21.0);
    // Near ones: a tick on something hard, sometimes a bubble in a puddle.
    let mut near = Stereo::silent(n);
    let mut rng = Rng::new(seed ^ 0xd0);
    let mut one = vec![0.0; samples(0.09)];
    for (i, at) in events(seed ^ 0x77, n, |_| 90.0 + 1100.0 * force * force).into_iter().enumerate() {
        one.fill(0.0);
        let a = nearness(rng.f()).min(0.3);
        let hz = 700.0 * 9f32.powf(rng.f());
        burst(&mut one, combine(seed, i as u32), hz, rng.range(0.5, 1.2), rng.range(0.004, 0.018), a);
        if rng.f() < 0.15 {
            let hz = rng.range(700.0, 3000.0);
            let life = bubble_life(hz);
            ring(&mut one[samples(0.004)..], hz, life, a * 0.25, bubble_rise(life));
        }
        near.add(at, &one, 1.0, rng.range(-0.9, 0.9));
    }
    out.mix(0, &near.level(-26.0), 1.0);
    out
}

pub fn sea(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let mut rng = Rng::new(seed);
    let end = n as f32 / RATE;
    // Two interleaved trains of breakers, begun before the first sample.
    for train in 0..2u32 {
        let mut t = -9.0 * rng.f();
        let mut k = 0;
        while t < end {
            let (rise, fall) = (rng.range(0.7, 1.7), rng.range(2.4, 4.4));
            let size = (0.45 + 0.55 * rng.f()) * (0.5 + 0.5 * force);
            breaker(&mut out, combine(seed, train * 4096 + k), t, rise, fall, size, rng.range(-0.8, 0.8));
            t += rng.range(6.5, 11.0);
            k += 1;
        }
    }
    let out = out.level(-20.0);
    // Everything breaking further along the shore.
    let mut far = Stereo::silent(n);
    let mut f = [(); 2].map(|_| (OnePole::new(260.0), OnePole::new(900.0), Svf::new(45.0, 0.7)));
    wash(&mut far, seed ^ 0xfa, 0.4, |k, _, x| {
        let (a, b, hp) = &mut f[k];
        hp.high(a.low(x) + 0.25 * b.low(x))
    });
    far.shape(|t| 0.6 + 0.8 * swell(seed ^ 5, t * 0.12));
    let mut out = out;
    out.mix(0, &far.level(-25.0), 1.0);
    out
}

/// One wave: it steepens, falls over along the beach, and hisses out.
fn breaker(out: &mut Stereo, seed: u32, start: f32, rise: f32, fall: f32, size: f32, pan: f32) {
    // The hiss of the water running back outlasts the roar.
    let back = 1.7 * fall;
    let total = samples(rise + back);
    let skip = samples(-start);
    if skip >= total {
        return;
    }
    let at = samples(start);
    for (k, side) in out.sides().into_iter().enumerate() {
        // It breaks from one side to the other, not everywhere at once.
        let lag = (pan * (k as f32 * 2.0 - 1.0)) * 0.35;
        let mut noise = Noise::new(combine(seed, k as u32));
        let (mut roar, mut hiss, mut fizz) = (Svf::new(300.0, 0.6), Svf::new(2600.0, 0.6), OnePole::new(9500.0));
        let (mut env, mut foam) = (0.0f32, 0.0f32);
        let gain = 1.0 - 0.45 * (pan * (k as f32 * 2.0 - 1.0)).max(0.0);
        for i in 0..total {
            let t = i as f32 / RATE - lag;
            if i % 64 == 0 {
                let u = t - rise;
                env = if u < 0.0 { (1.0 + u / rise).max(0.0).powi(3) } else { (-u / fall * 3.6).exp() };
                let late = ((t - rise + 0.4) / 1.4).clamp(0.0, 1.0);
                foam = late * late * (3.0 - 2.0 * late) * (-(t - rise).max(0.0) / back * 3.6).exp();
                roar.tune(180.0 + 3800.0 * env.powf(1.3) * size, 0.55);
            }
            let x = noise.next();
            // Foam is countless popping bubbles: noise with a rough envelope.
            let pop = noise.next();
            let y = roar.low(x) * env * size + fizz.low(hiss.high(x * (0.35 + 0.9 * pop * pop))) * foam * 0.16 * size;
            if i >= skip {
                if let Some(o) = side.get_mut(at + i - skip) {
                    *o += y * gain;
                }
            }
        }
    }
}

pub fn wind(n: usize, force: f32, seed: u32) -> Stereo {
    let gust = |t: f32| (0.4 + 0.6 * swell(seed, t * 0.22)).powf(1.3) * (0.4 + 0.6 * force);
    // Air tearing past edges: broad resonances that follow the speed.
    let mut body = Stereo::silent(n);
    let mut f = [(); 2].map(|_| [Svf::new(300.0, 1.2), Svf::new(600.0, 2.5), Svf::new(110.0, 0.7)]);
    let mut g = 0.0;
    wash(&mut body, seed, 0.35, |k, i, x| {
        let [a, b, low] = &mut f[k];
        if i % 64 == 0 {
            let t = i as f32 / RATE;
            g = gust(t + k as f32 * 0.12);
            a.tune(160.0 + 520.0 * g + 60.0 * wander(seed ^ 1, t * 0.7), 1.1);
            b.tune(380.0 + 900.0 * g + 150.0 * wander(seed ^ 2, t * 0.5), 2.2 + 1.5 * g);
        }
        a.band(x) * g + b.band(x) * g * g * 0.45 + low.low(x) * (0.3 + g) * 0.9
    });
    let mut out = body.level(-20.0);
    // Leaves and grass answer the gusts a little later.
    let mut leaves = Stereo::silent(n);
    let mut f = [(); 2].map(|_| (Svf::new(2600.0, 0.5), OnePole::new(7000.0)));
    let (mut flutter, mut g) = (0.0f32, 0.0);
    wash(&mut leaves, seed ^ 0x1eaf, 0.1, |k, i, x| {
        let (hp, lp) = &mut f[k];
        if i % 64 == 0 {
            let t = i as f32 / RATE - 0.25;
            g = gust(t).powf(1.5);
            flutter = 0.75 + 0.25 * wander(combine(seed, k as u32), t * 17.0);
        }
        lp.low(hp.high(x)) * g * flutter
    });
    out.mix(0, &leaves.level(-32.0 + 6.0 * force), 1.0);
    out
}

pub fn fire(n: usize, force: f32, seed: u32) -> Stereo {
    // The draught: low flutter and a little hiss.
    let mut out = Stereo::silent(n);
    let mut f = [(); 2].map(|_| (OnePole::new(150.0), OnePole::new(420.0), Svf::new(3800.0, 0.6)));
    let (mut a, mut h) = (0.0, 0.0);
    wash(&mut out, seed, 0.6, |k, i, x| {
        let (lo, mid, hi) = &mut f[k];
        if i % 64 == 0 {
            let t = i as f32 / RATE;
            a = 0.5 + 0.35 * wander(seed ^ 4, t * 9.0) + 0.3 * wander(seed ^ 5, t * 2.0);
            h = swell(seed ^ 6, t * 0.6).powi(2);
        }
        lo.low(x) * a * 2.0 + mid.low(x) * a * 0.35 + hi.high(x) * h * 0.02
    });
    let mut out = out.level(-28.0);
    // Wood bursting: clusters of cracks, most of them small.
    let mut rng = Rng::new(seed ^ 0xf1);
    let mut cracks = Stereo::silent(n);
    let mut one = vec![0.0; samples(0.12)];
    let rate = |t: f32| 1.5 + 26.0 * (0.4 + 0.6 * force) * swell(seed ^ 8, t * 0.9).powi(3);
    for (i, at) in events(seed ^ 0x99, n, rate).into_iter().enumerate() {
        one.fill(0.0);
        let a = nearness(rng.f());
        let s = combine(seed ^ 0xc, i as u32);
        burst(&mut one, s, rng.range(1100.0, 5200.0), rng.range(0.8, 2.5), rng.range(0.002, 0.012), a);
        burst(&mut one, s ^ 1, rng.range(500.0, 1500.0), 1.5, rng.range(0.008, 0.03), a * 0.5);
        if a > 0.25 {
            ring(&mut one, rng.range(140.0, 380.0), 0.07, a * 0.35, 0.0);
        }
        cracks.add(at, &one, 1.0, rng.range(-0.5, 0.5));
    }
    out.mix(0, &cracks.level(-24.0), 1.0);
    out
}

pub fn stream(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let flow = |t: f32| (260.0 + 900.0 * force) * (0.5 + swell(seed, t * 1.4));
    bubbles(&mut out, seed, flow, [0.5, 6.0], 1.7, 0.9);
    let mut out = out.level(-21.0);
    let mut rush = Stereo::silent(n);
    let mut f = [(); 2].map(|_| (Svf::new(350.0, 0.6), OnePole::new(2200.0)));
    wash(&mut rush, seed ^ 2, 0.3, |k, _, x| f[k].1.low(f[k].0.high(x)));
    out.mix(0, &rush.level(-30.0 + 7.0 * force), 1.0);
    out
}

pub fn thunder(n: usize, force: f32, seed: u32) -> Stereo {
    // Sound from a long crooked channel arrives over seconds, the far parts
    // last and dullest.
    let mut out = Stereo::silent(n);
    let mut rng = Rng::new(seed);
    for k in 0..46 {
        let late = rng.f().powf(1.7);
        let at = samples(late * 5.5);
        let len = samples(0.5 + 1.8 * late);
        let cut = (2400.0 * force * (-late * 5.0).exp()).max(55.0);
        let (mut noise, mut f, mut g) = (Noise::new(combine(seed, k)), Svf::new(cut, 0.6), Svf::new(28.0, 0.7));
        let one: Vec<f32> = (0..len)
            .map(|i| {
                let u = i as f32 / len as f32;
                g.high(f.low(noise.next())) * (u * 14.0).min(1.0) * (1.0 - u).powi(2) * (90.0 / cut).powf(0.15)
            })
            .collect();
        out.add(at, &one, rng.range(0.3, 1.0) * (1.0 - 0.6 * late), rng.range(-0.7, 0.7));
    }
    out.level(-19.0)
}

/// Songs as sequences of whistled syllables: (start pitch, end pitch, bend,
/// length, pause after), kHz and seconds.
type Syllable = (f32, f32, f32, f32, f32);

fn phrase(species: u32, rng: &mut Rng) -> Vec<Syllable> {
    match species % 5 {
        // Tit: two alternating notes, strictly repeated.
        0 => (0..rng.range(3.0, 6.0) as usize)
            .flat_map(|_| [(4.7, 4.5, 0.1, 0.09, 0.05), (3.5, 3.4, 0.0, 0.12, 0.07)])
            .collect(),
        // Robin: unhurried, varied, silvery.
        1 => (0..rng.range(5.0, 11.0) as usize)
            .map(|_| {
                let f = rng.range(2.4, 5.6);
                (f, f * rng.range(0.7, 1.35), rng.range(-0.5, 0.5), rng.range(0.05, 0.22), rng.range(0.02, 0.12))
            })
            .collect(),
        // Finch: an accelerating descent and a flourish.
        2 => {
            let count = rng.range(8.0, 13.0) as usize;
            let mut v: Vec<Syllable> = (0..count)
                .map(|i| {
                    let u = i as f32 / count as f32;
                    (5.6 - 2.2 * u, 4.4 - 1.9 * u, 0.2, 0.09 - 0.035 * u, 0.05 - 0.03 * u)
                })
                .collect();
            v.extend([(2.8, 4.9, 0.4, 0.13, 0.02), (4.6, 2.9, -0.2, 0.16, 0.0)]);
            v
        }
        // Sparrow: single rough chirps.
        3 => (0..rng.range(1.0, 5.0) as usize)
            .map(|_| (rng.range(3.0, 3.8), rng.range(2.6, 4.4), rng.range(0.3, 0.9), 0.07, rng.range(0.18, 0.4)))
            .collect(),
        // Blackbird: low, flute-like, ending in a scratch.
        _ => {
            let mut v: Vec<Syllable> = (0..rng.range(3.0, 6.0) as usize)
                .map(|_| {
                    let f = rng.range(1.7, 2.7);
                    (f, f * rng.range(0.85, 1.2), rng.range(-0.15, 0.15), rng.range(0.12, 0.3), rng.range(0.02, 0.06))
                })
                .collect();
            v.extend((0..3).map(|_| (rng.range(4.5, 6.5), rng.range(4.0, 7.0), 0.8, 0.04, 0.015)));
            v
        }
    }
}

pub fn birds(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let end = n as f32 / RATE;
    for bird in 0..(3.0 + 7.0 * force) as u32 {
        let mut rng = Rng::new(combine(seed, bird));
        let (species, pitch, pan) = (rng.u32() % 5, rng.range(0.92, 1.08), rng.range(-0.95, 0.95));
        let far = rng.f().sqrt();
        let gain = 0.5 / (1.0 + 7.0 * far);
        let mut voice = vec![0.0; n];
        let mut t = rng.range(-2.0, 5.0);
        while t < end {
            // A bird repeats its phrase, with small changes.
            for (a, b, bend, len, gap) in phrase(species, &mut rng) {
                if t >= 0.0 {
                    whistle(&mut voice, samples(t), [a, b].map(|k| k * 1000.0 * pitch), bend, len, rng.range(0.6, 1.0));
                }
                t += len + gap;
            }
            t += rng.range(1.5, 7.0) * (1.4 - 0.7 * force);
        }
        let mut air = OnePole::new(14_000.0 - 9_500.0 * far);
        voice.iter_mut().for_each(|x| *x = air.low(*x));
        out.add(0, &voice, gain, pan);
    }
    out.level(-32.0 + 4.0 * force)
}

fn whistle(out: &mut [f32], at: usize, [a, b]: [f32; 2], bend: f32, len: f32, amp: f32) {
    let n = samples(len);
    let mut phase = 0.0f32;
    for (i, o) in out.iter_mut().skip(at).take(n).enumerate() {
        let u = i as f32 / n as f32;
        let hz = a + (b - a) * u + bend * (a - b).abs().max(600.0) * (u * std::f32::consts::PI).sin();
        phase = (phase + TAU * hz / RATE) % TAU;
        let env = (u * 9.0).min(1.0) * ((1.0 - u) * 5.0).min(1.0);
        // A trace of second harmonic keeps it from sounding like a test tone.
        *o += (phase.sin() + 0.06 * (2.0 * phase).sin()) * env * env * amp;
    }
}

pub fn crickets(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    for c in 0..(3.0 + 9.0 * force) as u32 {
        let mut rng = Rng::new(combine(seed, c));
        let (hz, pulses) = (rng.range(4100.0, 4900.0), 2 + rng.u32() % 3);
        let (beat, rate) = (rng.range(0.028, 0.036), rng.range(0.34, 0.62));
        let far = rng.f().sqrt();
        let mut voice = vec![0.0f32; n];
        let mut t = rng.f() * rate;
        while samples(t) < n {
            // Individuals fall silent now and then.
            if wander(combine(seed, c ^ 0x100), t * 0.15) > -0.55 {
                for p in 0..pulses {
                    let at = samples(t + p as f32 * beat);
                    let len = samples(beat * 0.72);
                    for i in 0..len.min(n.saturating_sub(at)) {
                        let u = i as f32 / len as f32;
                        let e = (u * std::f32::consts::PI).sin().powf(0.7);
                        voice[at + i] += (TAU * hz * i as f32 / RATE).sin() * e;
                    }
                }
            }
            t += rate * rng.range(0.96, 1.05);
        }
        out.add(0, &voice, 1.0 / (1.0 + 6.0 * far), rng.range(-1.0, 1.0));
    }
    out.level(-34.0 + 4.0 * force)
}

/// A few bees drifting among flowers: warm wing-beat buzz with harmonics,
/// gentle stereo wander, and brief quiet pauses when perched.
pub fn bees(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let count = (2.0 + 4.0 * force) as u32;
    for b in 0..count {
        let mut rng = Rng::new(combine(seed ^ 0xb3e, b));
        let base_hz = rng.range(185.0, 240.0);
        let rate_pan = rng.range(0.18, 0.42);
        let rate_prox = rng.range(0.22, 0.55);
        let phase0 = rng.range(0.0, TAU);
        let mut phase = phase0;
        let mut flt = Svf::new(rng.range(520.0, 780.0), 1.4);
        let mut lp = OnePole::new(2600.0);
        let mut voice = Stereo::silent(n);
        let (mut prox, mut pan, mut hz) = (0.0f32, 0.0f32, base_hz);
        let (mut left, mut right) = (vec![0.0f32; n], vec![0.0f32; n]);
        for i in 0..n {
            if i % 64 == 0 {
                let t = i as f32 / RATE;
                let w = wander(combine(seed, b ^ 0x41), t * rate_prox);
                // Smooth flights separated by brief silent perches on a floret.
                prox = ((w + 0.35).max(0.0) / 1.35).powf(1.8);
                pan = (wander(combine(seed, b ^ 0x73), t * rate_pan) * 0.95).clamp(-0.95, 0.95);
                let pitch = 1.0 + 0.055 * wander(combine(seed, b ^ 0x95), t * 1.1) + 0.03 * prox;
                hz = base_hz * pitch;
            }
            phase = (phase + TAU * hz / RATE) % TAU;
            let raw = 0.55 * phase.sin() + 0.40 * (2.0 * phase).sin() + 0.28 * (3.0 * phase).sin() + 0.16 * (4.0 * phase).sin() + 0.08 * (5.0 * phase).sin();
            let s = lp.low(raw * 0.35 + flt.band(raw) * 0.95) * prox;
            let a = (pan + 1.0) * 0.25 * std::f32::consts::PI;
            left[i] = s * a.cos();
            right[i] = s * a.sin();
        }
        voice.add(0, &left, 1.0, -1.0);
        voice.add(0, &right, 1.0, 1.0);
        out.mix(0, &voice, 0.7 / (count as f32).sqrt());
    }
    out.level(-33.0 + 5.0 * force)
}

/// A skylark high over open fields: continuous sparkling aerial cascade of rapid
/// liquid trills and rising/falling whistles softened by distance.
pub fn lark(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let end = n as f32 / RATE;
    let mut rng = Rng::new(seed ^ 0x1a4c);
    let pan = rng.range(-0.65, 0.65);
    let mut voice = vec![0.0; n];
    let mut t = rng.range(0.15, 0.9);
    while t < end {
        let burst = rng.range(1.6, 3.8);
        let until = (t + burst).min(end);
        let mut center = rng.range(3.2, 5.1);
        while t < until {
            let motif = rng.u32() % 3;
            let reps = if motif == 0 { rng.range(3.0, 7.0) as usize } else { rng.range(2.0, 4.0) as usize };
            let a = (center + rng.range(-0.7, 0.8)).clamp(2.5, 6.0);
            let b = (a * rng.range(0.76, 1.28)).clamp(2.4, 6.3);
            let len = rng.range(0.032, 0.085);
            let gap = rng.range(0.012, 0.038);
            for _ in 0..reps {
                if t >= until {
                    break;
                }
                whistle(&mut voice, samples(t), [a * 1000.0, b * 1000.0], rng.range(-0.5, 0.6), len, rng.range(0.45, 0.95));
                t += len + gap;
            }
            center = (center + rng.range(-0.45, 0.45)).clamp(3.0, 5.3);
        }
        t += rng.range(0.45, 1.4) * (1.3 - 0.5 * force);
    }
    let mut air = OnePole::new(4200.0);
    voice.iter_mut().for_each(|x| *x = air.low(*x));
    out.add(0, &voice, 0.45, pan);
    out.level(-34.0 + 4.0 * force)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bees_and_lark_produce_finite_stereo_audio() {
        let n = samples(3.0);
        for s in [bees(n, 0.4, 7), lark(n, 0.3, 11)] {
            let peak = s.l.iter().chain(&s.r).fold(0.0f32, |m, &x| {
                assert!(x.is_finite());
                m.max(x.abs())
            });
            assert!(peak > 1e-4 && peak < 1.0, "peak={peak}");
        }
    }
}
