//! Statistics by which listeners tell sound textures apart (after McDermott
//! and Simoncelli): level, unevenness and speed of the envelope per band.
//!
//!     texture FILE.f32      raw 48 kHz stereo floats
//!     texture VOICE [FORCE] a synthesised voice; writes out/VOICE.f32

use em_scene::sound::{Music, VOICES};
use em_scene::{sound::Voice, Cue};
use em_sound::{dsp::Svf, mix, Track, RATE};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let name = a.first().map_or("rain", |s| s.as_str());
    let (l, r) = if name.ends_with(".f32") {
        let b = std::fs::read(name).expect("readable file");
        let v: Vec<f32> = b.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        (v.iter().step_by(2).copied().collect::<Vec<_>>(), v.iter().skip(1).step_by(2).copied().collect::<Vec<_>>())
    } else {
        let voice = VOICES.iter().find(|v| v.0 == name).map_or(Voice::Music(Music::default()), |v| v.1.clone());
        let force = a.get(1).and_then(|f| f.parse().ok()).unwrap_or(0.6);
        let mut t = Track::default();
        t.shot(20.0, vec![Cue { force, id: 5, ..Cue::new(voice) }]);
        let s = mix(&t.finish());
        std::fs::create_dir_all("out").unwrap();
        let bytes: Vec<u8> = s.l.iter().zip(&s.r).flat_map(|(l, r)| [*l, *r]).flat_map(f32::to_le_bytes).collect();
        std::fs::write(format!("out/{name}.f32"), bytes).unwrap();
        (s.l, s.r)
    };
    let corr = |a: &[f32], b: &[f32]| {
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (*a * *b) as f64).sum::<f64>();
        dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1e-12)
    };
    println!("{name}: {:.1} s, left/right correlation {:.2}", l.len() as f32 / RATE, corr(&l, &r));
    println!("{:>7} {:>6} {:>6} {:>6} {:>7}  share of envelope energy at .5 1 2 4 8 16 32 64 Hz", "band", "dB", "cv", "skew", "kurt");
    let mut levels = vec![];
    for k in 0..9 {
        let hz = 60.0 * 2f32.powi(k);
        let f = [Svf::new(hz, 1.4), Svf::new(hz, 1.4)];
        let [mut a, mut b] = f;
        let x: Vec<f32> = l.iter().map(|v| b.band(a.band(*v))).collect();
        // Envelope in 2.5 ms steps.
        let step = (RATE * 0.0025) as usize;
        let e: Vec<f32> = x.chunks(step).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
        let n = e.len() as f32;
        let mean = e.iter().sum::<f32>() / n;
        let m = |p: i32| e.iter().map(|v| (v - mean).powi(p)).sum::<f32>() / n;
        let sd = m(2).sqrt().max(1e-12);
        let level = 20.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt().max(1e-9).log10();
        levels.push(level);
        let rate = 400.0;
        let bands: Vec<f32> = (0..8)
            .map(|j| {
                let f = 0.5 * 2f32.powi(j);
                let (mut a, mut b) = (Svf::new(f * RATE / rate, 1.0), 0.0);
                e.iter().for_each(|v| b += a.band(v - mean).powi(2));
                b / n / (sd * sd)
            })
            .collect();
        let total: f32 = bands.iter().sum::<f32>().max(1e-9);
        let mods: Vec<String> = bands.iter().map(|b| format!("{:>2.0}", 100.0 * b / total)).collect();
        println!("{hz:>7.0} {level:>6.1} {:>6.2} {:>6.1} {:>7.1}  {}", sd / mean.max(1e-12), m(3) / sd.powi(3), m(4) / sd.powi(4), mods.join(" "));
    }
}
