//! Light in the air: phase functions and haze.

use em_base::{Fx8, V3x8, V3};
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
fn crossed(thins: f32, q: f32) -> f32 {
    if thins == 0.0 {
        q
    } else if thins < 0.0 {
        1.0 - crossed(-thins, 1.0 - q)
    } else {
        (-(1.0 - q * (1.0 - (-thins).exp())).ln() / thins).min(1.0)
    }
}

/// Share of light that `len` of haze lets through.
pub fn through_haze(h: &Haze, o: V3, d: V3, len: f32) -> V3 {
    let (depth, _) = haze_along(h, o, d, len.min(4e6));
    (h.scatter + h.absorb).map(|e| (-e * depth).exp())
}

/// Transmittance of the haze over a segment and one scattering point in it.
pub fn haze(h: &Haze, o: V3, d: V3, len: f32, u: f32) -> (V3, Option<Scatter>) {
    let ext = h.scatter + h.absorb;
    // Sky rays: far enough that uniform haze saturates, near enough for f32.
    let len = len.min(4e6);
    let (depth, thins) = haze_along(h, o, d, len);
    let trans = ext.map(|e| (-e * depth).exp());
    let e = ext.luma().max(1e-12);
    let total = 1.0 - (-e * depth).exp();
    if total < 1e-6 {
        return (trans, None);
    }
    // Pick optical depth in proportion to what scatters, invert for distance.
    let target = -(1.0 - u * total).ln() / e;
    let t = crossed(thins, target / depth) * len;
    let att = ext.map(|x| (-(x - e) * target).exp());
    let weight = h.scatter * att * (total / e);
    (trans, Some(Scatter { p: o + d * t, weight, g: h.g, within: None }))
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

    #[test]
    fn haze_scatters_what_it_removes() {
        let h = Haze { scatter: V3::splat(1e-3), absorb: V3::ZERO, g: 0.0, base: 0.0, half_height: 300.0 };
        let (o, d) = (v3(0.0, 100.0, 0.0), v3(0.8, 0.6, 0.0));
        let (t, s) = haze(&h, o, d, 2000.0, 0.4);
        assert!((s.unwrap().weight.x + t.x - 1.0).abs() < 1e-3);
    }

    #[test]
    fn haze_is_looked_at_where_it_is() {
        let h = Haze { scatter: V3::splat(2e-3), absorb: V3::ZERO, g: 0.0, base: 0.0, half_height: 50.0 };
        for (o, d) in [(v3(0.0, 10.0, 0.0), v3(0.6, 0.8, 0.0)), (v3(0.0, 400.0, 0.0), v3(0.6, -0.8, 0.0)), (v3(0.0, 30.0, 0.0), V3::X)] {
            // Light removed up to the point looked at, against what was asked for.
            let whole = 1.0 - through_haze(&h, o, d, 480.0).x;
            for u in [0.1, 0.5, 0.9] {
                let p = haze(&h, o, d, 480.0, u).1.unwrap().p;
                let part = 1.0 - through_haze(&h, o, d, (p - o).len()).x;
                assert!((part / whole - u).abs() < 0.01, "{u}: {}", part / whole);
            }
        }
    }
}
