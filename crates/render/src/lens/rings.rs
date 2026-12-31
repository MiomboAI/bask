//! Rings in the disc that a lens makes of something small out of focus.
//!
//! Light is bent at the edge of the iris, so a disc is not even: it has a bright
//! rim and rings inside that, a little wider in red than in blue, and a trace of
//! light outside. Tiny discs, those of dew on the next blade of grass, may be little
//! else than a ring or have a dot in the middle, tinted pink or green.
//!
//! How they look depends on one number only (Fresnel's): how many half waves
//! the way from the edge of the iris to the middle of the disc is longer than
//! that from its own middle. That is the radius of the disc over twice the
//! wavelength and the stop. What shines is not so small itself: every point of it
//! has such a disc of its own, a little aside, and all of them together are what the
//! film gets. Its rings are those of a point blurred by its own image.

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

/// The wavelength that `number` is for.
pub const fn band_mean() -> f32 {
    MIDDLE
}

/// Fresnel's number for the middle of a disc `per_stop` millimetres over the
/// stop in radius.
pub fn number(per_stop: f32) -> f32 {
    per_stop / (2.0 * MIDDLE)
}

/// Small discs of a round iris have patterns of their own between these numbers.
/// Beside the rim of a larger one it looks like beside the edge of a shadow.
const ROUND: (f32, f32) = (1.0, 10.0);

/// So many units of Fresnel's integrals make up the radius of a disc.
pub fn unit(number: f32) -> f32 {
    (2.0 * number).sqrt()
}

/// How far beyond the rim of a disc its light goes on, as a share of its radius.
pub fn beyond(per_stop: f32) -> f32 {
    (OUTSIDE / unit(number(per_stop).max(ROUND.0))).min(1.0)
}

/// Rings fade from here on, by the image of what makes the disc as a share of it, and
/// are gone when both are of one size.
const FADING: f32 = 0.6;

/// Those of one disc: how much brighter every place is than if light went straight,
/// by the distance from the rim inwards, from `-from` on in even steps.
pub struct Rings {
    more: Vec<V3>,
    from: f32,
    per: f32,
    /// Makes up for the light that goes too far aside to be followed.
    whole: V3,
}

impl Rings {
    /// Its radius is `per_stop` millimetres over the stop, and `soft` that of the image
    /// of what makes it, as a share of that.
    pub fn new(per_stop: f32, soft: f32) -> Rings {
        let left = ((1.0 - soft) / (1.0 - FADING)).clamp(0.0, 1.0);
        let (number, beyond) = (number(per_stop).max(ROUND.0), beyond(per_stop));
        let unit = unit(number);
        let (mut more, from, per) = match number < ROUND.1 {
            _ if left == 0.0 => (vec![], 0.0, 1.0),
            true => (ROUNDS.blurred(number, soft, beyond), 1.0, Rounds::ACROSS as f32),
            false => (EDGE.blurred(soft * unit), OUTSIDE / unit, unit / Edge::STEP),
        };
        more.iter_mut().for_each(|m| *m *= left);
        // Every step towards the rim has more room than the one before it.
        let room = |i: usize| (1.0 + from - i as f32 / per).max(0.0) * 2.0 / per;
        let sum = more.iter().enumerate().fold(V3::ZERO, |sum, (i, m)| sum + *m * room(i));
        Rings { more, from, per, whole: (V3::ONE + sum).map(|s| 1.0 / s) }
    }

    /// At places so far `inside`, for each colour, that get the share `open` of its light
    /// if that goes straight.
    #[inline(always)]
    pub fn at(&self, inside: V3x8, open: V3x8) -> V3x8 {
        if self.more.is_empty() {
            return open;
        }
        let of = |c: Fx8, of: fn(&V3) -> f32| {
            let x = ((c + self.from) * self.per).max(Fx8::zero()).min(Fx8::splat(self.more.len() as f32 - 1.001)).to_array();
            Fx8::from_array(from_fn(|l| {
                let (i, on) = (x[l] as usize, x[l].fract());
                of(&self.more[i]) * (1.0 - on) + of(&self.more[i + 1]) * on
            }))
        };
        let more = V3x8::new(of(inside.x, |v| v.x), of(inside.y, |v| v.y), of(inside.z, |v| v.z));
        (open + more).max(V3x8::zero()) * V3x8::splat(self.whole)
    }
}

/// How far outside of the shadow's edge light is followed, and how far inside its
/// rings, in units of Fresnel's integrals.
const OUTSIDE: f32 = 2.0;
const INSIDE: f32 = 16.0;

/// Large discs: what the edge of a shadow has more of than one of straight light, by
/// the radius of the image that blurs both.
struct Edge(Vec<Vec<V3>>);

impl Edge {
    const STEP: f32 = 0.1;
    /// Such radii, each this much larger than the one before it but for the first,
    /// which is none. An image larger than the last leaves no rings.
    const FIRST: f32 = 0.1;
    const WIDER: f32 = 1.35;
    const RADII: usize = 14;

    fn radius(k: usize) -> f32 {
        if k == 0 { 0.0 } else { Edge::FIRST * em_base::power(Edge::WIDER, k as i32 - 1) }
    }

