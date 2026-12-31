//! From the light on film or sensor to the light coming back from the finished
//! picture.
//!
//! The curve of film is the chain measured on Kodak's data sheets, a 5219
//! negative printed on 2383: density over exposure in stops. A print is made
//! for a dark theatre, so its densities are scaled down for a screen in a lit
//! room. One curve serves all three layers, which keeps grey neutral; the
//! colour of a stock lives in its blacks, its clear film and its tints.
//!
//! That of a sensor is what cameras make of their own readings: steeper than
//! film in the lights, and at an end three stops above mid grey.

use super::burnt::FILM;
use super::sensor::{Sensor, WHITE};
use crate::expose::Paper;
use em_base::{Fx8, V3x8, LANES, V3};
use em_scene::{Look, Response};

/// Greatest density of the chain, over the factor for a lit room, in units
/// of ln 10.
const DEPTH: f32 = 3.868 / 1.42 * std::f32::consts::LN_10;
/// Steepness per stop, stop of the inflection and skew.
const STEEP: f32 = 0.668;
const BEND: f32 = -1.398;
const SKEW: f32 = 1.056;

/// Light that still comes through the print where it is densest. The look says
/// how black that is.
const DENSEST: f32 = 0.001_89;

/// Share of each layer's exposure that the other layers of film see too. It
/// bends strong colours towards white as they get brighter, as dyes do.
const LEAK: f32 = 0.13;
/// Share of that leak which the inter-layer effects of the print take back.
const RETURN: f32 = 0.10;

/// Share of the light of clear film from which on the tint of the lights gives
/// way. What is burnt out has lost all of its dyes: it is as white as the film.
const CLEAR: f32 = 0.8;

/// Share of the weakest colour that a stronger saturation may take away.
const WEAKEST: f32 = 0.5;

/// The curve of a camera as a skewed logistic in stops: the code value it runs
/// to, its steepness, what it starts from and its skew. Mid grey comes out at
/// 122 of 255, one stop more at 172, two at 220, and white is reached at 3.0. That is
/// what 85 photographs of lamps say, where one blurred lamp lies over another and
/// their light adds up, and it is where grey stands beside a full photosite by which
/// the speed of a sensor is told (ISO 12232).
const RUNS_TO: f32 = 1.18;
const RISES: f32 = 0.75;
const STARTS: f32 = 2.332;
const LEANS: f32 = 0.75;

/// Eights of pixels that are printed together. Each function goes over all of them before the next
/// one begins: a logarithm is a long chain of small steps, and only where nothing else has to wait
/// for its end does the processor work at those of many pixels at a time.
const STRETCH: usize = 32;

/// A look, resolved to the numbers the inner loop needs.
pub struct Print {
    response: Response,
    /// Stops of light and dark that the paper adds for every stop away from
    /// its middle.
    harder: f32,
    middle: f32,
    /// Stops on the negative to stops on the print.
    contrast: f32,
    saturation: Fx8,
    /// One over the light through the print where the negative is full.
    clear: f32,
    shadows: V3x8,
    lights: V3x8,
    black: V3x8,
    /// Clear film minus black.
    span: V3x8,
    /// Code value that is made black, and what makes the other end white.
    floor: f32,
    stretch: f32,
    mono: Option<V3x8>,
    /// Light that lay on a sensor everywhere, haze or glare: what its black is made of.
    pub veil: V3x8,
}

