//! Exposure and white balance, set once per shot the way a careful
//! photographer does: read the light that falls on the subject, glance at
//! how bright the picture is, make sure the highlights hold, and leave dim
//! scenes dim and candle light golden. Then, for film, choose the paper: harder
//! for a scene of little contrast, softer for a harsh one, and exposed until its
//! darkest corner is black. A camera has one curve for all: haze stays pale and
//! the troughs of a calm sea grey.

use crate::develop::tones;
use em_base::{color, par, simd::columns8, Fx8, V3x8, LANES, V3};
use em_render::{Frame, Lines};
use em_scene::{Look, Response};
use std::ops::Range;

/// What the camera is set to: a scale from cd/m^2 to scene-linear values in
/// which 0.18 is mid grey, and per-channel gains; and what it is printed on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Exposure {
    pub scale: f32,
    pub balance: V3,
    pub paper: Paper,
}

/// Contrast of the print. Tones move apart by the factor `grade`, except the
/// one `middle` stops from mid grey, which stays as it is; and what would come
/// out with the code values `ends`, of 1, comes out black and white.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Paper {
    pub grade: f32,
    pub middle: f32,
    pub ends: [f32; 2],
}

impl Default for Paper {
    fn default() -> Paper {
        Paper { grade: 1.0, middle: 0.0, ends: [0.0, 1.0] }
    }
}

/// Readings from left to right. As many however large the picture is: what
/// other patches see is another picture, that would be exposed otherwise.
const ACROSS: usize = 48;
/// Say of the light on the subject against that of the picture's brightness.
/// A meter in the hand would give the light all of it; opening up a little
/// for dark things and stopping down for pale ones looks more natural.
const INCIDENT: f32 = 0.72;
/// Stops above a neutral reading: pictures of things on tables, streets and
/// fields are printed a little brighter than the average suggests.
const PUSH: f32 = 0.35;
/// Illuminance below which pictures stay darker, lux, and by how many stops
/// per halving of the light.
const BRIGHT: f32 = 1000.0;
const DIMMING: f32 = 0.16;
/// Illuminance below which it is night, lux, and the stops that pictures are
/// darker by for every further halving.
const NIGHT: f32 = 1.0;
const DARKENING: f32 = 0.35;
/// Scene-linear value that the brightest few per cent of the picture should
/// stay under, and the stops that may be given up for it.
const CEILING: f32 = 3.0;
const YIELD: f32 = 1.2;
/// Whoever takes a picture of a lit table under the night sky exposes for the
/// table. A room by day is another matter: there the window may burn out. So
/// where half of the picture is as dark as things of mid grey in the light of
/// `DARK` lux, not at all at the first number and all the way at the second, a
/// white card that lies where one would be brighter than the scene-linear value
/// `LIT` comes out as that on average, and walnut stays brown; `THINGS` are the
/// shares of the picture from which on such places have a say and all of the say.
const DARK: [f32; 2] = [4.0, 0.5];
const LIT: f32 = 1.0;
const THINGS: [f32; 2] = [0.01, 0.05];
/// Who takes a picture of the sky exposes for it: the scene-linear value that
/// its brightest tenth stays under, and the shares of the picture from which
/// on it has a say and all of the say.
const HEAVEN: f32 = 1.0;
const SKYLINE: [f32; 2] = [0.05, 0.35];
/// Who takes a picture of lamps far out of focus exposes for their discs: what
/// the brightest tenth of them stays under, just short of white, and the shares
/// of the picture from which on they have a say and all of the say. None is left
/// to them where so much of the picture is in focus and shows something: it is a
/// picture of that.
const DISCS: f32 = 1.8;
const BOKEH: [f32; 2] = [0.01, 0.05];
const SUBJECT: [f32; 2] = [0.03, 0.12];
const SHOWN: f32 = 0.02;
/// Blur discs up to this share of the picture's width pass for focus there.
const KEEN: f32 = 0.004;
/// Albedo from which the light on a surface can be read off it.
const BLACK: f32 = 0.004;
/// Daylight in mired, the unit in which steps of colour temperature look
/// equal.
const DAY: f32 = 154.0;
/// Light up to so much warmer, of the sun or in a room by day, is set to
/// neutral, as nobody wants yellow china for breakfast. For the rest of the
/// way to lamps the balance goes this share along, and for the blue light of
/// shade and dusk that one: they are to show what they are.
const SUNNY: f32 = 50.0;
const ADAPTED: f32 = 0.55;
const SHADE: f32 = 0.7;
/// Beyond tungsten lamps film and eye stop following, mired.
const TUNGSTEN: f32 = 310.0;

