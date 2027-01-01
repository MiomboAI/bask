//! How the rays beside a ray run.
//!
//! A narrow bundle is its central ray and four differentials: how origin and
//! direction change one standard deviation away in each of four ways, two
//! across the place they start from and two across the directions. They follow
//! every mirror and lens exactly to first order (Igehy 1999), so the central
//! ray knows the shape of the bundle wherever it goes.
//!
//! The colours of a ray part in the same way, so blue light is one more such
//! neighbour of red light (`Hues`), only that it is made where the ray is bent.

use em_base::{Fx8, V3x8, V3};
use std::f32::consts::PI;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Neighbours lie around a ray as the kernel `3 / (pi c) (1 - e / c)^2` does,
/// `e` the squared distance in standard deviations and `c` the largest there
/// is. Its variance is one along every axis.
pub const REACH: f32 = 8.0;
/// The kernel at its middle.
pub const PEAK: f32 = 3.0 / (PI * REACH);

/// A number, or eight side by side.
pub trait Scalar: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> + Div<Output = Self> + Neg<Output = Self> {
    fn of(x: f32) -> Self;
}

/// The same for vectors.
pub trait Vector: Copy + Add<Output = Self> + Mul<Self::Scalar, Output = Self> {
    type Scalar: Scalar;
    fn dot(self, o: Self) -> Self::Scalar;
}

impl Scalar for f32 {
    #[inline(always)]
    fn of(x: f32) -> f32 {
        x
    }
}

impl Scalar for Fx8 {
    #[inline(always)]
    fn of(x: f32) -> Fx8 {
        Fx8::splat(x)
    }
}

impl Vector for V3 {
    type Scalar = f32;
    #[inline(always)]
    fn dot(self, o: V3) -> f32 {
        self.dot(o)
    }
}

impl Vector for V3x8 {
    type Scalar = Fx8;
    #[inline(always)]
    fn dot(self, o: V3x8) -> Fx8 {
        self.dot(o)
    }
}

#[derive(Copy, Clone)]
pub struct Neighbours<V, const N: usize = 4> {
    /// Change of the origin and of the direction.
    pub dp: [V; N],
    pub dd: [V; N],
}

/// How blue light runs beside red, for bodies described for yellow light.
pub type Hues<V> = Neighbours<V, 1>;

/// Spectral bands across visible sunlight, from red (~630 nm) through amber,
/// green and cyan (~495 nm) to blue (~455 nm): offset in units of `(n_F - n_C)`
/// against yellow (matching measured water: n ≈ 1.3315 at 656 nm, 1.3334 at
/// 588 nm, 1.3375 at 486 nm, 1.3407 at 434 nm), standard deviation within the
/// band, and each band's share of the three picture channels (summing to one).
pub const SPECTRUM: [(f32, f32, [f32; 3]); 5] = [
    (-0.218, 0.080, [0.5570, 0.0341, 0.0000]),
    (0.027, 0.076, [0.3887, 0.2666, 0.0008]),
    (0.300, 0.082, [0.0523, 0.4330, 0.0551]),
    (0.610, 0.096, [0.0020, 0.2227, 0.3709]),
    (0.991, 0.145, [0.0000, 0.0436, 0.5732]),
];

/// Shading normal at a point and how it changes along the surface: for a step
/// `v` by the sum of `slope * v.dot(way)`.
#[derive(Copy, Clone)]
pub struct Curve<V> {
    pub n: V,
    pub ways: [V; 2],
    pub slopes: [V; 2],
}

impl<V: Vector> Curve<V> {
    #[inline(always)]
    fn along(&self, step: V) -> V {
        self.slopes[0] * step.dot(self.ways[0]) + self.slopes[1] * step.dot(self.ways[1])
    }
}

impl Curve<V3x8> {
    /// Eight curves at the points `at`, each bent only as much as it can be
    /// trusted to be. Ripples bend sharply, but to and fro: what follows from
    /// the bend alone leads far beyond what is there. So each asks those of
    /// the others that lie on the same `item`, less than the square root of
    /// `reach` away, how much their normals differ from its own, and sets that
    /// against how much it says they would.
    #[inline(always)]
    pub fn trusted(self, at: V3x8, item: Fx8, reach: Fx8) -> Self {
        let (mut is, mut said) = (Fx8::splat(1e-12), Fx8::splat(1e-12));
        for k in 1..8 {
            let step = at.turned(k) - at;
            let near = step.len2().lt(reach) & item.turned(k).eq(item);
            is = is + near.select((self.n.turned(k) - self.n).len2(), Fx8::zero());
            said = said + near.select(self.along(step).len2(), Fx8::zero());
        }
        let trust = (is / said).min(Fx8::one());
        Curve { slopes: self.slopes.map(|v| v * trust), ..self }
    }
}

