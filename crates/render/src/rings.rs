//! Rings in the disc that a lens makes of something small out of focus.
//!
//! Light is bent at the edge of the iris, so a disc is not even: it has a bright
//! rim and rings inside that, a little wider in red than in blue. Tiny discs,
//! those of dew on the next blade of grass, may be little else than a ring or
//! have a dot in the middle, tinted pink or green.
//!
//! How they look depends on one number only (Fresnel's): how many half waves
//! the way from the edge of the iris to the middle of the disc is longer than
//! that from its own middle. That is the radius of the disc over twice the
//! wavelength and the stop.

use em_base::{v3, Fx8, V3x8, V3};
use std::array::from_fn;
use std::f32::consts::PI;
use std::sync::LazyLock;

/// Wavelengths that make up red, green and blue, in millimetres, and the one in
/// the middle.
const BANDS: [[f32; 2]; 3] = [[5.8e-4, 6.5e-4], [5.0e-4, 5.8e-4], [4.3e-4, 5.0e-4]];
const MIDDLE: f32 = 5.4e-4;
/// Waves of a band, and by how much an iris of blades is wider here than there,
/// as a share of Fresnel's number.
const WAVES: usize = 12;
const UNROUND: f32 = 0.07;

/// Light that an edge throws beyond itself, as if what is beside it were so much
/// narrower, in the units of Fresnel's integrals. A disc is to have all its light.
const BEYOND: f32 = 0.195;

/// The wavelength that `number` is for.
pub const fn band_mean() -> f32 {
    MIDDLE
}

/// Fresnel's number for the middle of a disc `per_stop` millimetres over the
/// stop in radius.
pub fn number(per_stop: f32) -> f32 {
    per_stop / (2.0 * MIDDLE)
}

/// Those of one disc.
pub struct Rings {
    per_stop: f32,
    soft: f32,
}

/// Less than this of them is nothing.
const FAINT: f32 = 1e-6;

impl Rings {
    /// Its radius is `per_stop` millimetres over the stop. If the thing itself is not
    /// so small, its rings fade: `soft` is the radius of its image, in units of that of
    /// the disc.
    pub fn new(per_stop: f32, soft: f32) -> Rings {
        Rings { per_stop, soft }
    }

    /// How bright it is so far `inside` the disc from its edge, in units of its radius.
    pub fn at(&self, inside: Fx8) -> V3x8 {
        let number = number(self.per_stop);
        let unit = (2.0 * number).sqrt();
        let own = (inside * unit + 1.0) * (PI * self.soft * unit);
        let left = (own * own * -0.125).exp();
        if !left.gt(Fx8::splat(FAINT)).any() {
            return V3x8::one();
        }
        let inside = inside.to_array();
        let bright = V3x8::from_lanes(|l| match number < ROUND.1 {
            true => ROUNDS.at(1.0 - inside[l], number),
            false => EDGE.at(inside[l] * self.per_stop.sqrt()) / (1.0 - 2.0 * BEYOND / unit),
        });
        V3x8::one() + (bright - V3x8::one()) * left
    }
}

/// Large discs: beside every place on the rim, it looks like beside the edge of
/// a shadow. By the distance from it as a share of the radius, times the root of
/// that over the stop: with the root of a wavelength for a unit, Fresnel's
/// integrals take it.
struct Edge(Vec<V3>);

impl Edge {
    const STEPS: usize = 1024;
    const WIDE: f32 = 0.5;

    fn new() -> Edge {
        // In steps so small that sums will do.
        const STEP: f64 = 1e-3;
        let farthest = (Edge::WIDE / BANDS[2][0].sqrt()) as f64;
        let (mut c, mut s) = (0.5, 0.5);
        let bright: Vec<f32> = (0..=(farthest / STEP) as usize + 1)
            .map(|i| {
                let here = 0.5 * (c * c + s * s);
                let v = (i as f64 + 0.5) * STEP;
                let (sin, cos) = (std::f64::consts::FRAC_PI_2 * v * v).sin_cos();
                (c, s) = (c + cos * STEP, s + sin * STEP);
                here as f32
            })
            .collect();
        let row = |i: usize| over_bands(|wave| bright[(Edge::WIDE * i as f32 / Edge::STEPS as f32 / wave.sqrt() / STEP as f32) as usize]);
        Edge((0..=Edge::STEPS).map(row).collect())
    }

