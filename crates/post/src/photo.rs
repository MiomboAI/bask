//! How a finished picture compares with photographs, in words, for authors
//! who would otherwise have to look and guess.
//!
//! The limits are what nearly all of 48 photographs keep to: food, glass, sea,
//! snow, candles, streets at night. By these rules 34 of the 48 show no
//! difference at all and none more than three.

/// Width at which fine detail was measured; other sizes only tell tone and
/// colour.
const WIDTH: std::ops::Range<usize> = 1150..1410;

/// A property of the picture, the range photographs keep to, and what to call
/// it when it is less or more than that.
struct Trait {
    value: f32,
    range: [f32; 2],
    words: [&'static str; 2],
}

/// What sets the 8-bit picture `px` of `w` by `h` apart from photographs,
/// the most striking first.
pub fn unlike(px: &[u8], w: usize, h: usize) -> Vec<String> {
    let luma: Vec<f32> = px.chunks_exact(3).map(|c| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32).collect();
    let mut all = tones(px, &luma);
    if WIDTH.contains(&w) {
        all.extend(details(&luma, w, h));
    }
    let mut told: Vec<(f32, String)> = all.iter().filter_map(remark).collect();
    told.sort_by(|a, b| b.0.total_cmp(&a.0));
    told.into_iter().map(|t| t.1).collect()
}

/// How far outside the range, in widths of it, and the words for that.
fn remark(t: &Trait) -> Option<(f32, String)> {
    let [lo, hi] = t.range;
    let (off, words) = match t.value {
        v if v < lo => (lo - v, t.words[0]),
        v if v > hi => (v - hi, t.words[1]),
        _ => return None,
    };
    let n = |v: f32| format!("{v:.*}", if hi < 1.0 { 2 } else { (v < 10.0 && v.fract() != 0.0) as usize });
    (!words.is_empty()).then(|| (off / (hi - lo), format!("{words}: {}, photographs {} to {}", n(t.value), n(lo), n(hi))))
}

fn tones(px: &[u8], luma: &[f32]) -> Vec<Trait> {
    let n = luma.len().max(1) as f32;
    let mut bins = [0u32; 1024];
    luma.iter().for_each(|y| bins[(y * 4.0) as usize] += 1);
    let quantile = |q: f32| {
        let mut left = (q * n) as i64;
        let k = bins.iter().position(|b| {
            left -= *b as i64;
            left < 0
        });
        k.unwrap_or(1023) as f32 / 4.0
    };
    let share = |bins: &[u32]| 100.0 * bins.iter().sum::<u32>() as f32 / n;
    let mean = luma.iter().sum::<f32>() / n;
    let spread = (luma.iter().map(|y| (y - mean).powi(2)).sum::<f32>() / n).sqrt();
    let colour = |c: &[u8]| {
        let [r, g, b] = [c[0] as f32, c[1] as f32, c[2] as f32];
        (0.5 * b - 0.168_736 * r - 0.331_264 * g).hypot(0.5 * r - 0.418_688 * g - 0.081_312 * b)
    };
    let colour = px.chunks_exact(3).map(colour).sum::<f32>() / n;
    vec![
        Trait { value: mean, range: [40.0, 160.0], words: ["dark, mean of 255", "bright, mean of 255"] },
        Trait { value: spread, range: [38.0, 76.0], words: ["flat, contrast", ""] },
        Trait { value: quantile(0.001), range: [0.0, 26.0], words: ["", "nothing is black, darkest of 255"] },
        Trait { value: quantile(0.999), range: [206.0, 255.0], words: ["nothing is bright, brightest of 255", ""] },
        Trait { value: share(&bins[..65]), range: [0.0, 48.0], words: ["", "mostly black, % below 16"] },
        Trait { value: share(&bins[960..]), range: [0.0, 9.0], words: ["", "burnt out, % above 240"] },
        Trait { value: colour, range: [5.0, 48.0], words: ["pale, colour", "gaudy, colour"] },
    ]
}

fn details(luma: &[f32], w: usize, h: usize) -> Vec<Trait> {
    let row = |y: usize| &luma[y * w..(y + 1) * w];
    let bend = |y: usize| {
        let (up, here, down) = (row(y - 1), row(y), row(y + 1));
        (1..w - 1).map(|x| (4.0 * here[x] - here[x - 1] - here[x + 1] - up[x] - down[x]).abs()).sum::<f32>()
    };
    let fine = (1..h - 1).map(bend).sum::<f32>() / ((w - 2) * (h - 2)) as f32;
    let mut out = vec![
        Trait { value: fine, range: [1.7, 28.0], words: ["empty, fine detail", "restless, fine detail"] },
        Trait { value: slope(luma, w, h), range: [0.0, 0.58], words: ["", "large shapes without fine detail, slope"] },
    ];
    let edges = edges(luma, w, h);
    if edges.len() >= 30 {
        let at = |q: f32| edges[((edges.len() - 1) as f32 * q) as usize];
        out.push(Trait { value: at(0.5), range: [0.25, 0.37], words: ["soft all over, edges", "hard all over, edges"] });
        out.push(Trait { value: at(0.99), range: [0.46, 0.78], words: ["nothing is sharp, hardest edges", "harder than a lens draws, hardest edges"] });
    }
    out
}

/// How much stronger each octave of coarser detail is than the last, as a
/// power of two; 0 is the usual 1/f of nature.
fn slope(luma: &[f32], w: usize, h: usize) -> f32 {
    const OCTAVES: usize = 6;
    let whole = |n: usize| n >> OCTAVES << OCTAVES;
    let mut level: Vec<f32> = luma.chunks_exact(w).take(whole(h)).flat_map(|row| &row[..whole(w)]).copied().collect();
    let (mut w, mut h) = (whole(w), whole(h));
    let mut sum = 0.0;
    for k in 0..OCTAVES {
        let half: Vec<f32> = (0..w * h / 4)
            .map(|i| {
                let (x, y) = (i % (w / 2) * 2, i / (w / 2) * 2);
                0.25 * (level[y * w + x] + level[y * w + x + 1] + level[(y + 1) * w + x] + level[(y + 1) * w + x + 1])
            })
            .collect();
        let lost: f32 = level.iter().enumerate().map(|(i, v)| (v - half[i / w / 2 * (w / 2) + i % w / 2]).powi(2)).sum();
        // Least squares line through the logarithms of the six amplitudes.
        sum += (k as f32 - 2.5) * (lost / level.len() as f32).sqrt().max(1e-3).log2();
        (level, w, h) = (half, w / 2, h / 2);
    }
    sum / 17.5
}

/// For every clear edge along rows and columns the share of its height that a
/// single pixel takes, sorted: 1 is a step, .17 an even slope.
fn edges(luma: &[f32], w: usize, h: usize) -> Vec<f32> {
    const RUN: usize = 6;
    const LEAST: f32 = 48.0;
    let mut found = vec![];
    let mut scan = |at: &dyn Fn(usize) -> f32, n: usize| {
        let mut i = 0;
        while i + RUN < n {
            let rise = at(i + RUN) - at(i);
            let steps: [f32; RUN] = std::array::from_fn(|k| (at(i + k + 1) - at(i + k)) * rise.signum());
            let (peak, most) = steps.iter().enumerate().fold((0, f32::MIN), |m, (k, s)| if *s > m.1 { (k, *s) } else { m });
            let clear = rise.abs() >= LEAST && steps.iter().all(|s| *s >= -1.0);
            // In the middle, so that every edge counts once.
            if clear && (peak == 2 || peak == 3) {
                found.push(most / rise.abs());
                i += 3;
            }
            i += 1;
        }
    };
    (0..h).step_by(3).for_each(|y| scan(&|x| luma[y * w + x], w));
    (0..w).step_by(3).for_each(|x| scan(&|y| luma[y * w + x], h));
    found.sort_by(f32::total_cmp);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Vec<u8> {
        (0..w * h).flat_map(|i| [f(i % w, i / w) as u8; 3]).collect()
    }

    #[test]
    fn grey_walls_are_flat_and_pale_and_have_no_black() {
        let told = unlike(&picture(64, 64, |x, _| 100.0 + x as f32), 64, 64);
        for what in ["flat", "nothing is black", "nothing is bright", "pale"] {
            assert!(told.iter().any(|t| t.contains(what)), "{what}: {told:?}");
        }
        assert_eq!(told.len(), 4, "{told:?}");
    }

    #[test]
    fn steps_are_harder_than_lenses_draw() {
        let told = unlike(&picture(1280, 720, |x, y| if (x / 40 + y / 40) % 2 == 0 { 10.0 } else { 230.0 }), 1280, 720);
        assert!(told.iter().any(|t| t.starts_with("hard all over")), "{told:?}");
    }

    #[test]
    fn coarse_shapes_alone_have_a_steep_slope() {
        let wave = |k: f32| picture(1280, 704, move |x, y| 128.0 + 100.0 * (x as f32 / k).sin() * (y as f32 / k).cos());
        let luma = |p: Vec<u8>| p.chunks_exact(3).map(|c| c[0] as f32).collect::<Vec<_>>();
        let (fine, coarse) = (slope(&luma(wave(1.5)), 1280, 704), slope(&luma(wave(60.0)), 1280, 704));
        assert!(fine < 0.0 && coarse > 0.8, "{fine} {coarse}");
    }
}
