//! Light in the air: phase functions, haze and bounded volumes.

use em_base::hash::Rng;
use em_base::{Fx8, V3x8, V3};
use em_field::{Input, Machine, CHUNK};
use em_geo::Ray;
use em_scene::{Density, Haze};
use std::f32::consts::{PI, TAU};

/// Henyey-Greenstein density for the cosine between travel directions.
pub fn hg(g: f32, cos: f32) -> f32 {
    let d = 1.0 + g * g - 2.0 * g * cos;
    (1.0 - g * g) / (4.0 * PI * d * d.sqrt())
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
}

/// Optical depth of height-graded haze along `o + d t`, `t` in `[0, len]`,
/// for unit extinction at the base height.
fn haze_depth(h: &Haze, o: V3, d: V3, len: f32) -> f32 {
    if !h.half_height.is_finite() {
        return len;
    }
    let k = std::f32::consts::LN_2 / h.half_height;
    let at = |y: f32| (-(y - h.base).max(0.0) * k).exp();
    let dy = d.y * len * k;
    if dy.abs() < 1e-3 || o.y < h.base {
        return at(o.y + d.y * len * 0.5) * len;
    }
    at(o.y) * len * (1.0 - (-dy).exp()) / dy
}

/// Share of light that `len` of haze lets through.
pub fn through_haze(h: &Haze, o: V3, d: V3, len: f32) -> V3 {
    let depth = haze_depth(h, o, d, len.min(4e6));
    (h.scatter + h.absorb).map(|e| (-e * depth).exp())
}

/// Transmittance of the haze over a segment and one scattering point in it.
pub fn haze(h: &Haze, o: V3, d: V3, len: f32, u: f32) -> (V3, Option<Scatter>) {
    let ext = h.scatter + h.absorb;
    // Sky rays: far enough that uniform haze saturates, near enough for f32.
    let len = len.min(4e6);
    let depth = haze_depth(h, o, d, len);
    let trans = ext.map(|e| (-e * depth).exp());
    let e = ext.luma().max(1e-12);
    let total = 1.0 - (-e * depth).exp();
    if total < 1e-6 {
        return (trans, None);
    }
    // Pick optical depth in proportion to what scatters, invert for distance.
    let target = -(1.0 - u * total).ln() / e;
    let (mut a, mut b) = (0.0, len);
    for _ in 0..24 {
        let m = 0.5 * (a + b);
        if haze_depth(h, o, d, m) < target {
            a = m;
        } else {
            b = m;
        }
    }
    let t = 0.5 * (a + b);
    let att = ext.map(|x| (-(x - e) * target).exp());
    let weight = h.scatter * att * (total / e);
    (trans, Some(Scatter { p: o + d * t, weight, g: h.g }))
}

/// March one bounded volume. Returns transmittance, emitted light and one
/// scattering point chosen in proportion to its contribution.
pub fn volume(
    v: &em_scene::Volume,
    m: &mut Machine,
    ray: &Ray,
    time: f32,
    rng: &mut Rng,
) -> (V3, V3, Option<Scatter>) {
    // Local ray; the direction keeps its length so distances stay in world units.
    let (o, d) = (v.inv.point(ray.o), v.inv.vector(ray.d));
    let (near, far) = v.bounds.span(o, d);
    let (near, far) = (near.max(0.0), far.min(ray.tmax));
    if near >= far {
        return (V3::ONE, V3::ZERO, None);
    }
    // Steps are spent where there is something to see.
    let spans = match &v.density {
        Density::Field(_) => vec![(near, far)],
        Density::Lattice(l) => l.spans(o, d, near, far),
    };
    let long: f32 = spans.iter().map(|s| s.1 - s.0).sum();
    let Some(&(mut from, _)) = spans.first() else { return (V3::ONE, V3::ZERO, None) };
    const STEPS: usize = 32;
    let dt = long / STEPS as f32;
    let jitter = rng.f();
    let (mut span, mut before) = (0, 0.0);
    let ts: [f32; STEPS] = std::array::from_fn(|i| {
        let t = (i as f32 + jitter) * dt;
        while span + 1 < spans.len() && t - before > spans[span].1 - spans[span].0 {
            before += spans[span].1 - spans[span].0;
            span += 1;
            from = spans[span].0;
        }
        from + t - before
    });
    let mut dens = [0.0f32; STEPS];
    const _: () = assert!(STEPS / 8 <= CHUNK);
    let at = |g: usize, axis: usize| Fx8::from_array(std::array::from_fn(|l| o[axis] + d[axis] * ts[g * 8 + l]));
    match &v.density {
        Density::Field(f) => f.run(
            m,
            STEPS / 8,
            |i, g| match i {
                Input::X | Input::Wx => at(g, 0),
                Input::Y | Input::Wy => at(g, 1),
                Input::Z | Input::Wz => at(g, 2),
                Input::Time => Fx8::splat(time),
                _ => Fx8::zero(),
            },
            |k, g, x| {
                if k == 0 {
                    x.store(&mut dens[g * 8..g * 8 + 8]);
                }
            },
        ),
        Density::Lattice(l) => dens.chunks_exact_mut(8).enumerate().for_each(|(g, out)| {
            l.sample(V3x8::new(at(g, 0), at(g, 1), at(g, 2))).store(out);
        }),
    }
    let ext = v.scatter + v.absorb;
    let (mut trans, mut emit) = (V3::ONE, V3::ZERO);
    let (mut sum, mut pick) = (0.0f32, None);
    for (i, &rho) in dens.iter().enumerate() {
        let rho = rho.max(0.0);
        if rho <= 0.0 {
            continue;
        }
        let step = ext.map(|e| (-e * rho * dt).exp());
        let gain = trans * v.scatter * (V3::ONE - step) / ext.max(V3::splat(1e-12));
        emit += trans * v.emit * (rho * dt);
        let w = gain.luma();
        if w > 0.0 {
            sum += w;
            if rng.f() * sum < w {
                pick = Some((ts[i], gain / w));
            }
        }
        trans = trans * step;
    }
    let s = pick.map(|(t, color)| Scatter { p: ray.o + ray.d * t, weight: color * sum, g: v.g });
    (trans, emit, s)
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
    use em_base::v3;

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
}