impl Print {
    pub fn new(look: &Look, paper: Paper) -> Print {
        let even = |c: V3| c / c.luma().max(1e-6);
        let harder = paper.grade - 1.0;
        // Film without light has a colour of its own. A sensor has none: where its picture is
        // not black it has seen something, and has counted it with all the noise of light so weak.
        let (veil, black) = match look.response {
            Response::Film => (V3::ZERO, look.black),
            Response::Sensor => {
                let stops = |x: f32| (seen(x) + paper.middle * harder) / (look.contrast + harder);
                (look.black.map(|x| if x > 0.0 { 0.18 * stops(x).exp2() } else { 0.0 }), V3::ZERO)
            }
        };
        // The negative is clear on the print where it is full. A sensor has its
        // own end, and one that sees nothing says so.
        let (clear, dense) = match look.response {
            Response::Film => {
                let full = (FILM / 0.18).log2();
                let clear = of_one(|line| through(line, look.contrast), full + (full - paper.middle) * harder).recip();
                (clear, DENSEST * clear)
            }
            Response::Sensor => (1.0, 0.0),
        };
        Print {
            response: look.response,
            harder,
            middle: paper.middle,
            contrast: look.contrast,
            saturation: Fx8::splat(look.saturation),
            clear,
            shadows: V3x8::splat(even(look.shadows)),
            lights: V3x8::splat(even(look.lights)),
            black: V3x8::splat(black - (look.paper - black) * (dense / (1.0 - dense))),
            span: V3x8::splat((look.paper - black) / (1.0 - dense)),
            floor: paper.ends[0],
            stretch: 1.0 / (paper.ends[1] - paper.ends[0]),
            mono: (look.mono.max_comp() > 0.0)
                .then(|| V3x8::splat(look.mono / (look.mono.x + look.mono.y + look.mono.z))),
            veil: V3x8::splat(veil),
        }
    }

    /// Exposure of the three layers in stops from mid grey, for a line of light. The paper moves
    /// light and dark apart but all layers alike: were each one left to itself,
    /// a hard paper would turn brown wood orange.
    pub fn expose(&self, line: &mut [V3x8]) {
        line.chunks_mut(STRETCH).for_each(|some| match self.response {
            Response::Film => self.negative(some),
            Response::Sensor => self.reading(some),
        });
    }

    #[inline(always)]
    fn negative(&self, line: &mut [V3x8]) {
        let mut moved = [Fx8::zero(); STRETCH];
        // On ordinary paper nothing is moved.
        if self.harder != 0.0 {
            line.iter().zip(&mut moved).for_each(|(c, m)| *m = (stops(c.luma()) - self.middle) * self.harder);
        }
        for c in line.iter_mut() {
            *c = match self.mono {
                Some(m) => V3x8::gray(c.dot(m)),
                None => *c * (1.0 - LEAK) + V3x8::gray((c.x + c.y + c.z) * (LEAK / 3.0)),
            };
        }
        each(line, stops);
        line.iter_mut().zip(moved).for_each(|(c, m)| *c += V3x8::gray(m));
    }

    #[inline(always)]
    fn reading(&self, line: &mut [V3x8]) {
        // The colours have been told apart already.
        let mut bright = [Fx8::zero(); STRETCH];
        let as_is = self.harder == 0.0 && self.contrast == 1.0;
        if !as_is {
            line.iter().zip(&mut bright).for_each(|(c, b)| *b = stops(c.luma()));
        }
        if let Some(m) = self.mono {
            line.iter_mut().for_each(|c| *c = V3x8::gray(c.dot(m)));
        }
        each(line, stops);
        if as_is {
            return;
        }
        // What has filled up the photosites is white, however soft the rest. That begins a
        // little below mid grey, or on hard paper something bright could end up darker than
        // what is less bright.
        let full = Fx8::splat((WHITE / 0.18).log2());
        for (c, bright) in line.iter_mut().zip(bright) {
            let left = bright.smoothstep(Fx8::splat(-0.6), full).inv();
            let moved = (bright - self.middle) * self.harder;
            *c += (*c * (self.contrast - 1.0) + V3x8::gray(moved)) * left;
        }
    }

