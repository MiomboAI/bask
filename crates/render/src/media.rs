//! Light in the air: phase functions and haze.

use em_base::{v3, Fx8, V3x8, V3};
use em_field::noise::fbm;
use em_scene::Haze;
use std::f32::consts::{PI, TAU};

/// Henyey-Greenstein density for the cosine between travel directions.
pub fn hg(g: f32, cos: f32) -> f32 {
    let d = 1.0 + g * g - 2.0 * g * cos;
    (1.0 - g * g) / (4.0 * PI * d * d.sqrt())
}

/// The same for light that has wandered about in a cloud before, by way of
/// other parts of it, relative to what the lamp would send if nothing were in
/// between. `depth` is the optical depth on the way to the lamp, `across` that
/// of the whole line of sight on which the light is seen, and `white` the share
/// of it that scattering leaves.
///
/// Fitted to light followed through balls of fog a quarter to sixteen deep,
/// lit from in front, from the side and from behind: off by a tenth on average,
/// where to leave such light out makes a cloud two times too dark at a depth
/// of one or two, and ten times at eight.
pub fn hg_later(g: f32, cos: f32, white: f32, depth: f32, across: f32) -> f32 {
    // The more light keeps its direction, the longer it takes to lose it.
    let k = (1.0 - g).sqrt();
    let all = depth + across;
    let found = 3.0 * white * (1.0 - (-0.26 * k * all).exp()) / (1.0 + 1.4 * k * depth);
    let kept = 1.0 / (1.0 + 0.5 * (1.0 - white) * all);
    found * kept * hg(0.85 * g / (1.0 + 0.4 * k * all), cos)
}

/// Sample a travel direction after scattering.
pub fn hg_sample(g: f32, d: V3, u: f32, v: f32) -> V3 {
    let cos = if g.abs() < 1e-3 {
        1.0 - 2.0 * u
    } else {
        let s = (1.0 - g * g) / (1.0 - g + 2.0 * g * u);
        (1.0 + g * g - s * s) / (2.0 * g)
    };
    let r = (1.0 - cos * cos).max(0.0).sqrt();
    let (s, c) = (TAU * v).sin_cos();
    let (a, b) = d.basis();
    (a * (r * c) + b * (r * s) + d * cos).norm()
}

/// Wisps are this long, as a share of the way that light gets in the haze on
/// average, and so many times as long as high. In fog they are as large as a
/// bush, in the haze of a summer's day as a hill.
const WISP: f32 = 0.09;
const FLAT: f32 = 2.5;
/// Finer wisps in them: layers, each so many times as strong as the last, and
/// the standard deviation of all of them.
const LAYERS: u32 = 3;
const FINER: f32 = 0.6;
const SPREAD: f32 = 0.29;

/// One scattering event picked along a ray segment.
pub struct Scatter {
    pub p: V3,
    /// Throughput multiplier for light scattered towards the viewer at `p`.
    pub weight: V3,
    pub g: f32,
    pub within: Option<Within>,
}

/// The cloud that a scattering event is in, and how much of it the segment
/// passes in all: density times length.
#[derive(Copy, Clone)]
pub struct Within {
    pub cloud: u32,
    pub across: f32,
}

/// A stretch of haze that light crosses.
pub struct Way {
    o: V3,
    d: V3,
    len: f32,
    scatter: V3,
    /// What the haze takes per cm, by colour and on the whole.
    takes: V3,
    e: f32,
    pub g: f32,
    /// Optical depth for unit extinction at the base height, and the logarithm
    /// by which the haze thins out from end to end.
    depth: f32,
    thins: f32,
    wisps: f32,
    drift: V3,
}

impl Way {
    pub fn new(h: &Haze, o: V3, d: V3, len: f32) -> Way {
        // Far enough that uniform haze saturates, near enough for f32.
        let len = len.min(4e6);
        let (depth, thins) = haze_along(h, o, d, len);
        let takes = h.scatter + h.absorb;
        Way { o, d, len, scatter: h.scatter, takes, e: takes.luma().max(1e-12), g: h.g, depth, thins, wisps: h.wisps, drift: h.drift }
    }

    /// Share of light that gets through.
    pub fn passes(&self) -> V3 {
        self.takes.map(|e| (-e * self.depth).exp())
    }

    /// Points on the way, one for every `u` in [0, 1), where the haze scatters
    /// most: how far they are, and the throughput for light that it scatters
    /// there to the start.
    pub fn points(&self, u: Fx8) -> (Fx8, V3x8) {
        let total = 1.0 - (-self.e * self.depth).exp();
        let target = -(Fx8::one() - u * total).ln() * (1.0 / self.e);
        let t = crossed(self.thins, target * (1.0 / self.depth.max(1e-20))) * self.len;
        let kept = (V3x8::splat(V3::splat(self.e) - self.takes) * target).exp();
        (t, kept * V3x8::splat(self.scatter * (total / self.e)) * self.thick(self.at(t)))
    }

    /// How much more haze there is at some places than on the whole. Only the
    /// light that it scatters tells: over a long way it takes as much as if it
    /// were even.
    fn thick(&self, p: V3x8) -> Fx8 {
        if self.wisps == 0.0 {
            return Fx8::one();
        }
        let fine = self.e / WISP;
        let q = (p - V3x8::splat(self.drift)) * V3x8::splat(v3(fine, fine * FLAT, fine));
        let more = fbm::<false>(q, Fx8::zero(), LAYERS, FINER).v * (self.wisps / SPREAD);
        (more + 1.0).max(Fx8::splat(0.1))
    }

    pub fn at(&self, t: Fx8) -> V3x8 {
        V3x8::splat(self.o) + V3x8::splat(self.d) * t
    }
}

