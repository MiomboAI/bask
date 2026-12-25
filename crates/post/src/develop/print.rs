//! Negative and print: from the light on the film to the light coming back
//! from the finished picture.
//!
//! The curve is the chain measured on Kodak's data sheets, a 5219 negative
//! printed on 2383: density over exposure in stops. A print is made for a
//! dark theatre, so its densities are scaled down for a screen in a lit room.
//! One curve serves all three layers, which keeps grey neutral; the colour
//! of a stock lives in its blacks, its clear film and its tints.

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

/// Share of each layer's exposure that the other layers see too. It bends
/// strong colours towards white as they get brighter, as dyes do.
const LEAK: f32 = 0.13;
/// Share of that leak which the inter-layer effects of the print take back.
const RETURN: f32 = 0.10;

/// How much of the colour that a harder paper adds is taken back, as a power
/// of its grade, and which share of that pure colours are spared: berries
/// and petals are photographed with one layer all but black.
const CALM: f32 = 0.7;
const SPARED: f32 = 0.6;

/// A look, resolved to the numbers the inner loop needs.
pub struct Print {
    /// Stops on the negative to stops on the paper: slope and offset.
    contrast: Fx8,
    offset: Fx8,
    saturation: Fx8,
    calm: Fx8,
    shadows: V3x8,
    lights: V3x8,
    black: V3x8,
    /// Clear film minus black.
    span: V3x8,
    mono: Option<V3x8>,
}

impl Print {
    pub fn new(look: &Look, paper: Paper) -> Print {
        let even = |c: V3| c / c.luma().max(1e-6);
        Print {
            contrast: Fx8::splat(look.contrast * paper.grade),
            offset: Fx8::splat(look.contrast * paper.middle * (1.0 - paper.grade)),
            // Hard paper also drives the three layers apart.
            saturation: Fx8::splat(look.saturation),
            calm: Fx8::splat(paper.grade.powf(-CALM)),
            shadows: V3x8::splat(even(look.shadows)),
            lights: V3x8::splat(even(look.lights)),
            black: V3x8::splat(look.black),
            span: V3x8::splat(look.paper - look.black),
            mono: (look.mono.max_comp() > 0.0)
                .then(|| V3x8::splat(look.mono / (look.mono.x + look.mono.y + look.mono.z))),
        }
    }

    /// Exposure of the three layers in stops from mid grey.
    #[inline(always)]
    pub fn expose(&self, light: V3x8) -> V3x8 {
        let light = match self.mono {
            Some(m) => V3x8::gray(light.dot(m)),
            None => {
                let shared = (light.x + light.y + light.z) * (LEAK / 3.0);
                light * (1.0 - LEAK) + V3x8::gray(shared)
            }
        };
        let stops = |x: Fx8| (x * (1.0 / 0.18)).max(Fx8::splat(1e-6)).ln() * std::f32::consts::LOG2_E;
        V3x8::new(stops(light.x), stops(light.y), stops(light.z))
    }

    /// The picture made from an exposure, as sRGB code values in [0, 1].
    #[inline(always)]
    pub fn show(&self, stops: V3x8) -> V3x8 {
        let through = |s: Fx8| {
            let z = ((s * self.contrast + self.offset - BEND) * STEEP).exp() + 1.0;
            (z.powf(Fx8::splat(-SKEW)) * -DEPTH).exp()
        };
        let c = V3x8::new(through(stops.x), through(stops.y), through(stops.z));
        let shared = (c.x + c.y + c.z) * (RETURN / 3.0);
        let c = (c - V3x8::gray(shared)) * (1.0 / (1.0 - RETURN));
        let l = c.luma().saturate();
        let (most, least) = (c.x.max(c.y).max(c.z), c.x.min(c.y).min(c.z));
        let pure = ((most - least) / most.max(Fx8::splat(1e-4))).saturate();
        let keep = self.calm + (Fx8::one() - self.calm) * pure * pure * SPARED;
        let c = V3x8::gray(l) + (c - V3x8::gray(l)) * (self.saturation * keep);
        // Tints cross over around mid grey, which stays put.
        let c = c * V3x8::mix(self.shadows, self.lights, l.sqrt());
        let c = self.black + self.span * c;
        V3x8::new(encode(c.x), encode(c.y), encode(c.z))
    }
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

    #[test]
    fn hard_paper_calms_soft_colours_and_leaves_pure_ones_pure() {
        let hard = Paper { grade: 1.4, middle: 0.0 };
        let red = tone(v3(0.72, 0.034, 0.004), &Look::default(), hard);
        assert!(red.x > 0.7 && red.z < 0.12, "{red:?}");
        let share = |c: V3| (c.x - c.z) / c.x;
        let sand = |paper| share(tone(v3(0.24, 0.18, 0.12), &Look::default(), paper));
        assert!(sand(hard) < 1.2 * sand(Paper::default()), "{} {}", sand(hard), sand(Paper::default()));
    }

    #[test]
    fn encoding_matches_the_reference() {
        for x in [0.0, 0.002, 0.18, 0.7, 1.0] {
            assert!((encode(Fx8::splat(x)).lane(0) - color::linear_to_srgb(x)).abs() < 1e-5);
        }
    }
}
