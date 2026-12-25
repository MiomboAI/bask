//! Instruments built from how they vibrate: struck and plucked strings and
//! bars as sums of decaying partials, bowed strings as a section of players.

use crate::dsp::*;
use crate::score::Note;
use crate::space::convolve;
use em_base::hash::{combine, Rng};
use em_base::{par, Fx8};
use em_scene::sound::Player;
use std::array::from_fn;
use std::f32::consts::{PI, TAU};

pub fn play(player: Player, notes: &[Note], n: usize, seed: u32) -> Stereo {
    match player {
        Player::Piano => struck(&PIANO, notes, n, seed),
        Player::Guitar => struck(&GUITAR, notes, n, seed),
        Player::Bass => struck(&BASS, notes, n, seed),
        Player::Bells => struck(&BELLS, notes, n, seed),
        Player::Strings => bowed(notes, n, seed),
    }
}

/// A string or bar set going by one stroke.
struct Tone {
    /// Partial numbers of a string, or the modes of a bar.
    modes: Option<&'static [f32]>,
    /// Stiffness: raises upper partials. At key 60, and its growth per octave.
    stiff: [f32; 2],
    /// Where along the string it is struck.
    strike: f32,
    /// Corner of the hammer's or finger's spectrum: softest, loudest, Hz.
    bright: [f32; 2],
    /// Seconds for the lowest partial to fall 60 dB at key 60, and the factor
    /// per octave upwards.
    sustain: [f32; 2],
    /// Extra damping of high partials, 1/s at 1 kHz squared.
    damp: f32,
    /// Two polarisations: share of the slow one and how far it is detuned, Hz.
    slow: f32,
    beat: f32,
    attack: f32,
    /// Seconds to fall silent after the key is let go.
    release: f32,
    /// Sound of the mechanism, relative to the note.
    thump: f32,
    /// Resonances of the wooden body: count, lowest, highest, seconds, level.
    body: (usize, f32, f32, f32, f32),
    width: f32,
    level: f32,
}

/// Upright with a strip of felt between hammers and strings, close by.
const PIANO: Tone = Tone {
    modes: None,
    stiff: [3.8e-4, 2.3],
    strike: 0.12,
    bright: [420.0, 2300.0],
    sustain: [8.5, 0.62],
    damp: 0.55,
    slow: 0.3,
    beat: 0.32,
    attack: 0.006,
    release: 0.28,
    thump: 0.05,
    body: (90, 58.0, 3200.0, 0.32, 0.5),
    width: 0.35,
    level: -19.0,
};

const GUITAR: Tone = Tone {
    modes: None,
    stiff: [6e-5, 1.5],
    strike: 0.17,
    bright: [900.0, 3400.0],
    sustain: [3.6, 0.66],
    damp: 0.75,
    slow: 0.35,
    beat: 0.2,
    attack: 0.002,
    release: 0.2,
    thump: 0.03,
    body: (60, 92.0, 2600.0, 0.16, 0.7),
    width: 0.2,
    level: -20.0,
};

const BASS: Tone = Tone {
    modes: None,
    stiff: [5e-5, 1.4],
    strike: 0.22,
    bright: [260.0, 900.0],
    sustain: [1.6, 0.8],
    damp: 2.2,
    slow: 0.3,
    beat: 0.15,
    attack: 0.009,
    release: 0.12,
    thump: 0.08,
    body: (40, 60.0, 900.0, 0.14, 0.6),
    width: 0.0,
    level: -23.0,
};

/// Small tuned bars over resonators, struck with felt.
const BELLS: Tone = Tone {
    modes: Some(&[1.0, 2.0, 4.0, 5.4, 9.2]),
    stiff: [0.0, 1.0],
    strike: 0.31,
    bright: [1500.0, 5200.0],
    sustain: [3.4, 0.72],
    damp: 0.12,
    slow: 0.4,
    beat: 0.7,
    attack: 0.003,
    release: 1.2,
    thump: 0.02,
    body: (30, 300.0, 4000.0, 0.1, 0.25),
    width: 0.5,
    level: -29.0,
};