/// Haze along a way of length `len`: its optical depth for unit extinction at
/// the base height, and the logarithm by which it thins out from end to end.
fn haze_along(h: &Haze, o: V3, d: V3, len: f32) -> (f32, f32) {
    if !h.half_height.is_finite() {
        return (len, 0.0);
    }
    let [y0, y1] = [o.y, o.y + d.y * len].map(|y| (y - h.base).max(0.0) * std::f32::consts::LN_2 / h.half_height);
    let thins = y1 - y0;
    if thins.abs() < 1e-3 {
        return ((-0.5 * (y0 + y1)).exp() * len, 0.0);
    }
    (((-y0).exp() - (-y1).exp()) / thins * len, thins)
}

/// Share of a way through haze that thins out by `thins` after which a share
/// `q` of its optical depth has been crossed.
fn crossed(thins: f32, q: Fx8) -> Fx8 {
    if thins == 0.0 {
        q
    } else if thins < 0.0 {
        crossed(-thins, q.inv()).inv()
    } else {
        (-(Fx8::one() - q * (1.0 - (-thins).exp())).ln() * (1.0 / thins)).min(Fx8::one())
    }
}

/// Share of light that `len` of haze lets through.
pub fn through_haze(h: &Haze, o: V3, d: V3, len: f32) -> V3 {
    Way::new(h, o, d, len).passes()
}

/// Safe distance to step off a surface at `p`.
#[inline(always)]
pub fn offset(p: V3) -> f32 {
    1e-4 + p.map(f32::abs).max_comp() * 4e-6
}

/// `offset` for eight points.
#[inline(always)]
pub fn offsets(p: V3x8) -> Fx8 {
    p.x.abs().max(p.y.abs()).max(p.z.abs()) * 4e-6 + 1e-4
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3};

    #[test]
    fn phase_function_is_normalised_and_sampled_correctly() {
        for g in [-0.4, 0.0, 0.7] {
            let mut r = Rng::new(5);
            let n = 40_000;
            let (mut one, mut mean) = (0.0, 0.0);
            for _ in 0..n {
                one += hg(g, hg_sample(0.0, V3::Y, r.f(), r.f()).y) * 4.0 * PI / n as f32;
                mean += hg_sample(g, V3::Y, r.f(), r.f()).y / n as f32;
            }
            assert!((one - 1.0).abs() < 0.03 && (mean - g).abs() < 0.02, "g {g}: {one} {mean}");
        }
    }

    /// Eight evenly spread numbers.
    fn even() -> Fx8 {
        Fx8::from_array(std::array::from_fn(|k| (k as f32 + 0.5) / 8.0))
    }

    #[test]
    fn haze_scatters_what_it_removes() {
        let h = Haze { scatter: V3::splat(1e-3), absorb: V3::ZERO, g: 0.0, base: 0.0, half_height: 300.0, wisps: 0.0, drift: V3::ZERO };
        let way = Way::new(&h, v3(0.0, 100.0, 0.0), v3(0.8, 0.6, 0.0), 2000.0);
        let light = way.points(even()).1.x.to_array();
        assert!(light.iter().all(|w| (w + way.passes().x - 1.0).abs() < 1e-3), "{light:?}");
    }

    #[test]
    fn wisps_travel_with_the_wind_and_add_nothing_on_the_whole() {
        let haze = Haze { scatter: V3::splat(2e-4), absorb: V3::ZERO, g: 0.0, base: 0.0, half_height: f32::INFINITY, wisps: 0.0, drift: V3::ZERO };
        let wind = v3(130.0, 0.0, -40.0);
        let (now, later) = (Haze { wisps: 0.5, ..haze }, Haze { wisps: 0.5, drift: wind, ..haze });
        let light = |h: &Haze, o: V3| Way::new(h, o, V3::X, 6000.0).points(even()).1.x.to_array();
        let mut r = Rng::new(7);
        let (mut mean, mut square, n) = (0.0, 0.0, 4000);
        for _ in 0..n {
            let o = v3(r.f() * 1e5, r.f() * 1e3, r.f() * 1e5);
            let (a, b, c) = (light(&haze, o), light(&now, o), light(&later, o + wind));
            for l in 0..8 {
                let k = b[l] / a[l];
                mean += k / (8 * n) as f32;
                square += k * k / (8 * n) as f32;
                assert!((k - c[l] / a[l]).abs() < 0.02, "{k} at first, {} further on", c[l] / a[l]);
            }
        }
        let differ = (square - mean * mean).sqrt();
        assert!((mean - 1.0).abs() < 0.03 && (differ - 0.5).abs() < 0.08, "{mean} on the whole, {differ} apart");
    }

    #[test]
    fn haze_is_looked_at_where_it_is() {
        let h = Haze { scatter: V3::splat(2e-3), absorb: V3::ZERO, g: 0.0, base: 0.0, half_height: 50.0, wisps: 0.0, drift: V3::ZERO };
        for (o, d) in [(v3(0.0, 10.0, 0.0), v3(0.6, 0.8, 0.0)), (v3(0.0, 400.0, 0.0), v3(0.6, -0.8, 0.0)), (v3(0.0, 30.0, 0.0), V3::X)] {
            // Light removed up to the point looked at, against what was asked for.
            let way = Way::new(&h, o, d, 480.0);
            let whole = 1.0 - way.passes().x;
            for (u, t) in even().to_array().into_iter().zip(way.points(even()).0.to_array()) {
                let part = 1.0 - through_haze(&h, o, d, t).x;
                assert!((part / whole - u).abs() < 0.01, "{u}: {}", part / whole);
            }
        }
    }
}
