//! How a finished picture compares with photographs, in words, for authors
//! who would otherwise have to look and guess.
//!
//! The limits are what nearly all of 48 photographs keep to: food, glass, sea,
//! snow, candles, streets at night. By these rules 34 of the 48 show no
//! difference at all and none more than three.

use std::collections::HashSet;

/// Width at which fine detail was measured; other sizes only tell tone and
/// colour.
const WIDTH: std::ops::Range<usize> = 1150..1410;

/// Something about a picture that photographs rarely have.
#[derive(Clone, Debug)]
pub struct Remark {
    /// `67 % of the picture is almost black`
    pub seen: String,
    /// How it is in photographs, when it is right all the same, and what helps
    /// where it is not.
    pub advice: String,
    /// There is hardly anything to be seen: that is right for no picture.
    pub grave: bool,
}

impl std::fmt::Display for Remark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}; {}", self.seen, self.advice)
    }
}

/// A property of the picture and the range photographs keep to.
struct Trait {
    value: f32,
    unit: &'static str,
    range: [f32; 2],
    /// What to say if it is less than that, and if it is more: what is seen,
    /// with `#` for the value, and when it is fine or what to change.
    less: Option<[&'static str; 2]>,
    more: Option<[&'static str; 2]>,
}

/// Mean brightness of a picture in which there is nothing left to be seen,
/// all black or all white, of 255.
const NOTHING: [f32; 2] = [5.0, 245.0];

/// What sets the 8-bit picture `px` of `w` by `h` apart from photographs, the
/// most striking first. The same counsel is given once, for what calls for it
/// most.
pub fn unlike(px: &[u8], w: usize, h: usize) -> Vec<Remark> {
    let luma: Vec<f32> = px.chunks_exact(3).map(|c| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32).collect();
    let mut all = tones(px, &luma);
    if WIDTH.contains(&w) {
        all.extend(details(&luma, w, h));
    }
    let mut told: Vec<(f32, &str, Remark)> = all.iter().filter_map(remark).collect();
    let mean = luma.iter().sum::<f32>() / luma.len().max(1) as f32;
    if !(NOTHING[0]..=NOTHING[1]).contains(&mean) {
        let (seen, more) = if mean < NOTHING[0] { ("nearly black", "raise") } else { ("nearly white", "lower") };
        let advice = format!("{mean:.0} of 255 on average: {more} ev, or leave it to the meter");
        told.push((f32::INFINITY, "", Remark { seen: format!("the picture is {seen}"), advice, grave: true }));
    }
    told.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut given = HashSet::new();
    told.into_iter().filter(|t| given.insert(t.1)).map(|t| t.2).collect()
}

/// How far outside the range, in widths of it, the counsel for that and the
/// whole of it in words.
fn remark(t: &Trait) -> Option<(f32, &'static str, Remark)> {
    let [lo, hi] = t.range;
    let (limit, words) = if t.value < lo { (lo, t.less) } else { (hi, t.more) };
    let n = |v: f32| format!("{v:.*}", (v < 10.0 && v.fract() != 0.0) as usize);
    // A hair's breadth would be told with the same number twice.
    let within = (lo..=hi).contains(&t.value) || n(t.value) == n(limit);
    let [seen, fine] = words.filter(|_| !within)?;
    let seen = seen.replace('#', &(n(t.value) + t.unit));
    let advice = format!("in nearly all of 48 photographs it was {} to {}{}. {fine}", n(lo), n(hi), t.unit);
    Some(((t.value - limit).abs() / (hi - lo), fine, Remark { seen, advice, grave: false }))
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
        Trait {
            value: mean,
            unit: " of 255",
            range: [40.0, 160.0],
            less: Some(["the picture is dark, # on average", "Fine for a night scene; otherwise raise ev."]),
            more: Some(["the picture is bright, # on average", "Fine for snow or a white studio; otherwise lower ev."]),
        },
        Trait {
            value: spread,
            unit: " of 255",
            range: [38.0, 76.0],
            less: Some(["the picture is flat, brightness varies by #", "Fine in fog; otherwise light it from one side or raise the contrast."]),
            more: None,
        },
        Trait {
            value: quantile(0.001),
            unit: " of 255",
            range: [0.0, 26.0],
            less: None,
            more: Some(["nothing is black, the darkest is #", "Fine in fog or for an old print; otherwise raise the contrast."]),
        },
        Trait {
            value: quantile(0.999),
            unit: " of 255",
            range: [206.0, 255.0],
            less: Some(["nothing is bright, the brightest is #", "Fine for dusk and night; otherwise raise ev or show a light."]),
            more: None,
        },
        Trait {
            value: share(&bins[..65]),
            unit: " %",
            range: [0.0, 48.0],
            less: None,
            more: Some(["# of the picture is almost black", "Fine for a night scene; otherwise raise ev."]),
        },
        Trait {
            value: share(&bins[960..]),
            unit: " %",
            range: [0.0, 9.0],
            less: None,
            more: Some(["# of the picture is burnt out", "Fine for snow or a window by day; otherwise lower ev."]),
        },
        Trait {
            value: colour,
            unit: " of 255",
            range: [5.0, 48.0],
            less: Some(["the colours are pale, # away from grey", "Fine for snow, fog, black and white; otherwise show something coloured."]),
            more: Some(["the colours are loud, # away from grey", "Fine for flowers or coloured lamps; otherwise choose duller ones."]),
        },
    ]
}

fn details(luma: &[f32], w: usize, h: usize) -> Vec<Trait> {
    let row = |y: usize| &luma[y * w..(y + 1) * w];
    let bend = |y: usize| {
        let (up, here, down) = (row(y - 1), row(y), row(y + 1));
        (1..w - 1).map(|x| (4.0 * here[x] - here[x - 1] - here[x + 1] - up[x] - down[x]).abs()).sum::<f32>()
    };
    // Four times what a pixel differs from the mean of its neighbours.
    let fine = (1..h - 1).map(bend).sum::<f32>() / ((w - 2) * (h - 2)) as f32;
    let mut out = vec![
        Trait {
            value: fine / 4.0,
            unit: " of 255",
            range: [0.425, 7.0],
            less: Some(["there is hardly any fine detail, neighbouring pixels differ by #", "Fine for smooth things before a blur; otherwise go closer or choose a material with a grain."]),
            more: Some(["the picture is restless, neighbouring pixels differ by #", "Fine for leaves or gravel; otherwise a lower f calms what is behind."]),
        },
        Trait {
            value: slope(luma, w, h).exp2(),
            unit: "",
            range: [1.0, 1.495],
            less: None,
            more: Some(["large shapes have little detail on them, that of twice the size is # times as strong", "Fine for smooth things before a blur; otherwise go closer or choose a material with a grain."]),
        },
    ];
    let edges = edges(luma, w, h);
    if edges.len() >= 30 {
        // An edge of which one pixel takes a quarter is four pixels wide.
        let wide = |q: f32| 1.0 / edges[((edges.len() - 1) as f32 * q) as usize];
        out.push(Trait {
            value: wide(0.5),
            unit: " px",
            range: [2.7, 4.0],
            less: Some(["edges are hard all over, # wide", "Fine for lettering; otherwise a lower f draws softer."]),
            more: Some(["edges are soft all over, # wide", "Fine if most is meant to be blurred; otherwise raise f or focus on what matters."]),
        });
        out.push(Trait {
            value: wide(0.99),
            unit: " px",
            range: [1.28, 2.17],
            less: Some(["some edges are harder than a lens draws, # wide", "Fine for lettering; otherwise a lower f draws softer."]),
            more: Some(["nothing is sharp, the hardest edges are # wide", "Fine in fog; otherwise raise f or focus on what matters."]),
        });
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
            assert!(told.iter().any(|t| t.seen.contains(what)), "{what}: {told:?}");
        }
        assert_eq!(told.len(), 4, "{told:?}");
    }