    /// The picture made from a line of exposures, as sRGB code values in [0, 1].
    pub fn show(&self, line: &mut [V3x8]) {
        for some in line.chunks_mut(STRETCH) {
            match self.response {
                // With the grain in it.
                Response::Film => film(some, self.contrast, self.clear),
                Response::Sensor => camera(some),
            }
            some.iter_mut().for_each(|c| *c = self.coloured(*c));
            encode(some);
            each(some, |x| ((x - self.floor) * self.stretch).saturate());
        }
    }

    /// Light of the picture with the colours that the look gives it.
    #[inline(always)]
    fn coloured(&self, c: V3x8) -> V3x8 {
        let l = c.luma().saturate();
        // More colour than there is cannot be had: at most half of the weakest
        // of the three is given up for it, or strong reds would all end in the
        // same one, that of a screen.
        let weakest = c.x.min(c.y).min(c.z).max(Fx8::zero());
        let most = weakest * WEAKEST / (l - weakest).max(Fx8::splat(1e-6)) + 1.0;
        let c = V3x8::gray(l) + (c - V3x8::gray(l)) * self.saturation.min(most);
        // Tints cross over around mid grey, which stays put.
        let gone = ((l - CLEAR) * (1.0 / (1.0 - CLEAR))).saturate();
        let c = c * V3x8::mix(V3x8::mix(self.shadows, self.lights, l.sqrt()), V3x8::one(), gone);
        self.black + self.span * c
    }
}

/// Let `f` change every colour of a line.
#[inline(always)]
fn each(line: &mut [V3x8], f: impl Fn(Fx8) -> Fx8) {
    line.iter_mut().for_each(|c| *c = V3x8 { x: f(c.x), y: f(c.y), z: f(c.z) });
}

/// The same for a function of what it is and of what it was `before`.
#[inline(always)]
fn both(line: &mut [V3x8], before: &[V3x8], f: impl Fn(Fx8, Fx8) -> Fx8) {
    line.iter_mut().zip(before).for_each(|(c, b)| *c = V3x8 { x: f(c.x, b.x), y: f(c.y, b.y), z: f(c.z, b.z) });
}

/// A stretch of a line as it is.
#[inline(always)]
fn copied(line: &[V3x8]) -> [V3x8; STRETCH] {
    let mut copy = [V3x8::zero(); STRETCH];
    copy[..line.len()].copy_from_slice(line);
    copy
}

/// What `f` makes of a single number.
fn of_one(f: impl Fn(&mut [V3x8]), x: f32) -> f32 {
    let mut line = [V3x8::splat(V3::splat(x))];
    f(&mut line);
    line[0].x.lane(0)
}

#[inline(always)]
fn stops(light: Fx8) -> Fx8 {
    (light * (1.0 / 0.18)).max(Fx8::splat(1e-6)).ln() * std::f32::consts::LOG2_E
}

/// Light that comes through a print of this contrast after so many stops from mid grey.
#[inline(always)]
fn through(line: &mut [V3x8], contrast: f32) {
    each(line, |stops| ((stops * contrast - BEND) * STEEP).exp() + 1.0);
    each(line, |x| x.ln() * -SKEW);
    each(line, |x| x.exp() * -DEPTH);
    each(line, Fx8::exp);
}

/// The three layers of a print together, `clear` being what makes its clear film
/// white.
#[inline(always)]
fn film(line: &mut [V3x8], contrast: f32, clear: f32) {
    through(line, contrast);
    for c in line {
        let own = *c * clear;
        let shared = (own.x + own.y + own.z) * (RETURN / 3.0);
        *c = (own - V3x8::gray(shared)) * (1.0 / (1.0 - RETURN));
    }
}

/// Light of the picture that a camera makes itself. More than 1 is white.
#[inline(always)]
fn camera(line: &mut [V3x8]) {
    each(line, |stops| (stops * -RISES).exp() * STARTS + 1.0);
    each(line, |x| x.ln() * -LEANS);
    each(line, |x| x.exp() * RUNS_TO);
    let code = copied(line);
    each(line, |code| ((code + 0.055) * (1.0 / 1.055)).ln() * 2.4);
    both(line, &code, |x, code| code.le(Fx8::splat(0.040_45)).select(code * (1.0 / 12.92), x.exp()));
}

