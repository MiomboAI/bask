//! Rooms. An impulse response is computed from the size of the space and how
//! fast its walls swallow each frequency, then applied by fast convolution.

use crate::dsp::{db, samples, Noise, OnePole, Stereo, Svf, RATE};
use em_base::fft::Fft;
use em_base::hash::combine;
use em_base::par;

pub struct Space {
    /// Width, height and depth in metres.
    size: [f32; 3],
    /// Fraction of sound pressure a wall reflects.
    walls: f32,
    /// Seconds until the tail has fallen by 60 dB at 125 Hz, 1 kHz, 8 kHz.
    decay: [f32; 3],
    /// Level of the diffuse tail against the early reflections, dB.
    tail: f32,
}

/// Furnished living room.
pub const ROOM: Space = Space { size: [4.6, 2.6, 6.2], walls: 0.62, decay: [0.55, 0.42, 0.28], tail: -4.0 };
/// Larger, harder room full of people.
pub const CAFE: Space = Space { size: [9.0, 3.6, 13.0], walls: 0.7, decay: [0.9, 0.8, 0.45], tail: 0.0 };
/// Concert room for music.
pub const HALL: Space = Space { size: [17.0, 11.0, 28.0], walls: 0.75, decay: [2.9, 2.4, 1.1], tail: 4.0 };
/// A clearing: only distant, soft echoes.
pub const OPEN: Space = Space { size: [60.0, 200.0, 90.0], walls: 0.25, decay: [1.1, 0.9, 0.35], tail: -8.0 };

const SPEED: f32 = 343.0;

impl Space {
    fn decay_at(&self, hz: f32) -> f32 {
        let [low, mid, high] = self.decay;
        let x = (hz / 1000.0).log2() / 3.0;
        if x < 0.0 {
            mid * (low / mid).powf((-x).min(1.0))
        } else {
            mid * (high / mid).powf(x.min(1.4))
        }
    }

    /// Response without the direct sound.
    pub fn response(&self, seed: u32) -> Stereo {
        let n = samples(self.decay[0].max(self.decay[1]) * 1.15);
        let mut out = Stereo::silent(n);
        self.echoes(&mut out);
        let early = out.rms();
        // The tail takes over once echoes are too dense to tell apart.
        let volume: f32 = self.size.iter().product();
        let mix = (volume.sqrt() * 0.001).clamp(0.008, 0.08);
        let mut tail = Stereo::silent(n);
        for (side, x) in tail.sides().into_iter().enumerate() {
            for k in 0..8 {
                let hz = 90.0 * em_base::power(2.0, k);
                // Long waves reach both ears alike.
                let own = combine(seed, k as u32 * 2 + side as u32);
                let (mut a, mut b) = (Noise::new(own), Noise::new(combine(seed, 99 + k as u32)));
                let share = if hz < 300.0 { 0.75 } else { 0.0 };
                let mut f = Svf::new(hz, 1.0);
                let fall = -6.9078 / (self.decay_at(hz) * RATE);
                for (i, o) in x.iter_mut().enumerate() {
                    let rise = (i as f32 / (mix * RATE)).min(1.0);
                    let v = a.next() * (1.0 - share) + b.next() * share;
                    *o += f.band(v) * (fall * i as f32).exp() * rise * rise;
                }
            }
        }
        out.mix(0, &tail, early / tail.rms().max(1e-9) * db(self.tail));
        // Unit energy, so that wet level means the same in every space.
        let energy: f32 = out.l.iter().chain(&out.r).map(|v| v * v).sum::<f32>() / 2.0;
        out.sides().into_iter().flatten().for_each(|v| *v /= energy.sqrt());
        out
    }

    /// The first reflections off the six walls and their pairs.
    fn echoes(&self, out: &mut Stereo) {
        let source = [0.41, 0.45, 0.33].map(|v: f32| v);
        let ear = [0.53, 0.47, 0.62];
        for code in 0..125 {
            let cell = [code % 5 - 2, code / 5 % 5 - 2, code / 25 - 2];
            let order: i32 = cell.iter().map(|c: &i32| c.abs()).sum();
            if order == 0 || order > 3 {
                continue;
            }
            let d: [f32; 3] = std::array::from_fn(|a| {
                let mirrored = if cell[a] % 2 == 0 { source[a] } else { 1.0 - source[a] };
                (cell[a] as f32 + mirrored - ear[a]) * self.size[a]
            });
            let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let gain = em_base::power(self.walls, order) / dist;
            let side = d[0] / dist;
            for (ear, x) in [(-1.0, &mut out.l), (1.0, &mut out.r)] {
                // Each ear hears the echo at its own moment, dulled by walls.
                let at = (dist - ear * side * 0.09) / SPEED * RATE;
                let g = gain * (1.0 + 0.6 * ear * side);
                let mut dull = OnePole::new(9000.0 / order as f32);
                let first = at as usize;
                for i in 0..48 {
                    if let Some(o) = x.get_mut(first + i) {
                        *o += dull.low(if i == 0 { g } else { 0.0 });
                    }
                }
            }
        }
    }

    /// What the space adds to `x`.
    pub fn answer(&self, x: &Stereo) -> Stereo {
        let h = self.response(0x5ace);
        Stereo { l: convolve(&x.l, &h.l), r: convolve(&x.r, &h.r) }
    }
}

/// Convolution by overlap-add; the result is as long as `x`.
pub fn convolve(x: &[f32], h: &[f32]) -> Vec<f32> {
    let size = (h.len() * 2).next_power_of_two().max(4096);
    let block = size - h.len() + 1;
    let fft = Fft::new(size);
    let mut hr = h.to_vec();
    hr.resize(size, 0.0);
    let mut hi = vec![0.0; size];
    fft.forward(&mut hr, &mut hi);
    // Two blocks share a transform, one as real and one as imaginary part.
    let parts = par::map(x.len().div_ceil(2 * block), |k| {
        let part = |a: usize| {
            let a = a.min(x.len());
            let mut v = x[a..(a + block).min(x.len())].to_vec();
            v.resize(size, 0.0);
            v
        };
        let (mut re, mut im) = (part(2 * k * block), part((2 * k + 1) * block));
        fft.forward(&mut re, &mut im);
        for i in 0..size {
            (re[i], im[i]) = (re[i] * hr[i] - im[i] * hi[i], re[i] * hi[i] + im[i] * hr[i]);
        }
        fft.inverse(&mut re, &mut im);
        (re, im)
    });
    let mut out = vec![0.0; x.len()];
    for (k, (re, im)) in parts.iter().enumerate() {
        for (at, v) in [(2 * k * block, re), ((2 * k + 1) * block, im)] {
            out.iter_mut().skip(at).zip(v).for_each(|(o, v)| *o += v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convolution_matches_the_sum() {
        let mut r = Noise::new(5);
        let x: Vec<f32> = (0..9000).map(|_| r.next()).collect();
        let h: Vec<f32> = (0..700).map(|_| r.next()).collect();
        let y = convolve(&x, &h);
        for i in [0, 5, 699, 700, 4096, 8999] {
            let want: f32 = (0..h.len().min(i + 1)).map(|k| h[k] * x[i - k]).sum();
            assert!((y[i] - want).abs() < 2e-3, "{i}: {} {want}", y[i]);
        }
    }
}
