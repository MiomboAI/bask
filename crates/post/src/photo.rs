//! How a finished picture compares with photographs, in words, for authors
//! who would otherwise have to look and guess.
//!
//! The limits are what nearly all of 48 photographs keep to: food, glass, sea,
//! snow, candles, streets at night. By these rules 34 of the 48 show no
//! difference at all and none more than three.

use em_base::{Fx8, Ix8, V3x8, LANES, V3};
use std::array::from_fn;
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
/// From this share of almost-black pixels on, a picture is nearly all black
/// and is never called fine for a night scene.
const NEARLY_BLACK: f32 = 95.0;

/// What stands out about a picture as a whole, from its 8-bit pixels.
#[derive(Clone, Debug)]
pub struct Whole {
    /// Average and median brightness, of 255.
    pub mean: f32,
    pub middle: f32,
    /// Shares of almost-black (below 16.25 of 255) and burnt-out (240 or more) pixels, in percent.
    pub black: f32,
    pub burnt: f32,
    /// Where burnt-out pixels sit when they are gathered in one region of the picture.
    pub burnt_at: Option<&'static str>,
    /// Pixel-to-pixel noise on flat interior surfaces, in code values of 255.
    pub noise: f32,
    /// Spread of brightness and distance from grey, of 255.
    pub spread: f32,
    pub colour: f32,
}

/// How much further out than a limit something has to be if the picture is a sketch, as a
/// share of the limit: so far the final picture may well be on the other side.
const ROUGHLY: f32 = 0.2;

/// What sets the 8-bit picture `px` of `w` by `h` apart from photographs, the
/// most striking first. The same counsel is given once, for what calls for it
/// most. Of a `sketch` that is only what will be so in the final picture too.
pub fn unlike(px: &[u8], w: usize, h: usize, sketch: bool) -> Vec<Remark> {
    let tones = Tones::of(px);
    unlike_from(px, w, h, sketch, &tones)
}

/// Both photographic remarks and whole-picture measurements in one pass over the pixels.
/// `item`, strided by `item_step`, keeps the noise measure away from edges between objects.
pub fn unlike_and_whole(px: &[u8], w: usize, h: usize, sketch: bool, item: &[u32], item_step: usize) -> (Vec<Remark>, Whole) {
    let tones = Tones::of(px);
    let remarks = unlike_from(px, w, h, sketch, &tones);
    let whole = whole_from(px, w, h, &tones, item, item_step.max(1));
    (remarks, whole)
}

fn unlike_from(px: &[u8], w: usize, h: usize, sketch: bool, tones: &Tones) -> Vec<Remark> {
    let mut all = traits(tones);
    if WIDTH.contains(&w) && !sketch {
        let luma: Vec<f32> = eights(px).flat_map(|(c, n)| luma(c).to_array().into_iter().take(n)).collect();
        all.extend(details(&luma, w, h));
    }
    let slack = if sketch { ROUGHLY } else { 0.0 };
    let black = 100.0 * tones.bins[..65].iter().sum::<u32>() as f32 / tones.count;
    let burnt = 100.0 * tones.bins[960..].iter().sum::<u32>() as f32 / tones.count;
    let mean = tones.mean;
    // A picture that is nearly all black or all white has nothing left to judge:
    // report only that, and never call a black picture fine for a night scene.
    if mean < NOTHING[0] || black >= NEARLY_BLACK {
        let (seen, advice) = if mean < NOTHING[0] {
            ("the picture is nearly black".into(), format!("{mean:.0} of 255 on average: raise ev, add a light, or leave it to the meter"))
        } else {
            (format!("{black:.0} % of the picture is almost black"), "almost nothing is lit: add a light, open a window, or raise ev".into())
        };
        return vec![Remark { seen, advice, grave: true }];
    }
    if mean > NOTHING[1] || burnt >= NEARLY_BLACK {
        let advice = format!("{mean:.0} of 255 on average: lower ev, or leave it to the meter");
        return vec![Remark { seen: "the picture is nearly white".into(), advice, grave: true }];
    }
    let mut told: Vec<(f32, &str, Remark)> = all.iter().filter_map(|t| remark(t, slack)).collect();
    told.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut given = HashSet::new();
    told.into_iter().filter(|t| given.insert(t.1)).map(|t| t.2).collect()
}

fn whole_from(px: &[u8], w: usize, h: usize, tones: &Tones, item: &[u32], item_step: usize) -> Whole {
    let black = 100.0 * tones.bins[..65].iter().sum::<u32>() as f32 / tones.count;
    let burnt = 100.0 * tones.bins[960..].iter().sum::<u32>() as f32 / tones.count;
    let middle = tones.quantile(0.5);
    let burnt_at = if burnt >= 0.5 && w > 0 && h > 0 { burnt_place(px, w, h) } else { None };
    let noise = interior_noise(px, w, h, item, item_step);
    Whole { mean: tones.mean, middle, black, burnt, burnt_at, noise, spread: tones.spread, colour: tones.colour }
}

