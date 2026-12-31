//! Highlights of small lamps on surfaces that are seen over an area, not at a
//! point. On ripples and other relief the normal changes across it, so all of
//! it glints a little where a point would glint fully or not at all.

use super::Bsdf;
use em_base::{Fx8, V3x8};
use std::f32::consts::PI;

/// How the slopes of facets are spread around those of the shading normal, as
/// `2 E[x²]`, `2 E[y²]` and `2 E[xy]`: the square of the width of a lobe is the
/// first of these.
#[derive(Copy, Clone)]
struct Spread {
    xx: Fx8,
    yy: Fx8,
    xy: Fx8,
}

impl Bsdf {
    /// What the interfaces send on of the light of a disc of the angular radius
    /// `size` around `wi`, times the cosine there, as `Eval` has it for a
    /// point. Across the area that is seen the normal changes by `tilt`, in two
    /// ways.
    pub fn glint(&self, wi: V3x8, size: f32, tilt: [V3x8; 2]) -> V3x8 {
        self.glint_inner(wi, size, tilt, false)
    }

    /// Same as `glint`, for open water whose unresolved sub-pixel slopes follow
    /// Cox & Munk's Gaussian distribution rather than heavy-tailed GGX grit.
    pub fn glint_water(&self, wi: V3x8, size: f32, tilt: [V3x8; 2]) -> V3x8 {
        self.glint_inner(wi, size, tilt, true)
    }

    #[inline(never)]
    fn glint_inner(&self, wi: V3x8, size: f32, tilt: [V3x8; 2], gaussian_micro: bool) -> V3x8 {
        let zero = Fx8::zero();
        let l = V3x8::new(wi.dot(self.t), wi.dot(self.b), wi.dot(self.n));
        let h = (self.wo + l).norm();
        let up = h.z.gt(zero) & l.dot(h).gt(zero);
        if !up.any() {
            return V3x8::zero();
        }
        // Facets that send the light on meet it at this cosine.
        let c = self.wo.dot(h).max(Fx8::splat(0.02));
        let wider = self.over_area(tilt) + of_disc(size, self.wo, h, c);
        let lobe = |ax: Fx8, ay: Fx8| lobe(self.wo, l, h, c, [ax, ay], &wider, size, gaussian_micro);
        let mut out = V3x8::select(up, self.face.at(c) * self.gain * (lobe(self.ax, self.ay) * self.under), V3x8::zero());
        let coated = up & self.coat.gt(zero);
        if coated.any() {
            out += V3x8::gray(coated.select(self.coat_reflectance(c) * lobe(self.ac, self.ac), zero));
        }
        out
    }

    /// Slopes of an area across which the normal changes evenly.
    fn over_area(&self, tilt: [V3x8; 2]) -> Spread {
        let of = |v: V3x8| {
            let (x, y) = (v.dot(self.t), v.dot(self.b));
            Spread { xx: x * x, yy: y * y, xy: x * y }
        };
        // An even spread varies by a twelfth of its square.
        (of(tilt[0]) + of(tilt[1])) * (1.0 / 6.0)
    }
}

impl std::ops::Add for Spread {
    type Output = Spread;
    fn add(self, o: Spread) -> Spread {
        Spread { xx: self.xx + o.xx, yy: self.yy + o.yy, xy: self.xy + o.xy }
    }
}

impl std::ops::Mul<f32> for Spread {
    type Output = Spread;
    fn mul(self, k: f32) -> Spread {
        Spread { xx: self.xx * k, yy: self.yy * k, xy: self.xy * k }
    }
}

