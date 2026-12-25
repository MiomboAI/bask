//! How the rays beside a ray run.
//!
//! A narrow bundle is its central ray and four differentials: how origin and
//! direction change one standard deviation away in each of four ways, two
//! across the place they start from and two across the directions. They follow
//! every mirror and lens exactly to first order (Igehy 1999), so the central
//! ray knows the shape of the bundle wherever it goes.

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
pub struct Neighbours<V> {
    /// Change of the origin and of the direction.
    pub dp: [V; 4],
    pub dd: [V; 4],
}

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

/// What a surface makes of a direction: so much of the direction itself and so
/// much of the normal, and by how much more of that with the cosine between
/// the two.
#[derive(Copy, Clone)]
pub struct Bend<S> {
    d: S,
    n: S,
    gain: S,
}

impl<S: Scalar> Bend<S> {
    /// A mirror met at cosine `cos`, less than zero.
    #[inline(always)]
    pub fn mirror(cos: S) -> Bend<S> {
        let two = S::of(2.0);
        Bend { d: S::of(1.0), n: -(two * cos), gain: -two }
    }

    /// The way into something else, `near` the index of refraction before over
    /// that behind, `deep` the cosine there, less than zero as well.
    #[inline(always)]
    pub fn lens(near: S, cos: S, deep: S) -> Bend<S> {
        Bend { d: near, n: deep - near * cos, gain: near * near * cos / deep - near }
    }

    #[inline(always)]
    pub fn apply<V: Vector<Scalar = S>>(&self, d: V, n: V) -> V {
        d * self.d + n * self.n
    }
}

impl<V: Vector> Neighbours<V> {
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
    pub fn land(&mut self, d: V, ng: V, per: V::Scalar) -> [V::Scalar; 4] {
        std::array::from_fn(|k| {
            let longer = self.dp[k].dot(ng) * per;
            self.dp[k] = self.dp[k] + d * longer;
            longer
        })
    }

    /// Leave a surface on which `d` turned into something else.
    #[inline(always)]
    pub fn turn(mut self, d: V, c: &Curve<V>, bend: &Bend<V::Scalar>) -> Self {
        for k in 0..4 {
            let n = c.along(self.dp[k]);
            let turn = self.dd[k].dot(c.n) + d.dot(n);
            self.dd[k] = self.dd[k] * bend.d + n * bend.n + c.n * (bend.gain * turn);
        }
        self
    }
}