/// Region of the picture where burnt-out pixels are gathered, or none if spread across it.
fn burnt_place(px: &[u8], w: usize, h: usize) -> Option<&'static str> {
    let (mut sx, mut sy, mut sx2, mut sy2, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0u64);
    let (inv_w, inv_h) = (1.0 / w as f64, 1.0 / h as f64);
    let step = if w * h > 100_000 { 2 } else { 1 };
    for y in (0..h).step_by(step) {
        let fy = y as f64 * inv_h;
        let row = y * w;
        for x in (0..w).step_by(step) {
            let k = (row + x) * 3;
            let y256 = 54 * px[k] as u32 + 183 * px[k + 1] as u32 + 19 * px[k + 2] as u32;
            if y256 >= 240 * 256 {
                let fx = x as f64 * inv_w;
                sx += fx;
                sy += fy;
                sx2 += fx * fx;
                sy2 += fy * fy;
                n += 1;
            }
        }
    }
    if n == 0 {
        return None;
    }
    let nf = n as f64;
    let (mx, my) = (sx / nf, sy / nf);
    let (vx, vy) = ((sx2 / nf - mx * mx).max(0.0).sqrt(), (sy2 / nf - my * my).max(0.0).sqrt());
    // Only name a corner or side when burnt pixels sit in one part of the picture.
    if vx > 0.28 || vy > 0.28 {
        return None;
    }
    Some(place_name(mx as f32, my as f32))
}

/// Where `(x, y)` in `[0, 1]` lies in the picture, on the same thirds as `em check`.
pub fn place_name(x: f32, y: f32) -> &'static str {
    let col = if x < 0.38 { 0 } else if x > 0.62 { 2 } else { 1 };
    let row = if y < 0.38 { 0 } else if y > 0.62 { 2 } else { 1 };
    const GRID: [[&str; 3]; 3] = [
        ["top left", "top", "top right"],
        ["left", "centre", "right"],
        ["bottom left", "bottom", "bottom right"],
    ];
    GRID[row][col]
}

/// Robust estimate of high-frequency pixel noise (standard deviation, of 255)
/// from Immerkaer's 3x3 Laplacian on flat interior pixels that are neither clipped
/// black nor burnt out.
fn interior_noise(px: &[u8], w: usize, h: usize, item: &[u32], item_step: usize) -> f32 {
    if w < 6 || h < 6 || px.len() < w * h * 3 {
        return 0.0;
    }
    let (iw, ih) = (w.div_ceil(item_step), h.div_ceil(item_step));
    let has_item = item.len() == iw * ih && iw >= 3 && ih >= 3;
    let y_at = |x: usize, y: usize| -> i32 {
        let k = (y * w + x) * 3;
        (54 * px[k] as i32 + 183 * px[k + 1] as i32 + 19 * px[k + 2] as i32) >> 8
    };
    // Target ~4,000 grid samples: enough for a tight median at negligible cost.
    let step = (((w * h) as f32 / 4096.0).sqrt().ceil() as usize).max(1);
    let mut vals = Vec::with_capacity(((w / step) + 1) * ((h / step) + 1));
    for y in (1..h - 1).step_by(step) {
        let iy = y / item_step;
        for x in (1..w - 1).step_by(step) {
            if has_item {
                let ix = x / item_step;
                if ix > 0 && ix + 1 < iw && iy > 0 && iy + 1 < ih {
                    let ii = iy * iw + ix;
                    let id = item[ii];
                    if item[ii - 1] != id || item[ii + 1] != id || item[ii - iw] != id || item[ii + iw] != id {
                        continue;
                    }
                }
            }
            let c = y_at(x, y);
            if !(8..=247).contains(&c) {
                continue;
            }
            let (l, r, u, d) = (y_at(x - 1, y), y_at(x + 1, y), y_at(x, y - 1), y_at(x, y + 1));
            let (ul, ur, dl, dr) = (y_at(x - 1, y - 1), y_at(x + 1, y - 1), y_at(x - 1, y + 1), y_at(x + 1, y + 1));
            vals.push((4 * c - 2 * (l + r + u + d) + (ul + ur + dl + dr)).abs());
        }
    }
    if vals.len() < 32 {
        return 0.0;
    }
    let mid = vals.len() / 2;
    let (_, med, _) = vals.select_nth_unstable(mid);
    // For white Gaussian noise of sigma s, |L| has median s * 6 * 0.67449 = 4.0469 * s.
    *med as f32 / 4.0469
}