/// Slopes of the facets `h` that send light from anywhere on a disc of the
/// radius `size` to `wo`, which they do at the cosine `c`.
fn of_disc(size: f32, wo: V3x8, h: V3x8, c: Fx8) -> Spread {
    // A facet turns half as far as the light. Across the plane in which it is
    // sent on it turns further, the more so the flatter the light falls.
    let across = V3x8::new(wo.y * h.z - wo.z * h.y, wo.z * h.x - wo.x * h.z, Fx8::zero());
    let across = across * across.len2().max(Fx8::splat(1e-12)).sqrt().recip();
    // A disc varies by a fourth of its square.
    let along = Fx8::splat(size * size / 8.0);
    let more = (c.sq().recip() - 1.0) * along;
    let Spread { xx, yy, xy } = Spread { xx: across.x.sq(), yy: across.y.sq(), xy: across.x * across.y };
    Spread { xx: xx * more + along, yy: yy * more + along, xy: xy * more }
}

/// How much of the light from `l` facets around `h` send to `wo`, per
/// reflectance. Their own lobe, of the widths `a`, is made `wider`.
fn lobe(wo: V3x8, l: V3x8, h: V3x8, c: Fx8, a: [Fx8; 2], wider: &Spread, size: f32, gaussian_micro: bool) -> Fx8 {
    let one = Fx8::one();
    let (xx, yy, xy) = (a[0].sq() + wider.xx, a[1].sq() + wider.yy, wider.xy);
    let det = (xx * yy - xy.sq()).max(Fx8::splat(1e-14));
    let z2 = h.z.sq();
    // Squared slope in units of the spread.
    let far = (h.x.sq() * yy - h.x * h.y * xy * 2.0 + h.y.sq() * xx) / (det * z2);
    let peak = (det.sqrt() * z2.sq() * PI).recip();
    // Facets are spread with long tails, relief and water slopes are Gaussian: a glint ends.
    let own = a[0] * a[1] / det.sqrt();
    let gauss = (-far).max(Fx8::splat(-60.0)).exp();
    let density = if gaussian_micro {
        peak * gauss
    } else {
        peak * (own / (far + 1.0).sq() + own.inv() * gauss)
    };
    // Where the normal varies more than facets do, the ones that glint are
    // where it is their own.
    let there = |z: Fx8| (z * own + c * own.inv()).max(Fx8::splat(1e-3));
    let (o, i) = (there(wo.z), there(l.z));
    let hidden = |w: V3x8, z: Fx8| ((((w.x * a[0]).sq() + (w.y * a[1]).sq()) / z.sq() + 1.0).sqrt() - 1.0) * 0.5;
    let out = density / ((hidden(wo, o) + hidden(l, i) + one) * o * 4.0);
    // A uniform sun disc of angular radius `size` has Gaussian peak `2 / (pi * size^2)`:
    // clamping overshoot stops stationary-point facets from exploding into glare orbs.
    if gaussian_micro && size > 0.0 {
        out.min(Fx8::splat(2.0 * (PI * size * size).recip()))
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::{Bsdf, Surface};
    use em_base::{v3, Fx8, Mx8, V3x8, V3};

    fn k(v: f32) -> Fx8 {
        Fx8::splat(v)
    }

    /// Dark varnish or water of a roughness, or metal.
    fn smooth(rough: f32, metal: f32) -> Surface {
        Surface {
            color: V3x8::gray(k(0.5 * metal)),
            rough: k(rough),
            body_rough: k(rough),
            haze: k(0.0),
            metal: k(metal),
            rim: V3x8::one(),
            spec: k(1.0),
            aniso: k(0.0),
            coat: k(0.0),
            coat_rough: k(0.1),
            blur: k(0.0),
            sheen: k(0.0),
            clear: k(0.0),
            through: k(0.0),
            film: k(0.0),
            thin: Mx8::splat(false),
        }
    }

    fn seen(s: &Surface, n: V3, wo: V3) -> Bsdf {
        Bsdf::new(s, V3x8::splat(n), V3x8::splat(V3::X), V3x8::splat(wo), k(1.33))
    }

    /// Directions `n` by `n` over the square of side `2 r` around `d`.
    fn around(d: V3, r: f32, n: usize) -> impl Iterator<Item = V3> {
        let (a, b) = d.basis();
        let at = move |i: usize| ((i as f32 + 0.5) / n as f32 * 2.0 - 1.0) * r;
        (0..n * n).map(move |i| (d + a * at(i % n) + b * at(i / n)).norm())
    }

    /// At a point, and for a lamp of no size, it is what the surface is ever
    /// said to send on.
    #[test]
    fn a_point_glints_as_its_lobe_says() {
        let wo = v3(0.5, 0.2, 0.6).norm();
        for s in [smooth(0.4, 0.0), smooth(0.5, 1.0), Surface { coat: k(1.0), coat_rough: k(0.3), ..smooth(0.5, 1.0) }] {
            let b = seen(&s, V3::Z, wo);
            for wi in around(v3(-0.5, -0.2, 0.6).norm(), 0.4, 6) {
                let wi = V3x8::splat(wi);
                let (glint, eval) = (b.glint(wi, 0.0, [V3x8::zero(); 2]).x.lane(0), b.eval(wi).glossy.x.lane(0));
                assert!((glint / eval - 1.0).abs() < 0.02, "{glint} for {eval}");
            }
        }
    }

    /// An area sends on what its points do on average, both towards one side
    /// and in all.
    #[test]
    fn an_area_glints_as_its_points_do_on_average() {
        let wo = v3(0.75, 0.1, 0.45).norm();
        let mirrored = v3(-wo.x, -wo.y, wo.z);
        let tilt = [v3(0.12, 0.05, 0.0), v3(-0.02, 0.2, 0.0)];
        const N: usize = 24;
        let at = |i: usize| (i as f32 + 0.5) / N as f32 - 0.5;
        for (rough, metal) in [(0.2, 0.0), (0.3, 1.0), (0.45, 0.0)] {
            let s = smooth(rough, metal);
            let points: Vec<Bsdf> = (0..N * N).map(|i| seen(&s, (V3::Z + tilt[0] * at(i % N) + tilt[1] * at(i / N)).norm(), wo)).collect();
            let area = seen(&s, V3::Z, wo);
            let (mut sums, mut half) = ([0.0f64; 2], [0.0f64; 2]);
            for wi in around(mirrored, 0.6, 40).filter(|d| d.z > 0.0) {
                let d = V3x8::splat(wi);
                let mean = points.iter().map(|p| p.eval(d).glossy.x.lane(0) as f64).sum::<f64>() / (N * N) as f64;
                let glint = area.glint(d, 0.0, tilt.map(V3x8::splat)).x.lane(0) as f64;
                sums = [sums[0] + glint, sums[1] + mean];
                if wi.z > mirrored.z {
                    half = [half[0] + glint, half[1] + mean];
                }
            }
            for [glint, mean] in [sums, half] {
                assert!((glint / mean - 1.0).abs() < 0.06, "roughness {rough}: {glint} for {mean}");
            }
        }
    }

    /// In a surface that is hardly rough the sun is as wide as in the sky, not a
    /// point, and gives as much light in all.
    #[test]
    fn a_smooth_surface_shows_the_width_of_the_sun() {
        const SIZE: f32 = 0.05;
        let wo = v3(0.6, 0.0, 0.5).norm();
        let mirrored = v3(-wo.x, 0.0, wo.z);
        let b = seen(&smooth(0.1, 1.0), V3::Z, wo);
        let glint = |d: V3, size: f32| b.glint(V3x8::splat(d), size, [V3x8::zero(); 2]).x.lane(0);
        let [all, sharp] = [SIZE, 0.0].map(|size| around(mirrored, 0.3, 300).map(|d| glint(d, size)).sum::<f32>());
        assert!((all / sharp - 1.0).abs() < 0.03, "{all} for {sharp}");
        let beside = |by: f32| [v3(0.0, by, 0.0), v3(0.5 * by, 0.0, 0.6 * by)].map(|v| glint((mirrored + v).norm(), SIZE) / glint(mirrored, SIZE));
        let (within, without) = (beside(0.6 * SIZE), beside(3.0 * SIZE));
        assert!(within.iter().all(|v| *v > 0.3) && without.iter().all(|v| *v < 0.02), "{within:?} {without:?}");
    }
}