    fn new() -> Edge {
        // Fresnel's integrals in steps so small that sums will do, from the edge
        // outwards and inwards.
        const FINE: f32 = 2e-3;
        let widest = Edge::radius(Edge::RADII - 1);
        let most = ((INSIDE + widest) * 1.2 / FINE) as usize;
        let (mut c, mut s) = (0.0f64, 0.0f64);
        let whole: Vec<(f64, f64)> = (0..=most)
            .map(|i| {
                let here = (c, s);
                let v = (i as f64 + 0.5) * FINE as f64;
                let (sin, cos) = (std::f64::consts::FRAC_PI_2 * v * v).sin_cos();
                (c, s) = (c + cos * FINE as f64, s + sin * FINE as f64);
                here
            })
            .collect();
        let bright = |v: f32| {
            let (c, s) = whole[((v.abs() / FINE) as usize).min(most)];
            let side = if v < 0.0 { -1.0 } else { 1.0 };
            (0.5 * ((0.5 + side * c).powi(2) + (0.5 + side * s).powi(2))) as f32
        };
        let row = |k: usize| {
            let radius = Edge::radius(k);
            let count = ((OUTSIDE + INSIDE) / Edge::STEP) as usize;
            let one = |i: usize| {
                let v = i as f32 * Edge::STEP - OUTSIDE;
                let more = over_bands(|wave| {
                    let finer = (MIDDLE / wave).sqrt();
                    let near = |v: f32| bright(v * finer) - if v > 0.0 { 1.0 } else if v < 0.0 { 0.0 } else { 0.5 };
                    if radius == 0.0 { near(v) } else { across(|x| near(v + x * radius)) }
                });
                // Nothing ends with a jolt.
                let ends = ((INSIDE - v) / 4.0).min((v + OUTSIDE) / 0.7).clamp(0.0, 1.0);
                more * ends
            };
            (0..=count).map(one).collect()
        };
        Edge((0..Edge::RADII).map(row).collect())
    }

    /// With an image of this radius.
    fn blurred(&self, radius: f32) -> Vec<V3> {
        let k = if radius < Edge::FIRST { radius / Edge::FIRST } else { 1.0 + (radius / Edge::FIRST).ln() / Edge::WIDER.ln() };
        let (j, on) = (k as usize, k.fract());
        if j + 1 >= self.0.len() {
            return vec![];
        }
        self.0[j].iter().zip(&self.0[j + 1]).map(|(a, b)| *a * (1.0 - on) + *b * on).collect()
    }
}

static EDGE: LazyLock<Edge> = LazyLock::new(Edge::new);

/// Mean of something along a line over a disc of radius 1 around 0.
fn across(of: impl Fn(f32) -> f32) -> f32 {
    const N: usize = 24;
    (0..N).map(|i| (PI * (i as f32 + 0.5) / N as f32).cos()).map(|x| of(x) * (1.0 - x * x)).sum::<f32>() * 2.0 / N as f32
}

/// Small discs of a round iris, by Fresnel's number for the middle of the spectrum:
/// rows from their middle to twice their radius.
struct Rounds(Vec<[V3; 2 * Rounds::ACROSS + 1]>);