/// The way back through `camera`: stops from mid grey of what is shown as so much light.
fn seen(x: f32) -> f32 {
    let code = of_one(encode, x).max(1e-4);
    -(((code / RUNS_TO).powf(-1.0 / LEANS) - 1.0) / STARTS).ln() / RISES
}

/// Linear display light to sRGB code value, limited to what a screen shows.
#[inline(always)]
fn encode(line: &mut [V3x8]) {
    each(line, Fx8::saturate);
    let light = copied(line);
    each(line, |x| x.ln() * (1.0 / 2.4));
    both(line, &light, |x, light| light.le(Fx8::splat(0.003_130_8)).select(light * 12.92, x.exp() * 1.055 - 0.055));
}

/// Colours through the whole response, without grain. They have been multiplied
/// by `balance` before.
pub fn tones(colours: &[V3], look: &Look, paper: Paper, balance: V3) -> Vec<V3> {
    let print = Print::new(look, paper);
    let mut line: Vec<V3x8> = colours.chunks(LANES).map(V3x8::load).collect();
    if look.response == Response::Sensor {
        let sensor = Sensor::new(balance);
        line.iter_mut().for_each(|c| *c = sensor.read(*c + print.veil));
    }
    print.expose(&mut line);
    print.show(&mut line);
    let mut out = vec![V3::ZERO; colours.len()];
    out.chunks_mut(LANES).zip(line).for_each(|(to, c)| c.store(to));
    out
}