/// What a surface makes of a direction: so much of the direction itself and so
/// much of the normal, and by how much more of that with the cosine between
/// the two.
#[derive(Copy, Clone)]
pub struct Bend<S> {
    d: S,
    n: S,
    gain: S,
    /// How `d` and `n` change with the index of refraction, per part of itself by
    /// which the one behind is greater.
    hue: [S; 2],
}

impl<S: Scalar> Bend<S> {
    /// A mirror met at cosine `cos`, less than zero.
    #[inline(always)]
    pub fn mirror(cos: S) -> Bend<S> {
        let two = S::of(2.0);
        Bend { d: S::of(1.0), n: -(two * cos), gain: -two, hue: [S::of(0.0); 2] }
    }

    /// The way into something else, `near` the index of refraction before over
    /// that behind, `deep` the cosine there, less than zero as well.
    #[inline(always)]
    pub fn lens(near: S, cos: S, deep: S) -> Bend<S> {
        let turn = near * near * (S::of(1.0) - cos * cos) / deep;
        Bend { d: near, n: deep - near * cos, gain: near * near * cos / deep - near, hue: [-near, turn + near * cos] }
    }

    #[inline(always)]
    pub fn apply<V: Vector<Scalar = S>>(&self, d: V, n: V) -> V {
        d * self.d + n * self.n
    }
}

impl<V: Vector> Hues<V> {
    /// Leave a surface where the index of refraction behind it, over that before,
    /// is greater for blue light than for red by the part `parts` of itself.
    #[inline(always)]
    pub fn part(self, d: V, c: &Curve<V>, bend: &Bend<V::Scalar>, parts: V::Scalar) -> Self {
        let mut on = self.turn(d, c, bend);
        on.dd[0] = on.dd[0] + (d * bend.hue[0] + c.n * bend.hue[1]) * parts;
        on
    }
}

impl<V: Vector, const N: usize> Neighbours<V, N> {
    /// Travel `t` along `d` without meeting anything that matters.
    #[inline(always)]
    pub fn pass(&mut self, t: V::Scalar) {
        for (p, d) in self.dp.iter_mut().zip(&self.dd) {
            *p = *p + *d * t;
        }
    }

    /// Move origins along `d` onto the surface through the central one with
    /// normal `ng`, where `per` is -1 over the cosine between the two. Tells
    /// how much further that is for each.
    #[inline(always)]
    pub fn land(&mut self, d: V, ng: V, per: V::Scalar) -> [V::Scalar; N] {
        std::array::from_fn(|k| {
            let longer = self.dp[k].dot(ng) * per;
            self.dp[k] = self.dp[k] + d * longer;
            longer
        })
    }

    /// Leave a surface on which `d` turned into something else.
    #[inline(always)]
    pub fn turn(mut self, d: V, c: &Curve<V>, bend: &Bend<V::Scalar>) -> Self {
        for k in 0..N {
            let n = c.along(self.dp[k]);
            let turn = self.dd[k].dot(c.n) + d.dot(n);
            self.dd[k] = self.dd[k] * bend.d + n * bend.n + c.n * (bend.gain * turn);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::array::from_fn;

    /// Eight points along x on the curve with this normal and this slope of it,
    /// and what is left of their bend when they have asked each other.
    fn trust(normal: impl Fn(f32) -> V3, slope: impl Fn(f32) -> V3) -> [f32; 8] {
        let x: [f32; 8] = from_fn(|l| l as f32 * 0.7);
        let ways = [V3x8::splat(V3::X), V3x8::splat(V3::Z)];
        let slopes = [V3x8::from_lanes(|l| slope(x[l])), V3x8::zero()];
        let curve = Curve { n: V3x8::from_lanes(|l| normal(x[l])), ways, slopes };
        let at = V3x8::from_lanes(|l| V3::X * x[l]);
        let left = curve.trusted(at, Fx8::zero(), Fx8::splat(1e3)).slopes[0];
        from_fn(|l| left.lane(l).len() / slope(x[l]).len())
    }

    #[test]
    fn a_ball_is_trusted_and_ripples_are_not() {
        let ball = trust(|x| V3::new(x * 0.02, 1.0, 0.0), |_| V3::X * 0.02);
        assert!(ball.iter().all(|t| (t - 1.0).abs() < 1e-3), "{ball:?}");
        // Fifty to and fro between the first point and the last.
        let ripples = trust(|x| V3::new((x * 63.0).sin() * 0.05, 1.0, 0.0), |x| V3::X * ((x * 63.0).cos() * 0.05 * 63.0));
        assert!(ripples.iter().filter(|t| **t < 0.01).count() >= 6, "{ripples:?}");
    }
}