/// How far outside the range, in widths of it, the counsel for that and the
/// whole of it in words; nothing within so much `slack`.
fn remark(t: &Trait, slack: f32) -> Option<(f32, &'static str, Remark)> {
    let [lo, hi] = t.range;
    let (limit, words) = if t.value < lo { (lo, t.less) } else { (hi, t.more) };
    let n = |v: f32| format!("{v:.*}", (v < 10.0 && v.fract() != 0.0) as usize);
    // A hair's breadth would be told with the same number twice.
    let within = (lo * (1.0 - slack)..=hi * (1.0 + slack)).contains(&t.value) || n(t.value) == n(limit);
    let [seen, fine] = words.filter(|_| !within)?;
    let seen = seen.replace('#', &(n(t.value) + t.unit));
    let advice = format!("in nearly all of 48 photographs it was {} to {}{}. {fine}", n(lo), n(hi), t.unit);
    Some(((t.value - limit).abs() / (hi - lo), fine, Remark { seen, advice, grave: false }))
}

/// Eight pixels at a time, and how many of them there are.
fn eights(px: &[u8]) -> impl Iterator<Item = (V3x8, usize)> + '_ {
    px.chunks(3 * LANES).map(|bytes| {
        let all = Ix8::load24(bytes);
        let colour = [all, all.shr::<8>(), all.shr::<16>()].map(|c| (c & Ix8::splat(255)).to_float());
        (V3x8 { x: colour[0], y: colour[1], z: colour[2] }, bytes.len() / 3)
    })
}

fn luma(c: V3x8) -> Fx8 {
    (c * V3x8::splat(V3::LUMA)).total()
}

/// How far colours are from grey, of 255. It is what `hypot` tells, which squares in double
/// precision, but for eight at a time.
fn from_grey(c: V3x8) -> [f32; LANES] {
    let blue = (c.z * 0.5 - c.x * 0.168_736 - c.y * 0.331_264).to_array();
    let red = (c.x * 0.5 - c.y * 0.418_688 - c.z * 0.081_312).to_array();
    from_fn(|l| (f64::from(blue[l]).powi(2) + f64::from(red[l]).powi(2)).sqrt() as f32)
}

/// What the pixels are like, wherever they are.
struct Tones {
    count: f32,
    /// How many there are of each brightness, in quarters of a code value.
    bins: [u32; 1024],
    /// Brightness, how much it varies, and the distance from grey, of 255.
    mean: f32,
    spread: f32,
    colour: f32,
}

impl Tones {
    fn quantile(&self, q: f32) -> f32 {
        let mut left = (q * self.count) as i64;
        let k = self.bins.iter().position(|b| {
            left -= *b as i64;
            left < 0
        });
        k.unwrap_or(1023) as f32 / 4.0
    }

    fn of(px: &[u8]) -> Tones {
        let count = (px.len() / 3).max(1) as f32;
        let (mut bins, mut sum, mut colour, mut apart) = ([0; 1024], 0.0, 0.0, 0.0);
        for (c, n) in eights(px) {
            let bright = luma(c);
            let (bin, bright, far) = ((bright * 4.0).to_int().to_array(), bright.to_array(), from_grey(c));
            for l in 0..n {
                bins[bin[l] as usize] += 1;
                sum += bright[l];
                colour += far[l];
            }
        }
        let mean = sum / count;
        for (c, n) in eights(px) {
            luma(c).to_array()[..n].iter().for_each(|y| apart += (y - mean).powi(2));
        }
        Tones { count, bins, mean, spread: (apart / count).sqrt(), colour: colour / count }
    }
}

