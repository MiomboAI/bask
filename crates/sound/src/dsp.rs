//! Signals and the few building blocks every voice is made of: noise,
//! filters, decaying sines, slow random movement and random events.

use em_base::hash::{combine, unit, Rng};
use std::f32::consts::{PI, TAU};

pub const RATE: f32 = 48_000.0;

/// Number of samples in `s` seconds.
pub fn samples(s: f32) -> usize {
    (s.max(0.0) * RATE).round() as usize
}

pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

#[derive(Clone, Default)]
pub struct Stereo {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

impl Stereo {
    pub fn silent(n: usize) -> Stereo {
        Stereo { l: vec![0.0; n], r: vec![0.0; n] }
    }
    pub fn len(&self) -> usize {
        self.l.len()
    }
    pub fn is_empty(&self) -> bool {
        self.l.is_empty()
    }
    pub fn sides(&mut self) -> [&mut Vec<f32>; 2] {
        [&mut self.l, &mut self.r]
    }
    /// Add a mono signal starting at sample `at`, panned with equal power.
    pub fn add(&mut self, at: usize, x: &[f32], gain: f32, pan: f32) {
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
        for (side, g) in [(&mut self.l, a.cos()), (&mut self.r, a.sin())] {
            let k = gain * g * std::f32::consts::SQRT_2;
            side.iter_mut().skip(at).zip(x).for_each(|(o, x)| *o += x * k);
        }
    }
    pub fn mix(&mut self, at: usize, x: &Stereo, gain: f32) {
        for (o, x) in [(&mut self.l, &x.l), (&mut self.r, &x.r)] {
            o.iter_mut().skip(at).zip(x).for_each(|(o, x)| *o += x * gain);
        }
    }
    /// Multiply by `g(seconds)`, evaluated every 32 samples.
    pub fn shape(&mut self, g: impl Fn(f32) -> f32) {
        let n = self.len();
        let mut a = g(0.0);
        for k in (0..n).step_by(32) {
            let b = g((k + 32) as f32 / RATE);
            for i in k..(k + 32).min(n) {
                let v = a + (b - a) * (i - k) as f32 / 32.0;
                self.l[i] *= v;
                self.r[i] *= v;
            }
            a = b;
        }
    }
    pub fn rms(&self) -> f32 {
        let s: f64 = self.l.iter().chain(&self.r).map(|x| (*x as f64).powi(2)).sum();
        (s / (2 * self.len().max(1)) as f64).sqrt() as f32
    }
    /// Scale to a given level in dB.
    pub fn level(mut self, target: f32) -> Stereo {
        let k = db(target) / self.rms().max(1e-9);
        self.sides().into_iter().flatten().for_each(|x| *x *= k);
        self
    }
}

/// White noise in [-1, 1).
pub struct Noise(Rng);

impl Noise {
    pub fn new(seed: u32) -> Noise {
        Noise(Rng::new(seed))
    }
    #[inline]
    pub fn next(&mut self) -> f32 {
        self.0.f() * 2.0 - 1.0
    }
}

/// A random function that moves smoothly between -1 and 1 about once per
/// unit of `x`.
pub fn wander(seed: u32, x: f32) -> f32 {
    let i = x.floor();
    let v = |k: f32| unit(combine(seed, (i + k) as i32 as u32)) * 2.0 - 1.0;
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    v(0.0) + (v(1.0) - v(0.0)) * u
}

/// Several speeds of `wander` added up, in 0 to 1: wind, surf, a crowd.
pub fn swell(seed: u32, x: f32) -> f32 {
    let s = wander(seed, x) + wander(seed ^ 0x51, x * 2.3) * 0.5 + wander(seed ^ 0xa7, x * 5.1) * 0.25;
    (0.5 + s / 2.6).clamp(0.0, 1.0)
}

/// Sample positions of independent events, `rate(seconds)` per second.
pub fn events(seed: u32, n: usize, rate: impl Fn(f32) -> f32) -> Vec<usize> {
    /// So long the rate counts as even: shorter than an ear can tell.
    const STEP: f32 = 0.005;
    let mut rng = Rng::new(seed);
    let (end, mut out) = (n as f32 / RATE, vec![]);
    let mut due = -(1.0 - rng.f()).ln();
    for k in 0.. {
        let (from, mut spent) = (k as f32 * STEP, 0.0);
        if from >= end {
            break;
        }
        // A wait goes on through every step, so that a rate which rises is not slept through.
        let here = rate(from).max(0.0) * STEP;
        while spent + due < here {
            spent += due;
            due = -(1.0 - rng.f()).ln();
            let t = from + STEP * spent / here;
            if t < end {
                out.push((t * RATE) as usize);
            }
        }
        due -= here - spent;
    }
    out
}

/// State-variable filter that stays stable while its cutoff moves.
#[derive(Copy, Clone, Default)]
pub struct Svf {
    a: f32,
    b: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl Svf {
    pub fn new(hz: f32, q: f32) -> Svf {
        let mut f = Svf::default();
        f.tune(hz, q);
        f
    }
    pub fn tune(&mut self, hz: f32, q: f32) {
        let g = (PI * (hz / RATE).clamp(1e-5, 0.49)).tan();
        self.k = 1.0 / q;
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }
    #[inline]
    fn step(&mut self, x: f32) -> (f32, f32) {
        let v3 = x - self.b;
        let v1 = self.a1 * self.a + self.a2 * v3;
        let v2 = self.b + self.a2 * self.a + self.a3 * v3;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        (v1, v2)
    }
    #[inline]
    pub fn low(&mut self, x: f32) -> f32 {
        self.step(x).1
    }
    /// Band pass with unit gain at the centre.
    #[inline]
    pub fn band(&mut self, x: f32) -> f32 {
        self.step(x).0 * self.k
    }
    #[inline]
    pub fn high(&mut self, x: f32) -> f32 {
        let (v1, v2) = self.step(x);
        x - self.k * v1 - v2
    }
}

/// Six decibels per octave.
#[derive(Copy, Clone)]
pub struct OnePole {
    k: f32,
    y: f32,
}

impl OnePole {
    pub fn new(hz: f32) -> OnePole {
        OnePole { k: 1.0 - (-TAU * hz / RATE).exp(), y: 0.0 }
    }
    #[inline]
    pub fn low(&mut self, x: f32) -> f32 {
        self.y += (x - self.y) * self.k;
        self.y
    }
    #[inline]
    pub fn high(&mut self, x: f32) -> f32 {
        x - self.low(x)
    }
}

/// Add a decaying sine, the sound of one mode of a struck body. `rise` is the
/// relative change of pitch per second, as in a bubble nearing the surface.
pub fn ring(out: &mut [f32], hz: f32, t60: f32, amp: f32, rise: f32) {
    if hz > 0.45 * RATE || amp == 0.0 {
        return;
    }
    let n = samples(t60 * 1.1).min(out.len());
    let decay = (-6.9078 / (t60 * RATE)).exp();
    let w = TAU * hz / RATE;
    let (mut c, mut s) = (w.cos() * decay, w.sin() * decay);
    let turn = w * rise / RATE;
    let (mut re, mut im) = (amp, 0.0f32);
    for o in &mut out[..n] {
        *o += im;
        (re, im) = (re * c - im * s, re * s + im * c);
        (c, s) = (c - s * turn, s + c * turn);
    }
}

/// Add a burst of band-passed noise with a sharp start and exponential end.
pub fn burst(out: &mut [f32], seed: u32, hz: f32, q: f32, t60: f32, amp: f32) {
    let (mut noise, mut f) = (Noise::new(seed), Svf::new(hz, q));
    let decay = (-6.9078 / (t60 * RATE)).exp();
    let n = samples(t60).min(out.len());
    let mut e = amp;
    for (i, o) in out[..n].iter_mut().enumerate() {
        // A quarter millisecond of attack avoids a click.
        let a = (i as f32 / 12.0).min(1.0);
        *o += f.band(noise.next()) * e * a;
        e *= decay;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_that_rises_is_not_slept_through() {
        for seed in 0..40 {
            let all = events(seed, samples(2.0), |t| if t < 0.5 { 0.01 } else { 400.0 });
            let first = *all.iter().find(|i| **i >= samples(0.5)).unwrap();
            assert!(first < samples(0.53), "{first}");
            assert!((500..700).contains(&all.len()), "{}", all.len());
            assert!(all.is_sorted());
        }
        assert!(events(1, samples(1.0), |_| 0.0).is_empty());
    }

    #[test]
    fn filters_pass_and_stop() {
        let gain = |mut f: Box<dyn FnMut(f32) -> f32>, hz: f32| {
            let y: Vec<f32> = (0..9600).map(|i| f((TAU * hz * i as f32 / RATE).sin())).collect();
            (y[4800..].iter().map(|v| v * v).sum::<f32>() / 2400.0).sqrt()
        };
        let mut a = Svf::new(1000.0, 0.707);
        assert!((gain(Box::new(move |x| a.low(x)), 100.0) - 1.0).abs() < 0.02);
        let mut a = Svf::new(1000.0, 0.707);
        assert!(gain(Box::new(move |x| a.low(x)), 10_000.0) < 0.02);
        let mut a = Svf::new(1000.0, 5.0);
        assert!((gain(Box::new(move |x| a.band(x)), 1000.0) - 1.0).abs() < 0.03);
    }

    #[test]
    fn a_ring_decays_by_sixty_decibels() {
        let mut x = vec![0.0; samples(0.5)];
        ring(&mut x, 1000.0, 0.4, 1.0, 0.0);
        let peak = |a: usize| x[a..a + 100].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let fall = 20.0 * (peak(0) / peak(samples(0.4) - 100)).log10();
        assert!((55.0..65.0).contains(&fall), "{fall}");
    }
}
