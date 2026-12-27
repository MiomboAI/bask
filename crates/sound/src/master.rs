//! The final mix: measured loudness (ITU-R BS.1770) and a limiter that looks
//! ahead.

use crate::dsp::{db, samples, OnePole, Stereo};

/// Loudest sample allowed, dBFS; leaves room for peaks between samples.
const CEILING: f32 = -2.0;
/// How far the loudest moment of a film may stay below the others, dB. So much
/// less sounds half as loud; anything quieter is lost in the noises of the
/// room one listens in.
const HUSH: f32 = 10.0;
/// No film is raised by more than this, dB: one that is quieter still was
/// asked to be.
const MOST: f32 = 25.0;

/// Second-order section with fixed coefficients.
struct Section {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Section {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Mean square of every stretch of 0.4 s, weighted as the ear does.
fn energy(x: &Stereo) -> Vec<f64> {
    let weighted = |side: &[f32]| -> Vec<f64> {
        let mut ear = Section {
            b: [1.53512485958697, -2.69169618940638, 1.19839281085285],
            a: [-1.69065929318241, 0.73248077421585],
            z: [0.0; 2],
        };
        let mut low = Section { b: [1.0, -2.0, 1.0], a: [-1.99004745483398, 0.99007225036621], z: [0.0; 2] };
        side.iter().map(|v| low.run(ear.run(*v as f64)).powi(2)).collect()
    };
    let (l, r) = (weighted(&x.l), weighted(&x.r));
    // What is shorter counts as one.
    let (block, hop) = (samples(0.4).min(l.len()).max(1), samples(0.1));
    (0..)
        .map(|k| k * hop)
        .take_while(|a| a + block <= l.len())
        .map(|a| (l[a..a + block].iter().sum::<f64>() + r[a..a + block].iter().sum::<f64>()) / block as f64)
        .collect()
}

fn lufs(energy: f64) -> f32 {
    (-0.691 + 10.0 * energy.max(1e-12).log10()) as f32
}

/// Loudness of the whole, without its pauses.
fn integrated(energy: &[f64]) -> f32 {
    let mean = |gate: f32| {
        let v: Vec<f64> = energy.iter().copied().filter(|e| lufs(*e) > gate).collect();
        v.iter().sum::<f64>() / v.len().max(1) as f64
    };
    lufs(mean(lufs(mean(-70.0)) - 10.0))
}

/// Integrated loudness in LUFS.
pub fn loudness(x: &Stereo) -> f32 {
    integrated(&energy(x))
}

/// Loudness of the loudest moment.
fn loudest(energy: &[f64]) -> f32 {
    lufs(energy.iter().copied().fold(0.0, f64::max))
}

/// Bring to `target` LUFS, raising by at most `boost` dB, so that a quiet film
/// stays quieter than others. One in which nothing comes within `HUSH` of the
/// target would not be heard at all: it is raised until something does. Then
/// limit.
pub fn master(mut x: Stereo, target: f32, boost: f32) -> Stereo {
    let heard = energy(&x);
    let mut gain = (target - integrated(&heard)).clamp(-40.0, boost);
    let lacks = |heard: &[f64], gain: f32| (target - HUSH - loudest(heard) - gain).min(MOST - gain);
    let more = lacks(&heard, gain);
    if more > 0.0 {
        even(&mut x, more);
        // This has made it quieter.
        gain += lacks(&energy(&x), gain);
    }
    let gain = db(gain);
    x.sides().into_iter().flatten().for_each(|v| *v *= gain);
    limit(&mut x);
    x
}

/// Make ready to be played so many dB louder than life. The ear hardly hears
/// the lows of a quiet sound, but catches up on them as it grows: raised as it
/// is, the air of a quiet room would turn into a hum. One filter at 150 Hz
/// follows the curves of equal loudness (ISO 226, from 20 to 40 phon) to half a
/// decibel.
fn even(x: &mut Stereo, louder: f32) {
    let less = 1.0 - db(-0.45 * louder);
    for side in x.sides() {
        let mut low = OnePole::new(150.0);
        side.iter_mut().for_each(|v| *v -= less * low.low(*v));
    }
}

fn limit(x: &mut Stereo) {
    let (n, ahead, top) = (x.len(), samples(0.004), db(CEILING));
    // Gain each sample needs, then the least over the window around it,
    // smoothed over the same window: the gain is down before the peak comes.
    let need: Vec<f32> = (0..n).map(|i| (top / x.l[i].abs().max(x.r[i].abs()).max(1e-9)).min(1.0)).collect();
    if need.iter().all(|g| *g >= 1.0) {
        return;
    }
    let mut least = vec![1.0f32; n];
    let mut queue = std::collections::VecDeque::new();
    for i in 0..n + ahead {
        if i < n {
            while queue.back().is_some_and(|&j: &usize| need[j] >= need[i]) {
                queue.pop_back();
            }
            queue.push_back(i);
        }
        if i >= ahead {
            let at = i - ahead;
            while queue.front().is_some_and(|&j| j + ahead < at) {
                queue.pop_front();
            }
            least[at] = queue.front().map_or(1.0, |&j| need[j]);
        }
    }
    let width = 2 * ahead + 1;
    let mut sum: f64 = least[..ahead.min(n)].iter().map(|g| *g as f64).sum::<f64>() + (ahead + 1) as f64 * least[0] as f64;
    for i in 0..n {
        let enter = least[(i + ahead).min(n - 1)] as f64;
        let leave = if i > ahead { least[i - ahead - 1] } else { least[0] } as f64;
        sum += enter - leave;
        let g = (sum / width as f64) as f32;
        x.l[i] *= g;
        x.r[i] *= g;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::RATE;

    fn tone(seconds: f32, hz: f32, level: f32) -> Stereo {
        let x: Vec<f32> = (0..samples(seconds)).map(|i| (std::f32::consts::TAU * hz * i as f32 / RATE).sin() * level).collect();
        Stereo { l: x.clone(), r: x }
    }

    #[test]
    fn a_reference_tone_measures_right_and_peaks_are_held() {
        // 997 Hz at 0 dBFS in both channels reads about 0 LUFS (-3.01 for one).
        let x = tone(2.0, 997.0, 0.1);
        assert!((loudness(&x) + 20.0).abs() < 0.15, "{}", loudness(&x));
        let loud = master(x, 6.0, 60.0);
        let peak = loud.l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= db(CEILING) * 1.02 && peak > 0.5, "{peak}");
    }

    #[test]
    fn quiet_films_stay_quieter_but_are_heard() {
        let mastered = |level: f32| loudness(&master(tone(3.0, 997.0, db(level)), -24.0, 10.0));
        for (level, want) in [(-10.0, -24.0), (-30.0, -24.0), (-37.0, -27.0), (-44.0, -34.0), (-50.0, -34.0), (-58.0, -34.0), (-65.0, -40.0)] {
            let got = mastered(level);
            assert!((got - want).abs() < 0.3, "{level} dB became {got} LUFS, not {want}");
        }
    }

    /// Something that is loud for a moment is heard well enough: no more is
    /// done for the silence around it.
    #[test]
    fn a_knock_in_a_silence_is_enough() {
        let mut x = tone(6.0, 997.0, db(-54.0));
        x.add(samples(3.0), &tone(0.4, 997.0, db(-36.0)).l, 1.0, 0.0);
        let before = x.rms();
        let raised = 20.0 * (master(x, -24.0, 10.0).rms() / before).log10();
        assert!((raised - 10.0).abs() < 0.2, "{raised}");
    }

    /// By how much less a tone has to be raised to keep in step with one of
    /// 1 kHz that is raised from 20 to 40 phon.
    #[test]
    fn lows_do_not_grow_into_a_hum() {
        for (hz, less) in [(31.5, 7.8), (50.0, 6.2), (63.0, 5.5), (100.0, 4.0), (125.0, 3.3), (200.0, 2.1), (1000.0, 0.0)] {
            let mut x = tone(1.0, hz, 0.1);
            let before = x.rms();
            even(&mut x, 20.0);
            let cut = 20.0 * (before / x.rms()).log10();
            assert!((cut - less).abs() < 0.6, "{hz} Hz: {cut} dB less, not {less}");
        }
    }
}