    fn at(&self, x: f32) -> V3 {
        let at = x * (Edge::STEPS as f32 / Edge::WIDE);
        if at >= Edge::STEPS as f32 {
            return V3::ONE;
        }
        let (i, f) = (at as usize, at.fract());
        self.0[i] * (1.0 - f) + self.0[i + 1] * f
    }
}

static EDGE: LazyLock<Edge> = LazyLock::new(Edge::new);

/// Small discs of a round iris, by Fresnel's number for the middle of the
/// spectrum, between these two.
const ROUND: (f32, f32) = (1.0, 10.0);

/// Rows from the middle of a disc to its edge.
struct Rounds(Vec<[V3; Rounds::ACROSS + 1]>);

impl Rounds {
    const ACROSS: usize = 48;
    /// Rows for every doubling of the number.
    const FINE: f32 = 10.0;
    /// Steps of the number for a single wave.
    const NUMBER: f32 = 0.125;

    fn new() -> Rounds {
        let most = ROUND.1 * MIDDLE / BANDS[2][0] * (1.0 + UNROUND);
        let waves: Vec<_> = (0..=(most / Rounds::NUMBER) as usize + 1).map(|i| single(i as f32 * Rounds::NUMBER)).collect();
        let row = |k: usize| {
            let number = ROUND.0 * 2f32.powf(k as f32 / Rounds::FINE);
            let mut row: [V3; Rounds::ACROSS + 1] = from_fn(|x| {
                over_bands(|wave| {
                    let turn = |by: f32| {
                        let at = (number * MIDDLE / wave * (1.0 + by * UNROUND) / Rounds::NUMBER).min(waves.len() as f32 - 1.001);
                        let (i, f) = (at as usize, at.fract());
                        waves[i][x] * (1.0 - f) + waves[i + 1][x] * f
                    };
                    (turn(-0.8) + turn(0.0) + turn(0.8)) / 3.0
                })
            });
            // What is thrown beyond the edge stays inside here too.
            let (mut sum, mut area) = (V3::ZERO, 0.0);
            for (x, c) in row.iter().enumerate() {
                sum += *c * x as f32;
                area += x as f32;
            }
            row.iter_mut().for_each(|c| *c = *c / (sum / area));
            row
        };
        Rounds((0..=((ROUND.1 / ROUND.0).log2() * Rounds::FINE) as usize + 1).map(row).collect())
    }

    fn at(&self, from_middle: f32, number: f32) -> V3 {
        let (y, x) = ((number / ROUND.0).max(1.0).log2() * Rounds::FINE, from_middle.clamp(0.0, 0.9999) * Rounds::ACROSS as f32);
        let (j, i) = ((y as usize).min(self.0.len() - 2), x as usize);
        let line = |j: usize| self.0[j][i] * (1.0 - x.fract()) + self.0[j][i + 1] * x.fract();
        line(j) * (1.0 - y.fract()) + line(j + 1) * y.fract()
    }
}

static ROUNDS: LazyLock<Rounds> = LazyLock::new(Rounds::new);

/// Mean over the waves of each band.
pub fn over_bands(of: impl Fn(f32) -> f32) -> V3 {
    let [r, g, b] = BANDS.map(|[short, long]| {
        let wave = |k: usize| short + (long - short) * (k as f32 + 0.5) / WAVES as f32;
        (0..WAVES).map(|k| of(wave(k))).sum::<f32>() / WAVES as f32
    });
    v3(r, g, b)
}