/// The same for one of them.
pub fn tone(c: V3, look: &Look, paper: Paper, balance: V3) -> V3 {
    tones(&[c], look, paper, balance)[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{color, v3};

    /// By daylight.
    fn tone(c: V3, look: &Look, paper: Paper) -> V3 {
        super::tone(c, look, paper, V3::ONE)
    }

    #[test]
    fn curve_is_monotonic_and_keeps_mid_grey() {
        let look = Look::default();
        let mut last = -1.0;
        for i in 0..200 {
            let y = tone(V3::splat(1e-4 * 1.08f32.powi(i)), &look, Paper::default()).y;
            assert!(y >= last && y <= 1.0, "step {i}: {last} -> {y}");
            last = y;
        }
        let g = tone(V3::splat(0.18), &look, Paper::default()).y;
        assert!((0.44..0.49).contains(&g), "mid grey lands at code {g}");
    }

    /// Many colours are printed together, and each comes out as it does by itself.
    #[test]
    fn a_line_is_printed_like_its_pixels() {
        let colours: Vec<V3> = (0..2 * STRETCH * LANES + 13).map(|i| v3(0.9, 0.5, 0.2) * (0.01 * 1.02f32.powi(i as i32))).collect();
        let paper = Paper { grade: 1.3, middle: -0.5, ends: [0.03, 0.96] };
        for response in [Response::Film, Response::Sensor] {
            for mono in [V3::ZERO, v3(0.3, 0.6, 0.1)] {
                let look = Look { response, mono, contrast: 1.1, saturation: 1.2, ..Look::default() };
                let all = tones(&colours, &look, paper, V3::ONE);
                assert!(all.iter().zip(&colours).all(|(shown, c)| *shown == tone(*c, &look, paper)), "{response:?} {mono:?}");
            }
        }
    }

    /// Without light the print is as black as the look says, and no darker.
    #[test]
    fn black_is_what_the_look_says() {
        assert!(((-DEPTH).exp() - DENSEST).abs() < 1e-5);
        let look = Look { black: v3(0.003, 0.0025, 0.002), ..Look::default() };
        let c = tone(V3::ZERO, &look, Paper::default());
        for (got, want) in c.to_array().into_iter().zip(look.black.to_array()) {
            assert!((got - want * 12.92).abs() < 0.001, "{got} for {want}");
        }
        assert!(tone(V3::splat(0.004), &look, Paper::default()).y > c.y + 0.004);
    }

    /// On a sensor it is light that lifts the black: as much as the look says, whatever the
    /// contrast, and on top of what there is.
    #[test]
    fn a_sensor_has_seen_what_it_shows() {
        for (contrast, grade) in [(1.0, 1.0), (1.2, 1.0), (0.85, 1.3)] {
            let black = v3(0.006, 0.0055, 0.0065);
            let look = Look { response: Response::Sensor, black, paper: V3::ONE, contrast, saturation: 1.0, ..Look::default() };
            let paper = Paper { grade, middle: -1.0, ..Paper::default() };
            let (none, some) = (tone(V3::ZERO, &look, paper), tone(V3::splat(0.004), &look, paper));
            for (got, want) in none.to_array().into_iter().zip(black.to_array()) {
                assert!((got - of_one(encode, want)).abs() < 1.0 / 255.0, "{got} for {want}, {contrast} {grade}");
            }
            assert!(some.y > none.y + 0.004, "{none:?} {some:?}");
        }
    }

    /// The moon burns out to white on every stock, however warm its lights are,
    /// and on an old print to the colour of its paper.
    #[test]
    fn what_is_full_is_clear_film() {
        let warm = Look { lights: v3(1.0, 0.94, 0.8), ..Look::default() };
        let old = Look { paper: v3(0.92, 0.83, 0.67), ..warm.clone() };
        for (look, grade, contrast) in [(&warm, 1.0, 1.0), (&warm, 0.85, 0.86), (&warm, 1.6, 1.2), (&old, 1.0, 0.86)] {
            let look = Look { contrast, ..look.clone() };
            let c = tone(V3::splat(FILM), &look, Paper { grade, ..Paper::default() });
            let paper = look.paper.map(|x| of_one(encode, x));
            assert!((c - paper).to_array().iter().all(|d| d.abs() < 0.5 / 255.0), "{c:?} for {paper:?}, grade {grade}");
        }
    }

    /// A camera shows bright things brighter than film does and is white where
    /// that still has two stops to go. On the way there a warm light loses its
    /// blue last, so that the rim of a sunrise is yellow.
    #[test]
    fn sensors_burn_out_one_colour_after_another() {
        let of = |response: Response| {
            let look = Look { response, black: V3::ZERO, paper: V3::ONE, saturation: 1.0, ..Look::default() };
            move |c: V3, stops: f32| tone(c * (0.18 * stops.exp2()), &look, Paper::default())
        };
        let (film, sensor) = (of(Response::Film), of(Response::Sensor));
        assert!((film(V3::ONE, 0.0).y - sensor(V3::ONE, 0.0).y).abs() < 0.04);
        assert!(sensor(V3::ONE, 2.0).y > film(V3::ONE, 2.0).y + 0.03);
        let (shown, full) = (film(V3::ONE, 3.1).y, sensor(V3::ONE, 3.1).y);
        assert!(shown < 0.97 && full > 0.999, "{shown} {full}");
        let warm = sensor(v3(1.2, 1.0, 0.5), 3.1);
        assert!(warm.x > 0.999 && warm.y > 0.999 && warm.z < 0.95, "{warm:?}");
    }

    /// Whatever its colour, a light that is bright enough burns out to the
    /// clear film, and so it does on a sensor.
    #[test]
    fn bright_colours_run_to_white() {
        for response in [Response::Film, Response::Sensor] {
            let look = Look { response, ..Look::default() };
            for hue in [v3(1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0), v3(1.0, 0.45, 0.05)] {
                let spread = |k: f32| {
                    let c = tone(hue * k, &look, Paper::default());
                    c.max_comp() - c.x.min(c.y).min(c.z)
                };
                assert!(spread(400.0) < 0.12 && spread(400.0) < 0.3 * spread(0.7), "{response:?} {hue:?}: {}", spread(400.0));
            }
        }
    }

    /// On no paper is it grey, nor in a soft picture.
    #[test]
    fn full_photosites_are_white() {
        let look = Look { response: Response::Sensor, contrast: 0.8, black: V3::ZERO, paper: V3::ONE, ..Look::default() };
        for grade in [0.85, 1.0, 1.6] {
            let paper = Paper { grade, middle: -3.0, ..Paper::default() };
            let of = |light: f32| tone(V3::splat(light), &look, paper).y;
            assert!(of(WHITE) > 0.997, "{} on {grade}", of(WHITE));
            // On the way there it only gets brighter.
            assert!((0..60).all(|i| of(0.04 * 1.07f32.powi(i)) < of(0.04 * 1.07f32.powi(i + 1)) + 1e-5), "{grade}");
        }
    }

    /// What a sensor has seen five stops below mid grey is dark, but not gone.
    #[test]
    fn a_sensor_sees_into_the_dark() {
        let look = Look { response: Response::Sensor, black: V3::ZERO, paper: V3::ONE, ..Look::default() };
        let of = |stops: f32| tone(V3::splat(0.18 * stops.exp2()), &look, Paper::default()).y * 255.0;
        let (five, seven, black) = (of(-5.0), of(-7.0), tone(V3::ZERO, &look, Paper::default()).y * 255.0);
        assert!((6.0..10.0).contains(&five) && (1.0..4.0).contains(&seven) && black < 0.5, "{five} {seven} {black}");
    }

    /// More saturation makes a red stronger, but a red that glows is still told
    /// apart from one that is brighter or paler.
    #[test]
    fn strong_colours_keep_their_shades() {
        let look = |saturation: f32| Look { response: Response::Sensor, saturation, black: V3::ZERO, paper: V3::ONE, ..Look::default() };
        let of = |c: V3, s: f32| tone(c, &look(s), Paper::default()) * 255.0;
        let (deep, pale) = (v3(0.30, 0.008, 0.005), v3(0.30, 0.020, 0.012));
        for c in [deep, pale] {
            let (as_is, more) = (of(c, 1.0), of(c, 1.4));
            assert!(more.y < as_is.y && more.y > 0.5 * as_is.y, "{as_is:?} becomes {more:?}");
        }
        assert!(of(pale, 1.4).y > of(deep, 1.4).y + 4.0);
        // Dull colours get all that was asked for.
        let (dull, more) = (of(v3(0.20, 0.17, 0.15), 1.0), of(v3(0.20, 0.17, 0.15), 1.4));
        assert!((more.x - more.z) > 1.3 * (dull.x - dull.z), "{dull:?} becomes {more:?}");
    }

    /// Berries stay red, sand stays pale and walnut brown, whatever paper the
    /// contrast of the picture asks for.
    #[test]
    fn hard_paper_leaves_colours_alone() {
        let print = |c: V3, grade: f32| tone(c, &Look::default(), Paper { grade, ..Paper::default() });
        let red = print(v3(0.72, 0.034, 0.004), 1.4);
        assert!(red.x > 0.7 && red.z < 0.12, "{red:?}");
        for c in [v3(0.24, 0.18, 0.12), v3(0.2, 0.09, 0.025)] {
            let [soft, hard] = [1.0, 1.5].map(|grade| print(c, grade));
            let share = |c: V3| [c.y / c.x, c.z / c.x];
            assert!(share(soft).iter().zip(share(hard)).all(|(a, b)| (a - b).abs() < 0.04), "{soft:?} {hard:?}");
        }
    }

    #[test]
    fn encoding_matches_the_reference() {
        for x in [0.0, 0.002, 0.18, 0.7, 1.0] {
            assert!((of_one(encode, x) - color::linear_to_srgb(x)).abs() < 1e-5);
        }
    }
}