/// Spread of the tones a print aims at, as the standard deviation of its code
/// values, of 1. Photographs have 0.15 to 0.30, half of them more than 0.22.
const SPREAD: f32 = 0.22;
/// Share of the way there that the paper goes (fog stays soft), and the
/// grades there are.
const ANSWER: f32 = 0.65;
const GRADES: [f32; 2] = [0.85, 1.6];
/// Code values, of 1, of the darkest and of the brightest hundredth of a
/// photograph, and how far black and white are moved for them at most.
const RANGE: [f32; 2] = [0.03, 0.94];
const MOVES: f32 = 0.08;

/// What the meter sees in one direction.
struct Patch {
    /// Light coming from there.
    light: V3,
    /// Light a white card would send if it lay there.
    card: V3,
    /// Weight of the card's reading; zero for sky, glass, metal and lamps.
    trust: f32,
    /// How much of the subject this is: in focus and near the middle.
    subject: f32,
    /// Nothing but open sky.
    sky: bool,
    /// The share of it that is in focus.
    keen: f32,
    /// The share that discs of lamps cover, and their light there.
    covered: f32,
    discs: V3,
}

/// Whether the look itself says how a shot is exposed, so that no frame is
/// needed to meter it.
pub fn is_told(look: &Look) -> bool {
    look.ev100.is_some() && look.white > 0.0
}

/// Meter the frames of a shot (any size, noise tolerated) and apply the
/// look's corrections.
pub fn meter(frames: &[Frame], look: &Look) -> Exposure {
    let patches: Vec<Vec<Patch>> = frames.iter().map(patches).collect();
    let balance = balance(&patches, look);
    if let Some(ev) = look.ev100 {
        // Saturation-based speed: the scale puts 18% grey where a meter would.
        return Exposure { scale: 1.0 / (1.2 * 2f32.powf(ev)), balance, paper: Paper::default() };
    }
    // The middle one: a lamp may pass close by in another.
    let mut scales: Vec<f32> = patches.iter().map(|p| automatic(p, balance)).collect();
    scales.sort_by(f32::total_cmp);
    let scale = scales[scales.len() / 2];
    let paper = match look.response {
        Response::Film => paper(&patches, scale, balance),
        Response::Sensor => Paper::default(),
    };
    Exposure { scale, balance, paper }
}

