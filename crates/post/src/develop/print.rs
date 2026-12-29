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
use super::sensor::{Sensor, FULL};
use crate::expose::Paper;
use em_base::{Fx8, V3x8, V3};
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

/// A look, resolved to the numbers the inner loop needs.
pub struct Print {
    response: Response,
    /// Stops of light and dark that the paper adds for every stop away from
    /// its middle.
    harder: Fx8,
    middle: Fx8,
    /// Stops on the negative to stops on the print.
    contrast: Fx8,
    saturation: Fx8,
    /// One over the light through the print where the negative is full.
    clear: Fx8,
    shadows: V3x8,
    lights: V3x8,
    black: V3x8,
    /// Clear film minus black.
    span: V3x8,
    /// Code value that is made black, and what makes the other end white.
    floor: Fx8,
    stretch: Fx8,
    mono: Option<V3x8>,
    /// Light that lay on a sensor everywhere, haze or glare: what its black is made of.
    pub veil: V3,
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
                let clear = through(Fx8::splat((full + (full - paper.middle) * harder) * look.contrast)).lane(0).recip();
                (clear, DENSEST * clear)
            }
            Response::Sensor => (1.0, 0.0),
        };
        Print {
            response: look.response,
            harder: Fx8::splat(harder),
            middle: Fx8::splat(paper.middle),
            contrast: Fx8::splat(look.contrast),
            saturation: Fx8::splat(look.saturation),
            clear: Fx8::splat(clear),
            shadows: V3x8::splat(even(look.shadows)),
            lights: V3x8::splat(even(look.lights)),
            black: V3x8::splat(black - (look.paper - black) * (dense / (1.0 - dense))),
            span: V3x8::splat((look.paper - black) / (1.0 - dense)),
            floor: Fx8::splat(paper.ends[0]),
            stretch: Fx8::splat(1.0 / (paper.ends[1] - paper.ends[0])),
            mono: (look.mono.max_comp() > 0.0)
                .then(|| V3x8::splat(look.mono / (look.mono.x + look.mono.y + look.mono.z))),
            veil,
        }
    }

    /// Exposure of the three layers in stops from mid grey. The paper moves
    /// light and dark apart but all layers alike: were each one left to itself,
    /// a hard paper would turn brown wood orange.
    #[inline(always)]
    pub fn expose(&self, light: V3x8) -> V3x8 {
        let stops = |x: Fx8| (x * (1.0 / 0.18)).max(Fx8::splat(1e-6)).ln() * std::f32::consts::LOG2_E;
        let bright = stops(light.luma());
        let moved = (bright - self.middle) * self.harder;
        let light = match self.mono {
            Some(m) => V3x8::gray(light.dot(m)),
            // Its colours have been told apart already.
            None if self.response == Response::Sensor => light,
            None => {
                let shared = (light.x + light.y + light.z) * (LEAK / 3.0);
                light * (1.0 - LEAK) + V3x8::gray(shared)
            }
        };
        let c = V3x8::new(stops(light.x), stops(light.y), stops(light.z));
        match self.response {
            Response::Film => c + V3x8::gray(moved),
            // What has filled up the photosites is white, however soft the rest. That begins a
            // little below mid grey, or on hard paper something bright could end up darker than
            // what is less bright.
            Response::Sensor => {
                let left = Fx8::one() - bright.smoothstep(Fx8::splat(-0.6), Fx8::splat((FULL / 0.18).log2()));
                c + (c * (self.contrast - 1.0) + V3x8::gray(moved)) * left
            }
        }
    }

    /// The picture made from an exposure, as sRGB code values in [0, 1].
    #[inline(always)]
    pub fn show(&self, stops: V3x8) -> V3x8 {
        let c = match self.response {
            // With the grain in it.
            Response::Film => film(stops * self.contrast, self.clear),
            Response::Sensor => camera(stops),
        };
        let l = c.luma().saturate();
        // More colour than there is cannot be had: at most half of the weakest
        // of the three is given up for it, or strong reds would all end in the
        // same one, that of a screen.
        let weakest = c.x.min(c.y).min(c.z).max(Fx8::zero());
        let most = weakest * WEAKEST / (l - weakest).max(Fx8::splat(1e-6)) + 1.0;
        let c = V3x8::gray(l) + (c - V3x8::gray(l)) * self.saturation.min(most);
        // Tints cross over around mid grey, which stays put.
        let gone = ((l - CLEAR) * (1.0 / (1.0 - CLEAR))).saturate();
        let c = c * V3x8::mix(V3x8::mix(self.shadows, self.lights, l.sqrt()), V3x8::gray(Fx8::one()), gone);
        let c = self.black + self.span * c;
        let code = |x: Fx8| ((encode(x) - self.floor) * self.stretch).saturate();
        V3x8::new(code(c.x), code(c.y), code(c.z))
    }
}

