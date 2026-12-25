//! The final mix: measured loudness (ITU-R BS.1770) and a limiter that looks
//! ahead.

use crate::dsp::{db, samples, Stereo};

/// Loudest sample allowed, dBFS; leaves room for peaks between samples.
const CEILING: f32 = -2.0;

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

/// Integrated loudness in LUFS.
pub fn loudness(x: &Stereo) -> f32 {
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
    let (block, hop) = (samples(0.4), samples(0.1));
    let energy: Vec<f64> = (0..)
        .map(|k| k * hop)
        .take_while(|a| a + block <= l.len())
        .map(|a| (l[a..a + block].iter().sum::<f64>() + r[a..a + block].iter().sum::<f64>()) / block as f64)
        .collect();
    let lufs = |e: f64| -0.691 + 10.0 * e.max(1e-12).log10();
    let mean = |gate: f64| {
        let v: Vec<f64> = energy.iter().copied().filter(|e| lufs(*e) > gate).collect();
        v.iter().sum::<f64>() / v.len().max(1) as f64
    };
    lufs(mean(lufs(mean(-70.0)) - 10.0)) as f32
}

/// Bring to `target` LUFS, raising by at most `boost` dB so that quiet films
/// stay quiet, then limit.
pub fn master(mut x: Stereo, target: f32, boost: f32) -> Stereo {
    let gain = db((target - loudness(&x)).clamp(-40.0, boost));
    x.sides().into_iter().flatten().for_each(|v| *v *= gain);
    limit(&mut x);
    x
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

    #[test]
    fn a_reference_tone_measures_right_and_peaks_are_held() {
        // 997 Hz at 0 dBFS in both channels reads about 0 LUFS (-3.01 for one).
        let tone: Vec<f32> = (0..samples(2.0)).map(|i| (std::f32::consts::TAU * 997.0 * i as f32 / RATE).sin() * 0.1).collect();
        let x = Stereo { l: tone.clone(), r: tone };
        assert!((loudness(&x) + 20.0).abs() < 0.15, "{}", loudness(&x));
        let loud = master(x, 6.0, 60.0);
        let peak = loud.l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= db(CEILING) * 1.02 && peak > 0.5, "{peak}");
    }
}
