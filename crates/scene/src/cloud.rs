//! Bounded clouds of smoke, steam, vapour or flame.

use crate::light::{Light, LightShape};
use em_base::{par, Aabb, Xf, V3};
use em_field::{Input, Lattice, Program};
use std::f32::consts::PI;
use std::sync::Arc;

/// How dense a cloud is from place to place, in its own space; negative counts
/// as empty.
#[derive(Clone, Debug)]
pub enum Density {
    /// An expression over position and time.
    Field(Arc<Program>),
    /// What a simulation has left at this instant.
    Lattice(Arc<Lattice>),
}

#[derive(Clone, Debug)]
pub struct Volume {
    /// World-to-local transform; bounds and density live in local space.
    pub inv: Xf,
    pub bounds: Aabb,
    pub density: Density,
    /// Coefficients per centimetre at density 1.
    pub scatter: V3,
    pub absorb: V3,
    pub g: f32,
    /// Radiance added per centimetre at density 1 (flames), cd/m^2/cm.
    pub emit: V3,
}

/// Points of the net on which a cloud is weighed as a lamp.
const POINTS: f32 = 2e4;

impl Density {
    /// The values within `b` at `time`: an expression is worked out at points
    /// `h` apart, a simulation has its own net.
    pub fn on_net(&self, b: &Aabb, h: f32, time: f32) -> Arc<Lattice> {
        let f = match self {
            Density::Lattice(l) => return l.clone(),
            Density::Field(f) => f,
        };
        let n = (b.size() / h).map(|s| s.ceil().max(1.0) + 1.0);
        let n = [n.x as usize, n.y as usize, n.z as usize];
        let layer = |z: usize| {
            let at = |i: Input, k: usize| match i {
                Input::X | Input::Wx => b.lo.x + (k % n[0]) as f32 * h,
                Input::Y | Input::Wy => b.lo.y + (k / n[0]) as f32 * h,
                Input::Z | Input::Wz => b.lo.z + z as f32 * h,
                Input::Time => time,
                _ => 0.0,
            };
            f.eval(n[0] * n[1], at).swap_remove(0).into_iter().map(|v| v.max(0.0)).collect::<Vec<_>>()
        };
        Arc::new(Lattice::new(b.lo, h, n, par::map(n[2], layer).concat()))
    }
}

impl Volume {
    /// A ball that looks as large as a glowing cloud does at `time` and sheds
    /// as much light, in the place where most of it comes from. None for a
    /// cloud that does not glow.
    pub fn glow(&self, time: f32) -> Option<Light> {
        if self.emit.max_comp() <= 0.0 {
            return None;
        }
        let size = self.bounds.size();
        let net = self.density.on_net(&self.bounds, (size.x * size.y * size.z / POINTS).cbrt(), time);
        let back = self.inv.inverse();
        let step = net.h * back.mean_scale();
        // Seen from all six sides, by columns of cells: the sums of radiance
        // and of its square, and where it comes from.
        let (mut sum, mut square, mut from) = (V3::ZERO, 0.0, V3::ZERO);
        let ext = (self.scatter + self.absorb).max(V3::splat(1e-12));
        for axis in 0..3 {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            for column in 0..net.n[a] * net.n[b] {
                for back_to_front in [false, true] {
                    let (mut pass, mut seen) = (V3::ONE, V3::ZERO);
                    for k in 0..net.n[axis] {
                        let mut at = [0; 3];
                        at[axis] = if back_to_front { net.n[axis] - 1 - k } else { k };
                        (at[a], at[b]) = (column % net.n[a], column / net.n[a]);
                        let rho = net.at(at);
                        if rho <= 0.0 {
                            continue;
                        }
                        let stay = ext.map(|e| (-e * rho * step).exp());
                        let light = pass * (V3::ONE - stay) * self.emit / ext;
                        from += V3::new(at[0] as f32, at[1] as f32, at[2] as f32) * light.luma();
                        (pass, seen) = (pass * stay, seen + light);
                    }
                    sum += seen;
                    square += seen.luma() * seen.luma();
                }
            }
        }
        let all = sum.luma();
        if all <= 0.0 {
            return None;
        }
        // What an evenly bright disc would have to measure to add up to both.
        let area = all * all / square * step * step / 6.0;
        let c = back.point(net.lo + from * (net.h / all));
        let shape = LightShape::Sphere { c, r: (area / PI).sqrt() };
        Some(Light::new(shape, sum * (step * step / 6.0 / area)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    /// A dense ball of radius 2 has the brightness of its surface and shows
    /// its size, wherever it has been moved and however it is scaled.
    #[test]
    fn a_ball_of_fire_is_known_as_a_ball() {
        let (n, h) = (41, 0.125);
        let at = |i: usize| i as f32 * h - 2.5;
        let v = (0..n * n * n).map(|i| if v3(at(i % n), at(i / n % n), at(i / n / n)).len() < 2.0 { 1.0 } else { 0.0 }).collect();
        let ball = Volume {
            inv: (Xf::translate(v3(10.0, 5.0, -3.0)) * Xf::scale(V3::splat(3.0))).inverse(),
            bounds: Aabb::new(V3::splat(-2.5), V3::splat(2.5)),
            density: Density::Lattice(Arc::new(Lattice::new(V3::splat(-2.5), h, [n; 3], v))),
            scatter: V3::ZERO,
            absorb: V3::splat(8.0),
            g: 0.0,
            emit: V3::splat(8.0 * 500.0),
        };
        let l = ball.glow(0.0).unwrap();
        let LightShape::Sphere { c, r } = l.shape else { panic!("{:?}", l.shape) };
        assert!((c - v3(10.0, 5.0, -3.0)).len() < 0.05, "at {c:?}");
        assert!((r / 6.0 - 1.0).abs() < 0.04, "radius {r}");
        assert!((l.emit.x / 500.0 - 1.0).abs() < 0.03, "{} cd/m^2", l.emit.x);
        assert!(Volume { emit: V3::ZERO, ..ball }.glow(0.0).is_none());
    }
}