fn struck(tone: &Tone, notes: &[Note], n: usize, seed: u32) -> Stereo {
    let mut out = Stereo::silent(n);
    if notes.is_empty() {
        return out;
    }
    let sounds = par::map(notes.len(), |i| strike(tone, &notes[i], combine(seed, i as u32)));
    for (note, x) in notes.iter().zip(&sounds) {
        out.add(samples(note.at), x, 1.0, (note.key - 62) as f32 / 40.0 * tone.width);
    }
    let (count, lo, hi, life, wet) = tone.body;
    for (k, side) in out.sides().into_iter().enumerate() {
        let mut rng = Rng::new(0xb0d1 + k as u32);
        let mut h = vec![0.0; samples(life * 1.3)];
        for _ in 0..count {
            let hz = lo * (hi / lo).powf(rng.f());
            let sign = if rng.f() < 0.5 { -1.0 } else { 1.0 };
            ring(&mut h, hz, life * (lo / hz).powf(0.35) * rng.range(0.6, 1.2), sign * rng.range(0.3, 1.0), 0.0);
        }
        let k = wet / h.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        convolve(side, &h).iter().zip(side.iter_mut()).for_each(|(w, x)| *x += w * k * 0.7);
    }
    out.level(tone.level)
}

/// One note as eight-wide banks of rotating phasors.
fn strike(tone: &Tone, note: &Note, seed: u32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let octave = (note.key - 60) as f32 / 12.0;
    let f0 = 440.0 * 2f32.powf((note.key - 69) as f32 / 12.0) * (1.0 + 0.0009 * octave) * (1.0 + rng.range(-3e-4, 3e-4));
    let stiff = tone.stiff[0] * tone.stiff[1].powf(octave);
    let corner = tone.bright[0] * (tone.bright[1] / tone.bright[0]).powf(note.force);
    let life = tone.sustain[0] * tone.sustain[1].powf(octave);
    struct Partial {
        hz: f32,
        amp: f32,
        rate: f32,
    }
    let mut partials = vec![];
    for k in 1..=64 {
        let m = match tone.modes {
            Some(set) => match set.get(k - 1) {
                Some(m) => *m,
                None => break,
            },
            None => k as f32 * (1.0 + stiff * (k * k) as f32).sqrt(),
        };
        let hz = f0 * m;
        if hz > 13_000.0 {
            break;
        }
        let place = (k as f32 * PI * tone.strike).sin().abs().max(0.05);
        let amp = place / m.powf(0.75) / (1.0 + (hz / corner).powi(2)) * rng.range(0.85, 1.15);
        let rate = 6.9 / life * (1.0 + 0.12 * (k - 1) as f32) + tone.damp * (hz * 1e-3).powi(2);
        // Two ways to swing: one loses energy to the body, one lingers.
        partials.push(Partial { hz, amp: amp * (1.0 - tone.slow), rate: rate * 2.4 });
        let near = tone.beat * rng.range(-1.0, 1.0) * m.sqrt();
        partials.push(Partial { hz: hz + near, amp: amp * tone.slow, rate: rate * 0.8 });
    }
    // Loudness follows force; so does brightness, above.
    let scale = 0.25 * note.force.powf(1.4) / partials.iter().map(|p| p.amp * p.amp).sum::<f32>().sqrt().max(1e-9);
    let held = note.len.min(life * 1.2);
    let n = samples(held + tone.release);
    let mut out = vec![0.0f32; n];
    for bank in partials.chunks(8) {
        let get = |f: &dyn Fn(&Partial) -> f32| Fx8::from_array(from_fn(|l| bank.get(l).map_or(0.0, f)));
        let turn = |p: &Partial| (TAU * p.hz / RATE).sin_cos();
        let fall = |p: &Partial| (-p.rate / RATE).exp();
        let (c, s) = (get(&|p| turn(p).1 * fall(p)), get(&|p| turn(p).0 * fall(p)));
        let (mut re, mut im) = (get(&|p| p.amp * scale), Fx8::zero());
        for o in &mut out {
            *o += im.sum();
            (re, im) = (re * c - im * s, re * s + im * c);
        }
    }
    let rise = samples(tone.attack * (1.6 - note.force));
    out.iter_mut().take(rise).enumerate().for_each(|(i, o)| *o *= 0.5 - 0.5 * (i as f32 / rise as f32 * PI).cos());
    // The damper settles on the string.
    let from = samples(held);
    let k = (-6.9 / (tone.release * RATE)).exp();
    let mut g = 1.0;
    for o in &mut out[from.min(n)..] {
        *o *= g;
        g *= k;
    }
    let hit = tone.thump * note.force * 0.25;
    ring(&mut out, rng.range(85.0, 130.0), 0.06, hit, 0.0);
    burst(&mut out, seed, 700.0, 0.6, 0.03, hit * 0.5);
    out
}