impl Rounds {
    /// Steps to the rim.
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
            from_fn(|x| {
                over_bands(|wave| {
                    let turn = |by: f32| {
                        let at = (number * MIDDLE / wave * (1.0 + by * UNROUND) / Rounds::NUMBER).min(waves.len() as f32 - 1.001);
                        let (i, f) = (at as usize, at.fract());
                        waves[i][x] * (1.0 - f) + waves[i + 1][x] * f
                    };
                    (turn(-1.0) + turn(0.0) + turn(1.0)) / 3.0
                })
            })
        };
        Rounds((0..=((ROUND.1 / ROUND.0).log2() * Rounds::FINE).ceil() as usize).map(row).collect())
    }

    /// What there is more of than in an even disc, from the far side of the rim to the
    /// middle, both blurred by an image of the radius `soft`. Nothing goes farther than
    /// `beyond` the rim.
    fn blurred(&self, number: f32, soft: f32, beyond: f32) -> Vec<V3> {
        let y = (number / ROUND.0).log2() * Rounds::FINE;
        let (j, on) = ((y as usize).min(self.0.len() - 2), y.fract());
        let more: Vec<V3> = (0..=2 * Rounds::ACROSS)
            .map(|i| {
                let even = match i.cmp(&Rounds::ACROSS) {
                    std::cmp::Ordering::Less => 1.0,
                    std::cmp::Ordering::Equal => 0.5,
                    std::cmp::Ordering::Greater => 0.0,
                };
                self.0[j][i] * (1.0 - on) + self.0[j + 1][i] * on - V3::splat(even)
            })
            .collect();
        let at = |r: f32| {
            let x = (r * Rounds::ACROSS as f32).min(more.len() as f32 - 1.001);
            let (i, on) = (x as usize, x.fract());
            let ends = ((1.0 + beyond - r) / (0.3 * beyond)).clamp(0.0, 1.0);
            (more[i] * (1.0 - on) + more[i + 1] * on) * ends
        };
        // Points of the image: rings of equal area, each turned against the last.
        const RINGS: usize = 4;
        const TURNS: usize = 7;
        let around: [(f32, f32); RINGS * TURNS] = from_fn(|n| {
            let (ring, turn) = (n / TURNS, n % TURNS);
            let far = soft * ((ring as f32 + 0.5) / RINGS as f32).sqrt();
            let (sin, cos) = (2.0 * PI * (turn as f32 + ring as f32 * 0.38) / TURNS as f32).sin_cos();
            (far * cos, far * sin)
        });
        let blurred = |r: f32| match soft * Rounds::ACROSS as f32 > 0.5 {
            true => around.iter().fold(V3::ZERO, |sum, (x, y)| sum + at((r + x).hypot(*y))) / around.len() as f32,
            false => at(r),
        };
        let ends = |r: f32| ((1.0 + beyond + soft - r) / soft.max(0.1)).clamp(0.0, 1.0) * ((2.0 - r) * 4.0).min(1.0);
        (0..=2 * Rounds::ACROSS).rev().map(|i| i as f32 / Rounds::ACROSS as f32).map(|r| blurred(r) * ends(r)).collect()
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

/// From the middle of a disc to twice its radius for a single wave: the waves from
/// all rings of the iris together.
fn single(number: f32) -> [f32; 2 * Rounds::ACROSS + 1] {
    let steps = 32 + (20.0 * number) as usize;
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
pub fn bessel(x: f32) -> f32 {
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

    /// How bright it would be so far inside a disc, or outside with a negative number, if
    /// light went straight.
    fn straight(inside: f32, soft: f32) -> f32 {
        crate::lens::open(Fx8::splat(inside), Fx8::splat(soft.max(1e-6))).lane(0)
    }

    /// And how bright it is.
    fn at(inside: f32, number: f32, soft: f32) -> V3 {
        let open = V3x8::splat(V3::splat(straight(inside, soft)));
        Rings::new(number * 2.0 * MIDDLE, soft).at(V3x8::splat(V3::splat(inside)), open).lane(0)
    }

    /// Beside the edge of a shadow it is a quarter as bright as far away from
    /// it, then a third brighter, and then all colours are as bright as they
    /// should be.
    #[test]
    fn large_discs_have_the_rim_of_a_shadow() {
        let number = 400.0;
        let of = |v: f32| at(v / unit(number), number, 0.0);
        assert!((of(0.1) - V3::splat(0.305)).len() < 0.02, "{:?}", of(0.1));
        assert!((of(-0.1) - V3::splat(0.205)).len() < 0.02, "{:?}", of(-0.1));
        let all: Vec<(f32, V3)> = (0..500).map(|i| i as f32 * 0.01).map(|v| (v, of(v))).collect();
        let peak = |c: fn(&V3) -> f32| all.iter().map(|(v, p)| (*v, c(p))).fold((0.0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        for (c, wave) in [(peak(|v| v.x), 6.15e-4f32), (peak(|v| v.y), 5.4e-4), (peak(|v| v.z), 4.65e-4)] {
            assert!((c.1 - 1.37).abs() < 0.015, "{c:?}");
            assert!((c.0 * (MIDDLE / wave).sqrt() - 1.217).abs() < 0.06, "{c:?}");
        }
        assert!((of(15.0) - V3::ONE).len() < 0.03, "{:?}", of(15.0));
    }

    /// Something that is not so small has the rim of all its points together.
    #[test]
    fn a_wider_lamp_has_a_paler_rim() {
        let number = 200.0;
        let peak = |radius: f32| (0..300).map(|i| at(i as f32 * 1e-3, number, radius / unit(number)).y).fold(0.0, f32::max);
        // From Fresnel's integrals laid over a disc in steps of a thousandth.
        for (radius, want) in [(0.0, 1.368), (0.3, 1.312), (0.54, 1.208), (1.0, 1.086), (2.0, 1.034)] {
            assert!((peak(radius) - want).abs() < 0.015, "{radius}: {} for {want}", peak(radius));
        }
        assert!(peak(8.0) < 1.01, "{}", peak(8.0));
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
        for number in [0.3f32, 1.7, 3.0, 6.0, 9.9, 10.1, 30.0, 100.0] {
            for soft in [0.0f32, 0.1, 0.5, 0.9, 1.5] {
                let places = (0..1300).map(|i| (i as f32 + 0.5) / 500.0);
                let sum = places.fold(V3::ZERO, |sum, r| sum + (at(1.0 - r, number, soft) - V3::splat(straight(1.0 - r, soft))) * (r / 250.0));
                assert!(sum.len() < 0.05, "{number} {soft}: {sum:?} too much");
                assert_eq!(at(-1.0 - soft, number, soft), V3::ZERO, "{number} {soft}");
            }
        }
        for inside in [-0.1, 0.05, 0.2, 0.3, 0.5] {
            let (small, large) = (at(inside, 9.99, 0.0), at(inside, 10.01, 0.0));
            assert!((small - large).len() < 0.25, "{inside}: {small:?} and {large:?}");
        }
    }
}