fn traits(tones: &Tones) -> Vec<Trait> {
    let quantile = |q: f32| tones.quantile(q);
    let share = |bins: &[u32]| 100.0 * bins.iter().sum::<u32>() as f32 / tones.count;
    vec![
        Trait {
            value: tones.mean,
            unit: " of 255",
            range: [40.0, 160.0],
            less: Some(["the picture is dark, # on average", "Fine for a night scene; otherwise raise ev."]),
            more: Some(["the picture is bright, # on average", "Fine for snow or a white studio; otherwise lower ev."]),
        },
        Trait {
            value: tones.spread,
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
            value: share(&tones.bins[..65]),
            unit: " %",
            range: [0.0, 48.0],
            less: None,
            more: Some(["# of the picture is almost black", "Fine for a night scene; otherwise raise ev."]),
        },
        Trait {
            value: share(&tones.bins[960..]),
            unit: " %",
            range: [0.0, 9.0],
            less: None,
            more: Some(["# of the picture is burnt out", "Fine for snow or a window by day; otherwise lower ev."]),
        },
        Trait {
            value: tones.colour,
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
        let told = unlike(&picture(64, 64, |x, _| 100.0 + x as f32), 64, 64, false);
        for what in ["flat", "nothing is black", "nothing is bright", "pale"] {
            assert!(told.iter().any(|t| t.seen.contains(what)), "{what}: {told:?}");
        }
        assert_eq!(told.len(), 4, "{told:?}");
    }

    /// All pixels count, and the same wherever they stand, also those behind the last eight.
    #[test]
    fn tones_are_those_of_all_pixels() {
        let colours = [[255, 0, 0], [0, 0, 255], [90, 91, 92], [0, 0, 0], [255, 255, 255], [7, 200, 31]];
        for n in [1, 8, 29] {
            let px: Vec<[u8; 3]> = (0..n).map(|i| colours[i * i % 6]).collect();
            let of = |f: &dyn Fn(V3) -> f32| px.iter().map(|c| f(V3::new(c[0].into(), c[1].into(), c[2].into()))).sum::<f32>() / n as f32;
            let grey = |c: V3| (0.5 * c.z - 0.168_736 * c.x - 0.331_264 * c.y).hypot(0.5 * c.x - 0.418_688 * c.y - 0.081_312 * c.z);
            let tones = Tones::of(px.as_flattened());
            let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
            assert!(near(tones.mean, of(&V3::luma)) && near(tones.colour, of(&grey)), "{n} pixels");
            assert!(near(tones.spread, of(&|c| (c.luma() - tones.mean).powi(2)).sqrt()), "{n} pixels");
            let least = px.iter().filter(|c| **c == [0; 3]).count() as u32;
            assert!(tones.bins[0] == least && tones.bins.iter().sum::<u32>() == n as u32, "{n} pixels");
        }
    }

    #[test]
    fn a_night_is_told_to_be_fine() {
        let night = |lit: usize| unlike(&picture(100, 100, move |x, y| if x < lit { if y % 2 == 0 { 220.0 } else { 90.0 } } else { 2.0 }), 100, 100, false);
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
        let told = unlike(&picture(1280, 720, |x, y| if (x / 40 + y / 40) % 2 == 0 { 10.0 } else { 230.0 }), 1280, 720, false);
        assert!(told.iter().any(|t| t.seen.starts_with("edges are hard all over, 1 px wide")), "{told:?}");
    }

    #[test]
    fn coarse_shapes_alone_have_a_steep_slope() {
        let wave = |k: f32| picture(1280, 704, move |x, y| 128.0 + 100.0 * (x as f32 / k).sin() * (y as f32 / k).cos());
        let luma = |p: Vec<u8>| p.chunks_exact(3).map(|c| c[0] as f32).collect::<Vec<_>>();
        let (fine, coarse) = (slope(&luma(wave(1.5)), 1280, 704), slope(&luma(wave(60.0)), 1280, 704));
        assert!(fine < 0.0 && coarse > 0.8, "{fine} {coarse}");
    }

    #[test]
    fn nearly_all_black_is_never_fine_for_a_night_scene() {
        let pitch = unlike(&picture(100, 100, |_, _| 0.0), 100, 100, false);
        assert!(pitch.iter().any(|r| r.grave && r.seen.contains("nearly black")), "{pitch:?}");
        assert!(!pitch.iter().any(|r| r.advice.contains("night scene")), "{pitch:?}");
        // Even with a tiny bright speck bringing mean above 5, 97% black is never called fine.
        let speck = unlike(&picture(100, 100, |x, y| if x < 3 { if y % 2 == 0 { 250.0 } else { 220.0 } } else { 1.0 }), 100, 100, false);
        assert!(speck.iter().any(|r| r.grave), "{speck:?}");
        assert!(!speck.iter().any(|r| r.advice.contains("night scene")), "{speck:?}");
    }

    #[test]
    fn whole_finds_burnt_corner_and_noise() {
        let mut px = picture(120, 80, |x, y| if x < 24 && y < 16 { 252.0 } else { 100.0 });
        let (_, w) = unlike_and_whole(&px, 120, 80, true, &[], 1);
        assert!((w.burnt - 4.0).abs() < 0.2 && w.burnt_at == Some("top left"), "{w:?}");
        assert!(w.noise < 0.5 && (w.middle - 100.0).abs() < 1.0, "{w:?}");
        let mut state = 1u32;
        for c in px.chunks_exact_mut(3) {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = ((state >> 24) as f32 / 255.0 - 0.5) * 40.0;
            let v = (c[0] as f32 + n).clamp(0.0, 255.0) as u8;
            c.fill(v);
        }
        let (_, noisy) = unlike_and_whole(&px, 120, 80, true, &[], 1);
        assert!(noisy.noise > 8.0, "{noisy:?}");
    }
}
