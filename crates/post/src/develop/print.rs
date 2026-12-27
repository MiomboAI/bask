//! Negative and print: from the light on the film to the light coming back
//! from the finished picture.
//!
//! The curve is the chain measured on Kodak's data sheets, a 5219 negative
//! printed on 2383: density over exposure in stops. A print is made for a
//! dark theatre, so its densities are scaled down for a screen in a lit room.
//! One curve serves all three layers, which keeps grey neutral; the colour
//! of a stock lives in its blacks, its clear film and its tints.

use super::burnt::FULL;
use crate::expose::Paper;
use em_base::{Fx8, V3x8, V3};
use em_scene::Look;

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

/// Share of each layer's exposure that the other layers see too. It bends
/// strong colours towards white as they get brighter, as dyes do.
const LEAK: f32 = 0.13;
/// Share of that leak which the inter-layer effects of the print take back.
const RETURN: f32 = 0.10;

/// Share of the light of clear film from which on the tint of the lights gives
/// way. What is burnt out has lost all of its dyes: it is as white as the film.
const CLEAR: f32 = 0.8;

/// A look, resolved to the numbers the inner loop needs.
pub struct Print {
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
}

impl Print {
    pub fn new(look: &Look, paper: Paper) -> Print {
        let even = |c: V3| c / c.luma().max(1e-6);
        let harder = paper.grade - 1.0;
        let full = (FULL / 0.18).log2();
        let clear = through(Fx8::splat((full + (full - paper.middle) * harder) * look.contrast)).lane(0).recip();
        let dense = DENSEST * clear;
        Print {
            harder: Fx8::splat(harder),
            middle: Fx8::splat(paper.middle),
            contrast: Fx8::splat(look.contrast),
            saturation: Fx8::splat(look.saturation),
            clear: Fx8::splat(clear),
            shadows: V3x8::splat(even(look.shadows)),
            lights: V3x8::splat(even(look.lights)),
            black: V3x8::splat(look.black - (look.paper - look.black) * (dense / (1.0 - dense))),
            span: V3x8::splat((look.paper - look.black) / (1.0 - dense)),
            floor: Fx8::splat(paper.ends[0]),
            stretch: Fx8::splat(1.0 / (paper.ends[1] - paper.ends[0])),
            mono: (look.mono.max_comp() > 0.0)
                .then(|| V3x8::splat(look.mono / (look.mono.x + look.mono.y + look.mono.z))),
        }
    }

    /// Exposure of the three layers in stops from mid grey. The paper moves
    /// light and dark apart but all layers alike: were each one left to itself,
    /// a hard paper would turn brown wood orange.
    #[inline(always)]
    pub fn expose(&self, light: V3x8) -> V3x8 {
        let stops = |x: Fx8| (x * (1.0 / 0.18)).max(Fx8::splat(1e-6)).ln() * std::f32::consts::LOG2_E;
        let moved = (stops(light.luma()) - self.middle) * self.harder;
        let light = match self.mono {
            Some(m) => V3x8::gray(light.dot(m)),
            None => {
                let shared = (light.x + light.y + light.z) * (LEAK / 3.0);
                light * (1.0 - LEAK) + V3x8::gray(shared)
            }
        };
        V3x8::new(stops(light.x), stops(light.y), stops(light.z)) + V3x8::gray(moved)
    }

    /// The picture made from an exposure, as sRGB code values in [0, 1].
    #[inline(always)]
    pub fn show(&self, stops: V3x8) -> V3x8 {
        let light = |s: Fx8| through(s * self.contrast) * self.clear;
        let c = V3x8::new(light(stops.x), light(stops.y), light(stops.z));
        let shared = (c.x + c.y + c.z) * (RETURN / 3.0);
        let c = (c - V3x8::gray(shared)) * (1.0 / (1.0 - RETURN));
        let l = c.luma().saturate();
        let c = V3x8::gray(l) + (c - V3x8::gray(l)) * self.saturation;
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

/// Linear display light to sRGB code value, limited to what a screen shows.
#[inline(always)]
fn encode(x: Fx8) -> Fx8 {
    let x = x.saturate();
    let curve = x.powf(Fx8::splat(1.0 / 2.4)) * 1.055 - 0.055;
    x.le(Fx8::splat(0.003_130_8)).select(x * 12.92, curve)
}

/// One colour through the whole response, without grain.
pub fn tone(c: V3, look: &Look, paper: Paper) -> V3 {
    let p = Print::new(look, paper);
    p.show(p.expose(V3x8::splat(c))).lane(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{color, v3};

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

    /// The moon burns out to white on every stock, however warm its lights are,
    /// and on an old print to the colour of its paper.
    #[test]
    fn what_is_full_is_clear_film() {
        let warm = Look { lights: v3(1.0, 0.94, 0.8), ..Look::default() };
        let old = Look { paper: v3(0.92, 0.83, 0.67), ..warm.clone() };
        for (look, grade, contrast) in [(&warm, 1.0, 1.0), (&warm, 0.85, 0.86), (&warm, 1.6, 1.2), (&old, 1.0, 0.86)] {
            let look = Look { contrast, ..look.clone() };
            let c = tone(V3::splat(FULL), &look, Paper { grade, ..Paper::default() });
            let paper = look.paper.map(|x| encode(Fx8::splat(x)).lane(0));
            assert!((c - paper).to_array().iter().all(|d| d.abs() < 0.5 / 255.0), "{c:?} for {paper:?}, grade {grade}");
        }
    }

    /// Whatever its colour, a light that is bright enough burns out to the
    /// clear film.
    #[test]
    fn bright_colours_run_to_white() {
        let look = Look::default();
        for hue in [v3(1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0), v3(1.0, 0.45, 0.05)] {
            let spread = |k: f32| {
                let c = tone(hue * k, &look, Paper::default());
                c.max_comp() - c.x.min(c.y).min(c.z)
            };
            assert!(spread(400.0) < 0.12 && spread(400.0) < 0.3 * spread(0.7), "{hue:?}: {}", spread(400.0));
        }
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