/// A small string section: each note is five players who never quite agree.
fn bowed(notes: &[Note], n: usize, seed: u32) -> Stereo {
    const PLAYERS: usize = 5;
    let mut out = Stereo::silent(n);
    if notes.is_empty() {
        return out;
    }
    let sounds = par::map(notes.len() * PLAYERS, |k| {
        let note = &notes[k / PLAYERS];
        let mut rng = Rng::new(combine(seed, k as u32));
        let (attack, release) = (rng.range(0.55, 0.95), rng.range(0.7, 1.1));
        let len = samples(note.len + release);
        let f0 = 440.0 * 2f32.powf((note.key - 69) as f32 / 12.0 + rng.gauss() * 0.045 / 12.0);
        let (rate, depth) = (rng.range(4.7, 6.1), rng.range(0.0035, 0.007));
        let (mut phase, mut sway) = (rng.f(), rng.f());
        let mut tone = OnePole::new(900.0 + 2600.0 * note.force);
        let mut air = Svf::new(2600.0, 0.7);
        let mut noise = Noise::new(combine(seed, k as u32 ^ 0xb0));
        let who = combine(seed, k as u32 ^ 0x77);
        let mut press = 1.0;
        let x: Vec<f32> = (0..len)
            .map(|i| {
                let t = i as f32 / RATE;
                if i % 64 == 0 {
                    press = 0.86 + 0.14 * wander(who, t * 2.2);
                }
                sway = (sway + rate / RATE).fract();
                // Vibrato arrives after the note has settled.
                let vib = depth * ((t - 0.35) / 0.8).clamp(0.0, 1.0) * (TAU * sway).sin();
                let step = f0 * (1.0 + vib) / RATE;
                phase = (phase + step).fract();
                let env = ((t / attack).min(1.0) * PI * 0.5).sin().powi(2) * ((note.len + release - t) / release).clamp(0.0, 1.0).powi(2);
                let bow = 0.018 * air.band(noise.next());
                tone.low(saw(phase, step) + bow) * env * press
            })
            .collect();
        (x, rng.range(-0.75, 0.75))
    });
    for (k, (x, pan)) in sounds.iter().enumerate() {
        let note = &notes[k / PLAYERS];
        out.add(samples(note.at), x, note.force, *pan);
    }
    // Resonances of the instruments' bodies.
    for side in out.sides() {
        let mut f = [(290.0, 2.5, 0.7), (480.0, 3.0, 0.5), (1150.0, 2.0, 0.35), (2700.0, 1.6, 0.25)].map(|(hz, q, g)| (Svf::new(hz, q), g));
        let mut hp = Svf::new(55.0, 0.7);
        for o in side.iter_mut() {
            let x = hp.high(*o);
            *o = 0.4 * x + f.iter_mut().map(|(f, g)| f.band(x) * *g).sum::<f32>();
        }
    }
    out.level(-27.0)
}

/// Sawtooth with its jump rounded so that it does not alias.
fn saw(phase: f32, step: f32) -> f32 {
    let mut y = 2.0 * phase - 1.0;
    if phase < step {
        let t = phase / step;
        y -= t + t - t * t - 1.0;
    } else if phase > 1.0 - step {
        let t = (phase - 1.0) / step;
        y -= t * t + t + t + 1.0;
    }
    y
}
