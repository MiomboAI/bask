//! Places with people in them: rooms, cafes, streets.

use crate::dsp::*;
use crate::foley;
use em_base::hash::{combine, Rng};
use em_base::par;
use em_scene::sound::Stuff;

/// A quiet room is never silent: air, distant traffic, a refrigerator. The
/// spectrum follows the noise criterion curve of a quiet home, NC-25.
pub fn room(n: usize, _: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    for (k, side) in out.sides().into_iter().enumerate() {
        let mut noise = Noise::new(combine(seed, k as u32));
        let (mut rumble, mut air, mut hp) = (Svf::new(50.0, 0.7), OnePole::new(100.0), Svf::new(28.0, 0.7));
        for o in side.iter_mut() {
            let x = noise.next();
            *o = hp.high(1.6 * rumble.low(x) + 0.15 * air.low(x));
        }
    }
    let mut out = out.level(-42.0);
    // Mains hum of some appliance, slightly uneven.
    let mut hum = vec![0.0; n];
    for (hz, a) in [(100.0, 1.0), (200.0, 0.4), (300.0, 0.18), (50.0, 0.5)] {
        let w = std::f64::consts::TAU * hz / RATE as f64;
        for (i, o) in hum.iter_mut().enumerate() {
            *o += (w * i as f64).sin() as f32 * a;
        }
    }
    out.add(0, &hum, db(-60.0), 0.6);
    out.shape(|t| 0.85 + 0.3 * swell(seed, t * 0.2));
    out
}

/// First three formants of common vowels, Hz.
const VOWELS: [[f32; 3]; 7] = [
    [730.0, 1090.0, 2440.0],
    [570.0, 840.0, 2410.0],
    [530.0, 1840.0, 2480.0],
    [390.0, 1990.0, 2550.0],
    [300.0, 870.0, 2240.0],
    [500.0, 1500.0, 2500.0],
    [640.0, 1190.0, 2390.0],
];

/// Someone talking, without words: a buzzing source with the melody and
/// rhythm of speech through three moving resonances.
fn talker(n: usize, seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let high = rng.f() < 0.5;
    let pitch = if high { rng.range(175.0, 230.0) } else { rng.range(92.0, 135.0) };
    let size = if high { 1.16 } else { 1.0 };
    let mut out = vec![0.0f32; n];
    let mut at = samples(rng.range(0.0, 3.0));
    let mut noise = Noise::new(seed ^ 0x5b);
    let mut phase = 0.0f32;
    let mut f = [Svf::new(500.0, 6.0), Svf::new(1500.0, 11.0), Svf::new(2500.0, 14.0)];
    let mut soft = OnePole::new(900.0);
    // Lips radiate high notes better than low ones.
    let mut lips = OnePole::new(850.0);
    let mut hiss = Svf::new(4200.0, 1.0);
    let mut now = VOWELS[5];
    while at < n {
        let syllables = rng.range(4.0, 17.0) as usize;
        let start = rng.range(1.05, 1.3);
        for s in 0..syllables {
            let u = s as f32 / syllables as f32;
            let len = samples(rng.range(0.12, 0.26) * if s + 1 == syllables { 1.5 } else { 1.0 });
            let goal = VOWELS[(rng.u32() % 7) as usize];
            let stress = rng.range(0.35, 1.0);
            // The voice falls through a phrase and lifts on stressed syllables.
            let tone = pitch * (start - 0.28 * u) * (1.0 + 0.16 * (stress - 0.5));
            let consonant = if rng.f() < 0.55 { samples(rng.range(0.025, 0.07)) } else { 0 };
            let sharp = rng.range(0.1, 0.5);
            for i in 0..len {
                let Some(o) = out.get_mut(at + i) else { break };
                if i % 48 == 0 {
                    for k in 0..3 {
                        now[k] += (goal[k] - now[k]) * 0.035;
                        f[k].tune(now[k] * size, [6.0, 11.0, 14.0][k]);
                    }
                }
                let v = i as f32 / len as f32;
                phase = (phase + tone * (1.0 + 0.012 * wander(seed, at as f32 * 1e-3 + v * 3.0)) / RATE).fract();
                // Airflow through the glottis: a skewed pulse.
                let open = (phase / 0.6).min(1.0);
                let flow = open * open * (1.0 - open) * 6.75;
                let src = flow - 0.4 + 0.05 * noise.next();
                let env = (v * 7.0).min(1.0) * ((1.0 - v) * 4.0).min(1.0) * stress;
                let x = src * env;
                let mut y = f[0].band(x) + 0.55 * f[1].band(x) + 0.35 * f[2].band(x) + 0.3 * soft.low(x);
                if i < consonant {
                    y += hiss.band(noise.next()) * sharp * (i as f32 / consonant as f32 * std::f32::consts::PI).sin();
                }
                *o += lips.high(y);
            }
            at += len;
        }
        at += samples(rng.range(0.35, 3.6));
    }
    out
}

