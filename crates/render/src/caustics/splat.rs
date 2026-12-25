//! Where beams landed: small elliptical patches of light, and finding the
//! ones that cover a point.

use super::beam::Beam;
use em_base::{Aabb, Fx8, Mx8, V3x8, V3};
use em_geo::Bvh8;
use std::f32::consts::PI;

/// Squared radius of a patch in standard deviations. With it the kernel
/// `3 / (pi c) (1 - e / c)^2` has unit variance along every axis.
const REACH: f32 = 8.0;
/// The kernel at its middle.
const PEAK: f32 = 3.0 / (PI * REACH);

/// Light a beam brings to the surface it ends on.
#[derive(Copy, Clone)]
pub struct Splat {
    at: V3,
    /// Offsets from `at` dotted with these two are in standard deviations
    /// across the beam.
    g: [V3; 2],
    /// Offsets dotted with this stay within one near the surface landed on.
    n: V3,
    /// Direction of travel.
    d: V3,
    /// Flux in the middle through a unit area square to that.
    flux: V3,
    half: V3,
}

impl Splat {
    /// The footprint of `beam`, which has arrived on a surface with normal
    /// `n`, blurred by `blur` cm.
    pub fn new(beam: &Beam, n: V3, blur: f32) -> Splat {
        let (a, b) = beam.d.basis();
        let across = |v: V3| (v.dot(a), v.dot(b));
        let (mut xx, mut xy, mut yy) = (blur * blur, 0.0, blur * blur);
        let mut half = V3::splat(blur * blur);
        for v in beam.dp {
            let (x, y) = across(v);
            xx += x * x;
            xy += x * y;
            yy += y * y;
            half += v * v;
        }
        // Cholesky factor of the covariance; its inverse whitens offsets.
        let l11 = xx.sqrt();
        let l21 = xy / l11;
        let l22 = (yy - l21 * l21).max(blur * blur * 1e-2).sqrt();
        let half = half.map(|v| (v * REACH).sqrt());
        let thick = half.len() * 0.35 + 1e-3;
        Splat {
            at: beam.o,
            g: [a / l11, (b - a * (l21 / l11)) / l22],
            n: n / thick,
            d: beam.d,
            flux: beam.power * (PEAK / (l11 * l22)),
            half: half + n.map(f32::abs) * thick,
        }
    }

    /// Of patches fainter than `faint` only some are kept, each standing for
    /// others like it; `u` decides.
    pub fn thinned(mut self, faint: f32, u: f32) -> Option<Splat> {
        let share = self.flux.luma() / faint;
        if share < 1.0 {
            self.flux = self.flux / share;
        }
        (u < share).then_some(self)
    }

    fn bounds(&self) -> Aabb {
        Aabb::new(self.at - self.half, self.at + self.half)
    }
}

/// Eight patches tested together; spare lanes carry no light.
struct Splat8 {
    at: V3x8,
    g: [V3x8; 2],
    n: V3x8,
    d: V3x8,
    flux: V3x8,
}

/// Light around a point, as if it all came from one side. That light looks
/// the same on a matte surface as what is really there.
#[derive(Copy, Clone, Debug, Default)]
pub struct Found {
    /// How much crosses a unit area held square to its direction `d`.
    pub flux: V3,
    pub d: V3,
}

/// All patches of a frame, indexed for lookup. Those of similar size share a
/// tree: a wide one among small ones would make all of their boxes wide.
#[derive(Default)]
pub struct Splats {
    list: Vec<Splat8>,
    trees: Vec<Bvh8>,
}