    #[test]
    fn a_night_is_told_to_be_fine() {
        let night = |lit: usize| unlike(&picture(100, 100, move |x, y| if x < lit { if y % 2 == 0 { 220.0 } else { 90.0 } } else { 2.0 }), 100, 100);
        let told: Vec<String> = night(33).iter().map(|r| r.to_string()).collect();
        let dark = "67 % of the picture is almost black; in nearly all of 48 photographs it was 0 to 48 %. Fine for a night scene; otherwise raise ev.";
        assert!(told.iter().any(|t| t == dark), "{told:?}");
        assert!(!night(60).iter().any(|r| r.seen.contains("black")));
        // It is dark on average as well, but that calls for nothing else.
        let told: Vec<String> = night(10).iter().map(|r| r.to_string()).collect();
        assert_eq!(told.iter().filter(|t| t.contains("raise ev")).count(), 1, "{told:?}");
        assert!(told[0].starts_with("90 % of the picture is almost black"), "{told:?}");
    }

    #[test]
    fn steps_are_harder_than_lenses_draw() {
        let told = unlike(&picture(1280, 720, |x, y| if (x / 40 + y / 40) % 2 == 0 { 10.0 } else { 230.0 }), 1280, 720);
        assert!(told.iter().any(|t| t.seen.starts_with("edges are hard all over, 1 px wide")), "{told:?}");
    }

    #[test]
    fn coarse_shapes_alone_have_a_steep_slope() {
        let wave = |k: f32| picture(1280, 704, move |x, y| 128.0 + 100.0 * (x as f32 / k).sin() * (y as f32 / k).cos());
        let luma = |p: Vec<u8>| p.chunks_exact(3).map(|c| c[0] as f32).collect::<Vec<_>>();
        let (fine, coarse) = (slope(&luma(wave(1.5)), 1280, 704), slope(&luma(wave(60.0)), 1280, 704));
        assert!(fine < 0.0 && coarse > 0.8, "{fine} {coarse}");
    }
}