/// Light that comes through the print after so many stops from mid grey.
#[inline(always)]
fn through(stops: Fx8) -> Fx8 {
    let z = ((stops - BEND) * STEEP).exp() + 1.0;
    (z.powf(Fx8::splat(-SKEW)) * -DEPTH).exp()
}

/// The three layers of a print together, `clear` being what makes its clear film
/// white.
#[inline(always)]
fn film(stops: V3x8, clear: Fx8) -> V3x8 {
    let c = V3x8::new(through(stops.x), through(stops.y), through(stops.z)) * clear;
    let shared = (c.x + c.y + c.z) * (RETURN / 3.0);
    (c - V3x8::gray(shared)) * (1.0 / (1.0 - RETURN))
}

/// Light of the picture that a camera makes itself. More than 1 is white.
#[inline(always)]
fn camera(stops: V3x8) -> V3x8 {
    let shown = |s: Fx8| {
        let code = ((s * -RISES).exp() * STARTS + 1.0).powf(Fx8::splat(-LEANS)) * RUNS_TO;
        let light = ((code + 0.055) * (1.0 / 1.055)).powf(Fx8::splat(2.4));
        code.le(Fx8::splat(0.040_45)).select(code * (1.0 / 12.92), light)
    };
    V3x8::new(shown(stops.x), shown(stops.y), shown(stops.z))
}

/// The way back through `camera`: stops from mid grey of what is shown as so much light.
fn seen(x: f32) -> f32 {
    let code = encode(Fx8::splat(x)).lane(0).max(1e-4);
    -(((code / RUNS_TO).powf(-1.0 / LEANS) - 1.0) / STARTS).ln() / RISES
}

/// Linear display light to sRGB code value, limited to what a screen shows.
#[inline(always)]
fn encode(x: Fx8) -> Fx8 {
    let x = x.saturate();
    let curve = x.powf(Fx8::splat(1.0 / 2.4)) * 1.055 - 0.055;
    x.le(Fx8::splat(0.003_130_8)).select(x * 12.92, curve)
}

/// One colour through the whole response, without grain. It has been multiplied
/// by `balance` before.
pub fn tone(c: V3, look: &Look, paper: Paper, balance: V3) -> V3 {
    let p = Print::new(look, paper);
    let c = if look.response == Response::Sensor { Sensor::new(balance).read(c + p.veil) } else { c };
    p.show(p.expose(V3x8::splat(c))).lane(0)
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
                assert!((got - encode(Fx8::splat(want)).lane(0)).abs() < 1.0 / 255.0, "{got} for {want}, {contrast} {grade}");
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
            let paper = look.paper.map(|x| encode(Fx8::splat(x)).lane(0));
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
            assert!(of(FULL) > 0.997, "{} on {grade}", of(FULL));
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
            assert!((encode(Fx8::splat(x)).lane(0) - color::linear_to_srgb(x)).abs() < 1e-5);
        }
    }
}
