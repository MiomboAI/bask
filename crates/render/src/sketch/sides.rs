//! Light from all around, as it comes to surfaces that face one way or another.

use crate::prepare::Prepared;
use em_base::{Fx8, V3x8, LANES, V3};
use std::array::from_fn;

/// By the six sides of a box: to and against each axis.
#[derive(Clone, Copy)]
pub struct Sides(pub [V3; 6]);

impl Sides {
    /// The same for all.
    pub fn same(c: V3) -> Sides {
        Sides([c; 6])
    }

    /// That of the sky, if nothing hides any of it.
    pub fn of_sky(r: &Prepared) -> Sides {
        const LOOKS: usize = 32;
        let (mut sum, mut count) = ([V3::ZERO; 6], [0.0; 6]);
        for k in 0..LOOKS {
            // Points that are spread evenly over a ball.
            let i = Fx8::from_array(from_fn(|l| (k * LANES + l) as f32 + 0.5));
            let (z, turn) = (i * (-2.0 / (LOOKS * LANES) as f32) + 1.0, i * 2.399_963_2);
            let (s, c) = turn.sin_cos();
            let across = (Fx8::one() - z * z).max(Fx8::zero()).sqrt();
            let d = V3x8::new(across * c, z, across * s);
            let light = r.lights.glance(d);
            for (axis, v) in [d.x, d.y, d.z].into_iter().enumerate() {
                for l in 0..LANES {
                    let side = axis * 2 + (v.lane(l) < 0.0) as usize;
                    sum[side] += light.lane(l) * v.lane(l).abs();
                    count[side] += v.lane(l).abs();
                }
            }
        }
        Sides(from_fn(|k| sum[k] / f32::max(count[k], 1e-6)))
    }

    /// The side that a surface with the normal `n` faces most.
    pub fn of(n: V3) -> usize {
        let n = n.to_array();
        let axis = if n[0].abs() > n[1].abs().max(n[2].abs()) { 0 } else { 2 - (n[1].abs() > n[2].abs()) as usize };
        axis * 2 + (n[axis] < 0.0) as usize
    }

    /// For surfaces with the normals `n`.
    #[inline(always)]
    pub fn at(&self, n: V3x8) -> V3x8 {
        [n.x, n.y, n.z].into_iter().enumerate().fold(V3x8::zero(), |s, (axis, v)| {
            let [up, down] = [0, 1].map(|k| V3x8::splat(self.0[axis * 2 + k]));
            s + V3x8::select(v.ge(Fx8::zero()), up, down) * (v * v)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surface_gets_the_light_of_the_side_that_it_faces() {
        let sides = Sides(from_fn(|k| V3::splat(k as f32)));
        for (k, n) in [V3::X, -V3::X, V3::Y, -V3::Y, V3::Z, -V3::Z].into_iter().enumerate() {
            assert_eq!(Sides::of(n), k);
            assert_eq!(sides.at(V3x8::splat(n)).lane(0), sides.0[k]);
        }
        // Between two of them it is a mean, and no brighter than what there is.
        let between = sides.at(V3x8::splat((V3::X + V3::Y).norm())).lane(0);
        assert!((between.x - 1.0).abs() < 1e-5, "{between:?}");
    }
}