impl Splats {
    pub fn new(mut all: Vec<Splat>) -> Splats {
        let class = |s: &Splat| (s.half.max_comp().log2() * 0.7).floor() as i32;
        all.sort_by_key(class);
        let mut list = Vec::with_capacity(all.len() / 5);
        let trees = all
            .chunk_by(|a, b| class(a) == class(b))
            .map(|all| {
                let boxes: Vec<Aabb> = all.iter().map(|s| s.bounds()).collect();
                Bvh8::build(&boxes, 8, |ids| {
                    let v = |f: fn(&Splat) -> V3| V3x8::from_lanes(|i| ids.get(i).map_or(V3::ZERO, |&k| f(&all[k as usize])));
                    list.push(Splat8 { at: v(|s| s.at), g: [v(|s| s.g[0]), v(|s| s.g[1])], n: v(|s| s.n), d: v(|s| s.d), flux: v(|s| s.flux) });
                    list.len() as u32 - 1
                })
            })
            .collect();
        Splats { list, trees }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// All light arriving around `p` through glass and off mirrors, blurred by
    /// a deviation of `blur`.
    pub fn around(&self, p: V3, blur: f32) -> Found {
        let (mut flux, mut way, mut weight) = (V3::ZERO, V3::ZERO, 0.0);
        let reach = blur * REACH.sqrt();
        let (one, c2) = (Fx8::one(), Fx8::splat(blur * blur));
        let mut add = |k: u32| {
            let s = &self.list[k as usize];
            let q = V3x8::splat(p) - s.at;
            // With G the inverse covariance of a patch, that of the blurred
            // patch is G (1 + c2 G)^-1; here within the plane of the two `g`.
            let (x, y) = (q.dot(s.g[0]), q.dot(s.g[1]));
            let (a, b, d) = (c2 * s.g[0].len2() + one, c2 * s.g[0].dot(s.g[1]), c2 * s.g[1].len2() + one);
            let det = a * d - b * b;
            let e = (x * x * d - x * y * b * 2.0 + y * y * a) / det;
            let near = q.dot(s.n).abs().lt(one + s.n.len() * reach);
            let on: Mx8 = e.lt(Fx8::splat(REACH)) & near;
            if !on.any() {
                return;
            }
            let f = s.flux * on.select((one - e * (1.0 / REACH)).sq() / det.sqrt(), Fx8::zero());
            let w = f.luma();
            let d = s.d * w;
            flux += V3::new(f.x.sum(), f.y.sum(), f.z.sum());
            way += V3::new(d.x.sum(), d.y.sum(), d.z.sum());
            weight += w.sum();
        };
        self.trees.iter().for_each(|t| t.near(p, reach, &mut add));
        let len = way.len().max(1e-30);
        Found { flux: flux * (len / weight.max(1e-30)), d: way / len }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::Inside;
    use em_base::v3;

    fn beam(o: V3, d: V3, dp: [V3; 4]) -> Beam {
        Beam { o, d, dp, dd: [V3::ZERO; 4], power: V3::ONE, s: 0.0, inside: Inside::AIR, key: 0, tile: 0, bends: 1 }
    }

    /// A lattice of slanted beams lights a floor evenly, at the flux density
    /// they carry, however much it is blurred, and travels as they do.
    #[test]
    fn a_lattice_of_beams_is_even_light() {
        let d = v3(0.6, -0.8, 0.0);
        let (u, v) = (v3(0.8, 0.6, 0.0), V3::Z);
        let step = 0.1;
        let mut all = vec![];
        for i in -40..40 {
            for j in -40..40 {
                // Move each beam along its direction down to the floor.
                let o = u * (i as f32 * step) + v * (j as f32 * step);
                let mut b = beam(o, d, [u * (0.7 * step), v * (0.7 * step), V3::ZERO, V3::ZERO]);
                b.arrive(-o.y / d.y, v3(o.x - o.y / d.y * d.x, 0.0, o.z), V3::Y);
                all.push(Splat::new(&b, V3::Y, 1e-3));
            }
        }
        let s = Splats::new(all);
        for k in 0..50usize {
            let p = v3((k * 7 % 50) as f32 * 0.03 - 0.7, 0.0, k as f32 * 0.03 - 0.7);
            let f = s.around(p, [0.0, 0.2][k % 2]);
            assert!((f.flux.x * step * step - 1.0).abs() < 0.02, "{:?}", f.flux.x * step * step);
            assert!((f.d - d).len() < 1e-3, "{:?}", f.d);
        }
        assert!(s.around(v3(0.0, 0.4, 0.0), 0.0).flux == V3::ZERO, "light must stay on the floor");
        assert!(s.around(v3(9.0, 0.0, 0.0), 0.0).flux == V3::ZERO);
    }
}