pub fn cafe(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    let voices = par::map((10.0 + 16.0 * force) as usize, |k| {
        let mut rng = Rng::new(combine(seed, k as u32));
        let mut v = talker(n, combine(seed, 1000 + k as u32));
        let far = 0.25 + 0.75 * rng.f();
        // Distance and other bodies take the consonants first.
        let (mut a, mut b) = (OnePole::new(7500.0 - 4500.0 * far), OnePole::new(9000.0 - 4500.0 * far));
        v.iter_mut().for_each(|x| *x = b.low(a.low(*x)));
        (v, 1.0 / (1.0 + 5.0 * far), rng.range(-1.0, 1.0))
    });
    for (v, gain, pan) in &voices {
        out.add(0, v, *gain, *pan);
    }
    let mut out = out.level(-30.0 + 5.0 * force);
    // Crockery and chairs.
    let mut rng = Rng::new(seed ^ 0xcafe);
    for (i, at) in events(seed ^ 3, n, |_| 0.25 + 0.5 * force).into_iter().enumerate() {
        let stuff = [Stuff::Ceramic, Stuff::Ceramic, Stuff::Glass, Stuff::Metal, Stuff::Wood][(rng.u32() % 5) as usize];
        let one = foley::clink(stuff, rng.range(0.05, 0.4), combine(seed ^ 7, i as u32));
        let mut dull = OnePole::new(rng.range(1800.0, 6000.0));
        let one: Vec<f32> = one.iter().map(|x| dull.low(*x)).collect();
        out.add(at, &one, db(rng.range(-46.0, -34.0)), rng.range(-1.0, 1.0));
    }
    out.mix(0, &room(n, 0.5, seed ^ 1), 1.5);
    out
}

pub fn city(n: usize, force: f32, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    for (k, side) in out.sides().into_iter().enumerate() {
        let mut noise = Noise::new(combine(seed, k as u32));
        let (mut low, mut mid, mut hp) = (OnePole::new(140.0), OnePole::new(700.0), Svf::new(32.0, 0.7));
        for o in side.iter_mut() {
            let x = noise.next();
            *o = hp.high(low.low(x) + 0.12 * mid.low(x));
        }
    }
    let mut out = out.level(-33.0);
    // Cars go by: tyres on the road, brighter when close, falling in pitch.
    let mut rng = Rng::new(seed ^ 0xca2);
    let mut cars = Stereo::silent(n);
    for (i, at) in events(seed ^ 0x11, n, |_| 0.12 + 0.35 * force).into_iter().enumerate() {
        let (len, way) = (rng.range(4.0, 8.0), if rng.f() < 0.5 { 1.0 } else { -1.0 });
        let size = rng.range(0.4, 1.0);
        for (k, side) in cars.sides().into_iter().enumerate() {
            let mut noise = Noise::new(combine(seed ^ 5, i as u32 * 2 + k as u32));
            let (mut tyre, mut engine) = (Svf::new(700.0, 0.6), OnePole::new(130.0));
            let mut env = 0.0;
            for j in 0..samples(len) {
                let u = j as f32 / RATE / len * 2.0 - 1.0;
                if j % 64 == 0 {
                    let near = 1.0 / (1.0 + (u * 5.0).powi(2));
                    let ear = way * u * (k as f32 * 2.0 - 1.0);
                    env = (near - 0.0385).max(0.0) * (1.0 + 0.5 * (ear * 4.0).clamp(-1.0, 1.0));
                    tyre.tune((520.0 + 900.0 * near) * (1.06 - 0.12 * (u * 4.0).clamp(-0.5, 0.5)), 0.7);
                }
                let x = noise.next();
                if let Some(o) = side.get_mut(at + j) {
                    *o += (tyre.band(x) + 1.6 * engine.low(x)) * env * size;
                }
            }
        }
    }
    out.mix(0, &cars.level(-33.0 + 5.0 * force), 1.0);
    out
}