/// The paper on which these tones, exposed like this, come close to the spread
/// and to the range that photographs have.
fn paper(patches: &[Vec<Patch>], scale: f32, balance: V3) -> Paper {
    let look = Look::default();
    let gain = balance * scale;
    let lights: Vec<Vec<V3>> = patches.iter().map(|f| f.iter().map(|p| p.light * gain).collect()).collect();
    let count = lights.iter().map(Vec::len).sum::<usize>().max(1) as f32;
    let stop = |c: &V3| (c.luma().max(1e-9) / 0.18).log2().clamp(-5.0, 3.0);
    let middle = lights.iter().flatten().map(stop).sum::<f32>() / count;
    let print = |grade: f32| {
        let paper = Paper { grade, middle, ..Paper::default() };
        let codes = |f: &Vec<V3>| tones(f, &look, paper, balance).into_iter().map(V3::luma).collect();
        let prints: Vec<Vec<f32>> = lights.iter().map(codes).collect();
        let ends = ends(&prints);
        (Paper { ends, ..paper }, prints.iter().map(|p| deviation(p)).sum::<f32>() / prints.len() as f32 / (ends[1] - ends[0]))
    };
    let (mut lo, mut hi) = (0.5f32, 4.0f32);
    for _ in 0..10 {
        let mid = (lo * hi).sqrt();
        if print(mid).1 < SPREAD {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    print(lo.powf(ANSWER).clamp(GRADES[0], GRADES[1])).0
}

fn deviation(codes: &[f32]) -> f32 {
    let n = codes.len().max(1) as f32;
    let mean = codes.iter().sum::<f32>() / n;
    (codes.iter().map(|c| (c - mean).powi(2)).sum::<f32>() / n).sqrt()
}

/// Which code values should be black and white, so that these pictures come
/// closer to the range of a photograph. What has it already is left alone.
fn ends(prints: &[Vec<f32>]) -> [f32; 2] {
    let at = |share: f32| {
        let of = |p: &Vec<f32>| {
            let (mut p, k) = (p.clone(), (p.len() as f32 * share) as usize);
            (k < p.len()).then(|| *p.select_nth_unstable_by(k, f32::total_cmp).1)
        };
        let all: Vec<f32> = prints.iter().filter_map(of).collect();
        all.iter().sum::<f32>() / all.len().max(1) as f32
    };
    let (dark, bright) = (at(0.01), at(0.99));
    let to = [dark - ANSWER * (dark - RANGE[0]).max(0.0), bright + ANSWER * (RANGE[1] - bright).max(0.0)];
    let slope = (bright - dark).max(0.1) / (to[1] - to[0]).max(0.1);
    let black = dark - to[0] * slope;
    [black.clamp(0.0, MOVES), (black + slope).clamp(1.0 - MOVES, 1.0)]
}

/// What the pixels of a patch add up to.
#[derive(Copy, Clone)]
struct Sums {
    /// Light of `Part::Body` and `Part::Gloss`, and the shares that are in focus: by a loose
    /// measure and by that of `KEEN`.
    lit: [f32; LANES],
    /// All light and the albedo.
    all: [f32; LANES],
    sky: bool,
    covered: f32,
    discs: V3,
}

fn patches(f: &Frame) -> Vec<Patch> {
    let nx = ACROSS.min(f.w);
    let ny = (f.h * nx / f.w).max(1);
    let row = |by: usize| {
        let down = by * f.h / ny..(by + 1) * f.h / ny;
        let across: Vec<Range<usize>> = (0..nx).map(|bx| bx * f.w / nx..(bx + 1) * f.w / nx).collect();
        let y = (by as f32 + 0.5) / ny as f32 - 0.5;
        let patch = |(bx, sums): (usize, Sums)| {
            let x = (bx as f32 + 0.5) / nx as f32 - 0.5;
            patch(&sums, (down.len() * across[bx].len()) as f32, x * x + y * y)
        };
        sums(f, down.clone(), &across).into_iter().enumerate().filter_map(patch).collect::<Vec<_>>()
    };
    if f.w * f.h < 65_536 || par::threads() <= 1 {
        (0..ny).flat_map(row).collect()
    } else {
        par::map(ny, row).into_iter().flatten().collect()
    }
}

/// The sums of a row of patches: one for each of the pieces `across` the lines `down`.
fn sums(f: &Frame, down: Range<usize>, across: &[Range<usize>]) -> Vec<Sums> {
    let cam = &f.camera;
    let (eye, fwd) = (V3x8::splat(cam.xf[0].o), V3x8::splat(-cam.xf[0].z));
    let focus = Fx8::splat(cam.focus[0]);
    // Blur disc at infinity as a share of the picture's width.
    let blur = cam.pupil() / (cam.half_width() * cam.focus[0]);
    let mut sums = vec![Sums { lit: [0.0; LANES], all: [0.0; LANES], sky: true, covered: 0.0, discs: V3::ZERO }; across.len()];
    let mut lines = Lines::new(f);
    let mut light = vec![V3::ZERO; f.w];
    // The numbers of every pixel of a line side by side, as they are added up.
    let mut pixels = vec![[Fx8::zero(); 2]; f.w.next_multiple_of(LANES)];
    for y in down {
        light.copy_from_slice(f.line(&f.air.light.mean, y));
        lines.complete(y, &mut light);
        let (places, albedo) = (lines.places(y), f.line(&f.guides.body, y));
        let [body, gloss] = lines.lit(y);
        for ((g, place), pixels) in places.enumerate().zip(pixels.chunks_exact_mut(LANES)) {
            let depth = ((place - eye) * fwd).total().max(Fx8::splat(1e-3));
            let disc = (focus / depth).inv() * blur;
            let within = |size: f32| ((disc / size).sq() + 1.0).recip();
            let (b, r) = (body[g], gloss[g]);
            let (c, a) = (V3x8::load(&light[g * LANES..]), V3x8::load(&albedo[g * LANES..]));
            let lit = by_pixel([b.x, b.y, b.z, r.x, r.y, r.z, within(0.02), within(KEEN)]);
            let all = by_pixel([c.x, c.y, c.z, a.x, a.y, a.z, Fx8::zero(), Fx8::zero()]);
            pixels.iter_mut().zip(lit.into_iter().zip(all)).for_each(|(p, (lit, all))| *p = [lit, all]);
        }
        for (sum, across) in sums.iter_mut().zip(across) {
            let start = [Fx8::from_array(sum.lit), Fx8::from_array(sum.all)];
            let [lit, all] = pixels[across.clone()].iter().fold(start, |[a, b], [lit, all]| [a + *lit, b + *all]);
            (sum.lit, sum.all) = (lit.to_array(), all.to_array());
            sum.sky &= f.line(&f.item, y)[across.clone()].iter().all(|item| *item == u32::MAX);
        }
        if !f.overlay.is_empty() {
            for (sum, across) in sums.iter_mut().zip(across) {
                // Lamps add to what is behind them, all else hides it.
                for lamp in f.line(&f.overlay, y)[across.clone()].iter().filter(|o| o.left == 1.0 && o.light.luma() > 0.0) {
                    sum.discs += lamp.light;
                    sum.covered += 1.0;
                }
            }
        }
    }
    sums
}

/// Eight numbers for each of eight pixels, as eight pixels with all of theirs.
#[inline(always)]
fn by_pixel(numbers: [Fx8; LANES]) -> [Fx8; LANES] {
    columns8(numbers.map(Fx8::to_array).each_ref())
}

/// A patch of `n` pixels, the square of its distance from the middle of the picture being
/// `away`. None where there was no telling what light it has.
fn patch(sums: &Sums, n: f32, away: f32) -> Option<Patch> {
    let three = |s: &[f32]| V3::new(s[0], s[1], s[2]);
    let ([body, gloss], [light, albedo]) = ([0, 3].map(|i| three(&sums.lit[i..])), [0, 3].map(|i| three(&sums.all[i..])));
    let [.., sharp, keen] = sums.lit;
    if !light.is_finite() {
        return None;
    }
    // The light on even the blackest paint can be told from the little it
    // sends back; metal and glass have no body to tell it by.
    let card = (body / albedo.max(V3::splat(1e-6))).max(V3::ZERO);
    let solid = (albedo.luma() / n / BLACK).min(1.0);
    // Noise around a lamp may take all light from a patch, or more: what
    // is left tells nothing then.
    let sent = ((body + gloss).luma() / light.luma().max(1e-9)).clamp(0.0, 1.0);
    Some(Patch {
        light: light / n,
        card,
        trust: if light.luma() > 0.0 { solid * sent } else { 0.0 },
        subject: (-away * 5.0).exp() * (0.05 + sharp / n),
        sky: sums.sky,
        keen: keen / n,
        covered: sums.covered / n,
        discs: sums.discs / sums.covered.max(1.0),
    })
}

fn automatic(patches: &[Patch], balance: V3) -> f32 {
    let mut lum: Vec<f32> = patches.iter().map(|p| p.light.luma()).collect();
    lum.sort_by(f32::total_cmp);
    if lum.last().is_none_or(|l| *l <= 0.0) {
        return 1.0;
    }
    let at = |q: f32| lum[((lum.len() - 1) as f32 * q) as usize];
    // Trim both ends so that a lamp or a black corner does not decide.
    let (lo, hi) = (at(0.05).max(at(0.97) * 1e-4), at(0.97));
    let (mut seen, mut lit, mut trust, mut all) = (0.0, 0.0, 0.0, 0.0);
    for p in patches {
        seen += p.subject * p.light.luma().clamp(lo, hi).ln();
        lit += p.subject * p.trust * p.card.luma();
        trust += p.subject * p.trust;
        all += p.subject;
    }
    let seen = (seen / all).exp();
    // Without anything to hold a card to, assume things of middling grey.
    let card = if trust > 0.0 { lit / trust } else { seen / 0.25 };
    let say = INCIDENT * trust / all;
    let lux = card * std::f32::consts::PI;
    let mut ev = -say * card.log2() - (1.0 - say) * (seen / 0.18).log2() + PUSH;
    ev -= DIMMING * (BRIGHT / lux).log2().clamp(0.0, 12.0) + DARKENING * (NIGHT / lux).log2().clamp(0.0, 6.0);
    let over = (at(0.96) / CEILING).log2() + ev;
    if over > 0.0 {
        ev -= YIELD * (1.0 - (-over / YIELD).exp());
    }
    let around = at(0.5).max(1e-9) / 0.18 * std::f32::consts::PI;
    let (say, things) = burnt(patches, ev.exp2());
    ev -= say * ease(around.log2(), DARK.map(f32::log2)) * ((things / LIT).log2() + ev).max(0.0);
    let (say, sky) = heaven(patches);
    ev -= say * ((sky / HEAVEN).log2() + ev).max(0.0);
    let (say, lamps) = discs(patches, balance, ev.exp2());
    ev -= say * ((lamps / DISCS).log2() + ev).max(0.0);
    ev.exp2()
}

/// 0 to 1 between the `ends` of a range.
fn ease(x: f32, ends: [f32; 2]) -> f32 {
    let k = ((x - ends[0]) / (ends[1] - ends[0])).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// How much say the places have where a white card would be too bright in a picture
/// exposed with this `scale`, and the light of that, a mean of its logarithms. What tells
/// nothing of the light on it, a flame or the sky, is none of them.
fn burnt(patches: &[Patch], scale: f32) -> (f32, f32) {
    let things = patches.iter().map(|p| (p.card.luma(), p.trust)).filter(|(l, t)| l * scale > LIT && *t > 0.0);
    let (area, sum) = things.fold((0.0, 0.0), |(a, s), (l, t)| (a + t, s + t * l.ln()));
    (ease(area / patches.len() as f32, THINGS), if area > 0.0 { (sum / area).exp() } else { 1e-9 })
}

/// How much say the open sky has, and the light of its brightest tenth.
fn heaven(patches: &[Patch]) -> (f32, f32) {
    let mut sky: Vec<f32> = patches.iter().filter(|p| p.sky).map(|p| p.light.luma()).collect();
    sky.sort_by(f32::total_cmp);
    let share = sky.len() as f32 / patches.len() as f32;
    let light = sky.get(sky.len() * 9 / 10).copied().unwrap_or(0.0);
    (ease(share, SKYLINE), light.max(1e-9))
}

/// The same of the discs of lamps in a picture exposed with this `scale`. A
/// coloured one is burnt as soon as its strongest channel is, so that counts as
/// much as how bright it looks.
fn discs(patches: &[Patch], balance: V3, scale: f32) -> (f32, f32) {
    let bright = |c: V3| 0.5 * (c.luma() + c.max_comp());
    let mut lamps: Vec<(f32, f32)> = patches.iter().filter(|p| p.covered > 0.0).map(|p| (bright(p.discs * balance), p.covered)).collect();
    lamps.sort_by(|a, b| b.0.total_cmp(&a.0));
    let area = lamps.iter().map(|l| l.1).sum::<f32>();
    let mut before = 0.0;
    let tenth = lamps.iter().find(|l| {
        before += l.1;
        before >= 0.1 * area
    });
    let of_all = |sum: f32| sum / patches.len() as f32;
    let shown = patches.iter().filter(|p| p.light.luma() * scale > SHOWN).map(|p| p.keen).sum::<f32>();
    (ease(of_all(area), BOKEH) * (1.0 - ease(of_all(shown), SUBJECT)), tenth.map_or(0.0, |l| l.0).max(1e-9))
}

/// Gains that make part of the light's colour neutral.
fn balance(patches: &[Vec<Patch>], look: &Look) -> V3 {
    let neutral = if look.white > 0.0 {
        1e6 / look.white
    } else {
        let mut sum = V3::ZERO;
        for p in patches.iter().flatten() {
            // The light on the subject, or what shines back where no card
            // could tell.
            let (c, k) = if p.trust > 0.0 { (p.card, p.trust) } else { (p.light, 0.05) };
            sum += c * (p.subject * k);
        }
        let seen = if sum.luma() > 0.0 { mired(sum) } else { DAY };
        let off = seen - DAY;
        let told = off.clamp(0.0, SUNNY) + ADAPTED * (off - SUNNY).max(0.0) + SHADE * off.min(0.0);
        (DAY + told).min(TUNGSTEN)
    } - 45.0 * look.warmth;
    let g = V3::ONE / (color::blackbody(1e6 / neutral.max(40.0)) / color::blackbody(1e6 / DAY)).max(V3::splat(0.02));
    g / g.luma()
}

/// Colour temperature in mired of the black body with the same ratio of red
/// to blue.
fn mired(c: V3) -> f32 {
    let want = c.x.max(1e-9) / c.z.max(1e-9);
    let (mut lo, mut hi) = (40.0, 600.0);
    for _ in 0..16 {
        let m = 0.5 * (lo + hi);
        let b = color::blackbody(1e6 / m);
        if b.x < want * b.z {
            lo = m;
        } else {
            hi = m;
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::develop::tone;
    use em_base::hash::Rng;
    use em_render::{Overlay, Part, Squares};

    /// A wall of one albedo under one light, all of it in focus.
    fn wall(albedo: f32, white: V3) -> Frame {
        let mut f = Frame::new(64, 36);
        let eye = f.camera.xf[0].o;
        let p = eye - f.camera.xf[0].z * f.camera.focus[0];
        f.pos.fill(p);
        f.item.fill(0);
        for i in 0..f.pos.len() {
            show(&mut f, i, albedo, white * albedo, V3::ZERO);
        }
        f
    }

    /// Paint one pixel.
    fn show(f: &mut Frame, i: usize, albedo: f32, body: V3, air: V3) {
        f.guides.body[i] = V3::splat(albedo);
        (f.lit[0].light.mean[i], f.air.light.mean[i]) = (body, air);
    }

    fn grey(f: &Frame) -> f32 {
        let e = meter(std::slice::from_ref(f), &Look::default());
        e.scale * f.radiance(0).luma()
    }

    /// Wherever a patch begins and ends among the eights that pixels are read in, it has what
    /// each of its own would tell by itself.
    #[test]
    fn a_patch_adds_up_its_own_pixels() {
        let (w, h, mut rng) = (101, 9, Rng::new(4));
        let mut any = |n: usize| (0..n).map(|_| V3::new(rng.f(), rng.f(), rng.f())).collect::<Vec<_>>();
        let mut f = Frame { squares: Squares::new(w, h, 2), ..Frame::new(w, h) };
        (f.air.light.mean, f.shine.light.mean, f.guides.body) = (any(w * h), any(w * h), any(w * h));
        for l in &mut f.lit {
            l.light.mean = any(w * h);
            l.light.count = any(w * h).iter().map(|c| (c.x * 4.0) as u32).collect();
        }
        let (eye, fwd, focus) = (f.camera.xf[0].o, -f.camera.xf[0].z, f.camera.focus[0]);
        f.pos = any(w * h).iter().map(|c| eye + (fwd + *c * 0.1) * (focus * (0.95 + 0.1 * c.x))).collect();
        f.overlay = any(w * h).iter().map(|c| Overlay { light: *c, left: if c.x < 0.5 { 1.0 } else { 0.5 } }).collect();
        let blur = f.camera.pupil() / (f.camera.half_width() * focus);
        let (down, across) = (2..7, [0..3, 3..14, 14..15, 85..101]);
        for (sums, across) in sums(&f, down.clone(), &across).iter().zip(&across) {
            let of = |what: &dyn Fn(usize) -> V3| {
                let pixels = down.clone().flat_map(|y| across.clone().map(move |x| y * w + x));
                pixels.fold(V3::ZERO, |sum, i| sum + what(i))
            };
            let lamp = |i: usize| f.overlay[i].left == 1.0;
            let sharp = |i: usize, size: f32| 1.0 / (1.0 + (blur * (1.0 - focus / (f.place(i) - eye).dot(fwd)) / size).powi(2));
            let want = [
                (&sums.lit[..3], of(&|i| f.light(Part::Body, i))),
                (&sums.lit[3..6], of(&|i| f.light(Part::Gloss, i))),
                (&sums.lit[6..], of(&|i| V3::new(sharp(i, 0.02), sharp(i, KEEN), 0.0))),
                (&sums.all[..3], of(&|i| f.radiance(i))),
                (&sums.all[3..6], of(&|i| f.guides.body[i])),
                (&sums.discs.to_array(), of(&|i| if lamp(i) { f.overlay[i].light } else { V3::ZERO })),
                (&[sums.covered], of(&|i| if lamp(i) { V3::X } else { V3::ZERO })),
            ];
            for (k, (got, want)) in want.into_iter().enumerate() {
                let near = got.iter().zip(want.to_array()).all(|(a, b)| (a - b).abs() < 1e-3 * b.abs().max(1.0));
                assert!(near, "sum {k} of {across:?}: {got:?} instead of {want:?}");
            }
        }
    }

    #[test]
    fn a_white_wall_prints_white_and_a_black_one_black() {
        let day = V3::splat(3000.0);
        let (white, mid, black) = (grey(&wall(0.8, day)), grey(&wall(0.2, day)), grey(&wall(0.03, day)));
        assert!(white > 0.5 && white < 1.2, "{white}");
        assert!(mid > 0.18 && mid < 0.3, "{mid}");
        assert!(black < 0.1 && black > 0.03, "{black}");
    }

    #[test]
    fn black_lacquer_stays_black_under_its_shine() {
        let day = V3::splat(3000.0);
        let mut f = wall(0.005, day);
        f.lit[1].light.mean.fill(day * 0.04);
        let e = meter(std::slice::from_ref(&f), &Look::default());
        assert!(e.scale * f.radiance(0).luma() < 0.12, "{}", e.scale * f.radiance(0).luma());
    }

    #[test]
    fn dim_scenes_stay_dim() {
        let level = |lux: f32| grey(&wall(0.2, V3::splat(lux / std::f32::consts::PI)));
        assert!((level(2000.0) / level(100_000.0) - 1.0).abs() < 1e-3);
        assert!((level(10.0) / level(2000.0)).log2() < -0.8);
        assert!((level(0.1) / level(2000.0)).log2() < -1.7);
    }

    #[test]
    fn a_lamp_in_frame_does_not_close_the_iris() {
        let mut f = wall(0.3, V3::splat(100.0));
        let before = grey(&f);
        for y in 0..5 {
            for x in 40..45 {
                show(&mut f, y * 64 + x, 0.0, V3::ZERO, V3::splat(1e6));
            }
        }
        let e = meter(std::slice::from_ref(&f), &Look::default());
        let after = e.scale * f.radiance(64 * 20).luma();
        assert!((after / before).log2().abs() < 0.2, "{before} -> {after}");
    }

    /// Discs of lamps with nothing else to see are not burnt out, whatever is
    /// dimly there behind them; behind a subject in focus they may be.
    #[test]
    fn a_picture_of_lamps_is_exposed_for_them() {
        let lamps = |mut f: Frame| {
            f.overlay = vec![Overlay::NOTHING; f.w * f.h];
            for i in (0..f.w * f.h).filter(|i| i / f.w % 9 < 5 && i % f.w % 12 < 5) {
                f.overlay[i].light = V3::splat(500.0);
            }
            f
        };
        let print = |f: &Frame| meter(std::slice::from_ref(f), &Look::default()).scale * 500.0;
        let mut far = wall(0.3, V3::splat(3.0));
        // The lens is set to something nearer, and its iris wide open.
        far.camera.focus = far.camera.focus.map(|d| 0.3 * d);
        far.camera.fstop = 1.4;
        let far = lamps(far);
        let disc = print(&far);
        assert!((1.0..=1.85).contains(&disc), "{disc}");
        let near = lamps(wall(0.3, V3::splat(3.0)));
        assert!(print(&near) > 3.0, "{}", print(&near));
    }

    #[test]
    fn noise_that_leaves_no_light_somewhere_is_not_metered() {
        let mut f = wall(0.3, V3::splat(100.0));
        let before = grey(&f);
        for air in [-30.0, -30.0001, -200.0] {
            for i in (0..4).flat_map(|y| (24..28).map(move |x| (16 + y) * 64 + x)) {
                show(&mut f, i, 0.3, V3::splat(30.0), V3::splat(air));
            }
            let after = grey(&f);
            assert!((after / before).log2().abs() < 0.1, "{before} -> {after}");
        }
    }

    #[test]
    fn a_sunset_is_exposed_for_its_sky() {
        // A dark sea below a bright sky.
        let mut f = wall(0.02, V3::splat(1000.0));
        for i in 0..64 * 20 {
            f.item[i] = u32::MAX;
            show(&mut f, i, 0.0, V3::ZERO, V3::splat(16_000.0));
        }
        let sky = grey(&f);
        assert!(sky > 0.7 && sky < 1.05, "{sky}");
        // What is seen through a small window does not matter.
        let mut g = wall(0.2, V3::splat(1000.0));
        let room = grey(&g);
        for i in 0..64 * 2 {
            g.item[i] = u32::MAX;
        }
        let after = meter(std::slice::from_ref(&g), &Look::default()).scale * g.radiance(64 * 20).luma();
        assert!((after / room).log2().abs() < 0.1, "{room} -> {after}");
    }

    #[test]
    fn moonlight_stays_dark() {
        let print = |lux: f32| {
            let f = wall(0.2, V3::splat(lux / std::f32::consts::PI));
            f.radiance(0).luma() * meter(std::slice::from_ref(&f), &Look::default()).scale
        };
        let (day, night) = (print(20_000.0), print(0.1));
        assert!((night / day).log2() < -3.0, "{day:?} {night:?}");
    }

    /// The top of a table in the light of a candle, a tenth of the picture, and the night
    /// around it. A window of the same size in a room by day may still burn out.
    #[test]
    fn a_lit_table_is_not_lost_in_the_night() {
        let print = |around: f32, there: f32| {
            let card = |lux: f32| V3::splat(lux / std::f32::consts::PI);
            let mut f = wall(0.2, card(around));
            for i in (0..64 * 36).filter(|i| (16..24).contains(&(i / 64)) && (18..46).contains(&(i % 64))) {
                show(&mut f, i, 0.4, card(there) * 0.4, V3::ZERO);
            }
            let scale = meter(std::slice::from_ref(&f), &Look::default()).scale;
            (scale * f.radiance(0).luma(), scale * f.radiance(20 * 64 + 32).luma())
        };
        for (around, there) in [(0.005, 15.0), (0.005, 200.0), (0.1, 15.0)] {
            let (night, table) = print(around, there);
            assert!(table > 0.2 && table < 0.6, "{table}");
            assert!(night < 0.01, "{night}");
        }
        let (_, window) = print(100.0, 20_000.0);
        assert!(window > 3.0, "{window}");
    }

    #[test]
    fn a_blinding_moment_does_not_darken_the_shot() {
        let calm = wall(0.3, V3::splat(100.0));
        let (blind, look) = (wall(0.3, V3::splat(1e5)), Look::default());
        let shot = meter(&[calm.clone(), blind, calm.clone()], &look);
        assert_eq!(shot.scale, meter(&[calm], &look).scale);
    }

    #[test]
    fn flat_scenes_get_harder_paper_and_harsh_ones_softer() {
        // Half of the wall in one tone, half in another.
        let two = |a: f32, b: f32| {
            let mut f = wall(a, V3::splat(1000.0));
            (0..f.pos.len()).filter(|i| i % 64 < 32).for_each(|i| show(&mut f, i, b, V3::splat(1000.0 * b), V3::ZERO));
            f
        };
        let shot = |f: &Frame, look: &Look| meter(std::slice::from_ref(f), look);
        let (flat, harsh) = (two(0.3, 0.2), two(0.8, 0.01));
        let (hard, soft) = (shot(&flat, &Look::default()), shot(&harsh, &Look::default()));
        assert!(hard.paper.grade > 1.3 && soft.paper.grade < 1.0, "{hard:?} {soft:?}");
        // The two tones move apart about where they were.
        let print = |light: f32, paper: Paper| tone(V3::splat(light * hard.scale), &Look::default(), paper, V3::ONE).y;
        let [plain, on_it] = [Paper::default(), hard.paper].map(|p| [print(200.0, p), print(300.0, p)]);
        assert!(on_it[0] < plain[0] - 0.01 && on_it[1] > plain[1] + 0.01, "{plain:?} {on_it:?}");
        // Whoever sets the exposure by hand gets what they set, and a camera
        // has no paper.
        for look in [Look { ev100: Some(9.0), ..Look::default() }, Look { response: Response::Sensor, ..Look::default() }] {
            assert_eq!(shot(&flat, &look).paper, Paper::default());
        }
    }

    /// Pictures without black or white get some of it, those with both stay as
    /// they are, and fog does not turn into night.
    #[test]
    fn prints_reach_black_and_white() {
        let ramp = |lo: f32, hi: f32| vec![(0..1000).map(|i| lo + (hi - lo) * i as f32 / 999.0).collect::<Vec<f32>>()];
        assert_eq!(ends(&ramp(0.0, 1.0)), [0.0, 1.0]);
        assert_eq!(ends(&ramp(0.3, 0.6)), [MOVES, 1.0 - MOVES]);
        let [black, white] = ends(&ramp(0.05, 0.9));
        let print = |c: f32| (c - black) / (white - black);
        assert!((0.025..0.045).contains(&print(0.0585)) && (0.91..0.93).contains(&print(0.8915)), "{black} {white}");
    }

    #[test]
    fn candle_light_stays_golden_and_daylight_neutral() {
        let print = |kelvin: f32| {
            let f = wall(0.5, color::blackbody(kelvin) * 100.0);
            let e = meter(std::slice::from_ref(&f), &Look::default());
            let c = f.radiance(0) * e.balance;
            c.x / c.z
        };
        let (candle, bulb, day, room) = (print(1900.0), print(2900.0), print(5600.0), print(4900.0));
        assert!([day, room].iter().all(|c| (0.97..1.03).contains(c)), "{day} {room}");
        assert!((0.7..0.97).contains(&print(9000.0)), "shade is no longer blue");
        assert!(bulb > 1.5 && bulb < 2.6, "{bulb}");
        assert!(candle > 1.5 * bulb, "{candle}");
    }
}