/// From the middle of a disc to its edge for a single wave: the waves from all
/// rings of the iris together.
fn single(number: f32) -> [f32; Rounds::ACROSS + 1] {
    let steps = 24 + (14.0 * number) as usize;
    let turns: Vec<(f32, f32, f32)> = (0..steps)
        .map(|k| {
            let s = (k as f32 + 0.5) / steps as f32;
            let (sin, cos) = (PI * number * s * s).sin_cos();
            (s, sin * s, cos * s)
        })
        .collect();
    from_fn(|x| {
        let reach = 2.0 * PI * number * x as f32 / Rounds::ACROSS as f32;
        let (a, b) = turns.iter().fold((0.0, 0.0), |(a, b), (s, sin, cos)| {
            let j = bessel(reach * s);
            (a + j * cos, b + j * sin)
        });
        (a * a + b * b) * (2.0 * PI * number / steps as f32).powi(2)
    })
}

/// Bessel's function of order 0 (Abramowitz and Stegun, 9.4.1 and 9.4.3).
fn bessel(x: f32) -> f32 {
    let sum = |t: f32, c: &[f32]| c.iter().rev().fold(0.0, |s, c| s * t + c);
    if x < 3.0 {
        return sum((x / 3.0).powi(2), &[1.0, -2.2499997, 1.2656208, -0.3163866, 0.0444479, -0.0039444, 0.0002100]);
    }
    let t = 3.0 / x;
    let size = sum(t, &[0.79788456, -0.00000077, -0.00552740, -0.00009512, 0.00137237, -0.00025346, 0.00002]);
    let turn = sum(t, &[-0.78539816, -0.04166397, -0.00003954, 0.00262573, -0.00054125, -0.00029333, 0.00013558]);
    size * (x + turn).cos() / x.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(inside: f32, per_stop: f32) -> V3 {
        Rings::new(per_stop, 0.0).at(Fx8::splat(inside)).lane(0)
    }

    /// Beside the edge of a shadow it is a quarter as bright as far away from
    /// it, then a third brighter, and then all colours are as bright as they
    /// should be.
    #[test]
    fn large_discs_have_the_rim_of_a_shadow() {
        let all: Vec<V3> = (0..=5000).map(|i| EDGE.at(i as f32 * 1e-4)).collect();
        assert!((all[0] - V3::splat(0.25)).len() < 1e-3, "{:?}", all[0]);
        let peak = |c: fn(&V3) -> f32| all.iter().map(c).enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        for (c, wave) in [(peak(|v| v.x), 6.15e-4f32), (peak(|v| v.y), 5.4e-4), (peak(|v| v.z), 4.65e-4)] {
            assert!((c.1 - 1.37).abs() < 0.01, "{c:?}");
            assert!((c.0 as f32 * 1e-4 / wave.sqrt() - 1.217).abs() < 0.02, "{c:?}");
        }
        assert!((all[4800] - V3::ONE).len() < 0.03, "{:?}", all[4800]);
    }

    /// In the middle of a disc the waves from the rim and those from the middle
    /// of the iris add up or cancel each other.
    #[test]
    fn small_discs_have_a_bright_or_a_dark_middle() {
        for number in [1.0f32, 1.5, 2.0, 3.0, 4.0, 6.5] {
            let want = 4.0 * (0.5 * PI * number).sin().powi(2);
            let got = single(number)[0];
            assert!((got - want).abs() < 0.05, "{number}: {got} for {want}");
        }
    }

    /// Every disc has all its light, large or small, and there is no jump where
    /// one way to work it out takes over from the other.
    #[test]
    fn discs_have_all_their_light() {
        for number in [1.0f32, 1.7, 3.0, 6.0, 9.9, 10.1, 30.0, 100.0] {
            let per_stop = number * 2.0 * MIDDLE;
            let (mut sum, mut area) = (V3::ZERO, 0.0);
            for i in 0..400 {
                let r = (i as f32 + 0.5) / 400.0;
                sum += at(1.0 - r, per_stop) * r;
                area += r;
            }
            let mean = sum / area;
            assert!((mean - V3::ONE).len() < 0.06, "{number}: {mean:?}");
        }
        let near = |number: f32, inside: f32| at(inside, number * 2.0 * MIDDLE);
        for inside in [0.05, 0.2, 0.3, 0.5] {
            let (small, large) = (near(9.99, inside), near(10.01, inside));
            assert!((small - large).len() < 0.25, "{inside}: {small:?} and {large:?}");
        }
    }
}
