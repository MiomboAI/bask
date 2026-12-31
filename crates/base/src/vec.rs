//! Scalar 3-vectors, affine transforms and boxes.

use std::ops::*;

#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[repr(C)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[inline(always)]
pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

macro_rules! vbin {
    ($($tr:ident $f:ident $op:tt),*) => {$(
        impl $tr for V3 {
            type Output = V3;
            #[inline(always)]
            fn $f(self, o: V3) -> V3 { v3(self.x $op o.x, self.y $op o.y, self.z $op o.z) }
        }
        impl $tr<f32> for V3 {
            type Output = V3;
            #[inline(always)]
            fn $f(self, o: f32) -> V3 { v3(self.x $op o, self.y $op o, self.z $op o) }
        }
    )*};
}
vbin!(Add add +, Sub sub -, Mul mul *, Div div /);

impl Neg for V3 {
    type Output = V3;
    #[inline(always)]
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}
impl AddAssign for V3 {
    #[inline(always)]
    fn add_assign(&mut self, o: V3) {
        *self = *self + o;
    }
}
impl SubAssign for V3 {
    #[inline(always)]
    fn sub_assign(&mut self, o: V3) {
        *self = *self - o;
    }
}
impl MulAssign<f32> for V3 {
    #[inline(always)]
    fn mul_assign(&mut self, o: f32) {
        *self = *self * o;
    }
}
impl Index<usize> for V3 {
    type Output = f32;
    #[inline(always)]
    fn index(&self, i: usize) -> &f32 {
        match i {
            0 => &self.x,
            1 => &self.y,
            _ => &self.z,
        }
    }
}
impl IndexMut<usize> for V3 {
    #[inline(always)]
    fn index_mut(&mut self, i: usize) -> &mut f32 {
        match i {
            0 => &mut self.x,
            1 => &mut self.y,
            _ => &mut self.z,
        }
    }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
    pub const ONE: V3 = v3(1.0, 1.0, 1.0);
    pub const X: V3 = v3(1.0, 0.0, 0.0);
    pub const Y: V3 = v3(0.0, 1.0, 0.0);
    pub const Z: V3 = v3(0.0, 0.0, 1.0);
    /// What red, green and blue count for in Rec.709 luminance.
    pub const LUMA: V3 = v3(0.2126, 0.7152, 0.0722);

    #[inline(always)]
    pub const fn new(x: f32, y: f32, z: f32) -> V3 {
        v3(x, y, z)
    }
    #[inline(always)]
    pub const fn splat(v: f32) -> V3 {
        v3(v, v, v)
    }
    #[inline(always)]
    pub fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    #[inline(always)]
    pub fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    #[inline(always)]
    pub fn len2(self) -> f32 {
        self.dot(self)
    }
    #[inline(always)]
    pub fn len(self) -> f32 {
        self.len2().sqrt()
    }
    /// Unit vector; the zero vector maps to itself.
    #[inline(always)]
    pub fn norm(self) -> V3 {
        self / self.len2().max(1e-30).sqrt()
    }
    #[inline(always)]
    pub fn min(self, o: V3) -> V3 {
        v3(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }
    #[inline(always)]
    pub fn max(self, o: V3) -> V3 {
        v3(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
    #[inline(always)]
    pub fn max_comp(self) -> f32 {
        self.x.max(self.y).max(self.z)
    }
    #[inline(always)]
    pub fn mix(self, o: V3, t: f32) -> V3 {
        self + (o - self) * t
    }
    pub fn map(self, f: impl Fn(f32) -> f32) -> V3 {
        v3(f(self.x), f(self.y), f(self.z))
    }
    /// Rec.709 luminance.
    #[inline(always)]
    pub fn luma(self) -> f32 {
        self.dot(V3::LUMA)
    }
    /// How much light stands out as: pure blue has next to no luminance and yet
    /// is plain to see.
    #[inline(always)]
    pub fn strength(self) -> f32 {
        self.luma().max((self.x + self.y + self.z) * (1.0 / 3.0))
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
    /// Two unit vectors completing a right-handed frame around unit `self`.
    pub fn basis(self) -> (V3, V3) {
        let s = 1.0f32.copysign(self.z);
        let a = -1.0 / (s + self.z);
        let b = self.x * self.y * a;
        (v3(1.0 + s * self.x * self.x * a, s * b, -s * self.x), v3(b, s + self.y * self.y * a, -self.y))
    }
}

/// Affine transform stored as three basis columns and an origin.
#[derive(Copy, Clone, Debug, PartialEq)]
#[repr(C)]
pub struct Xf {
    pub x: V3,
    pub y: V3,
    pub z: V3,
    pub o: V3,
}

impl Default for Xf {
    fn default() -> Self {
        Xf::ID
    }
}

impl Mul for Xf {
    type Output = Xf;
    /// `(a * b).point(p) == a.point(b.point(p))`
    fn mul(self, b: Xf) -> Xf {
        Xf { x: self.vector(b.x), y: self.vector(b.y), z: self.vector(b.z), o: self.point(b.o) }
    }
}

impl Xf {
    pub const ID: Xf = Xf { x: V3::X, y: V3::Y, z: V3::Z, o: V3::ZERO };

    pub fn translate(o: V3) -> Xf {
        Xf { o, ..Xf::ID }
    }
    pub fn scale(s: V3) -> Xf {
        Xf { x: V3::X * s.x, y: V3::Y * s.y, z: V3::Z * s.z, o: V3::ZERO }
    }
    /// Right-handed rotation by `a` radians about unit `axis`.
    pub fn rotate(axis: V3, a: f32) -> Xf {
        let (s, c) = a.sin_cos();
        let r = |v: V3| v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c));
        Xf { x: r(V3::X), y: r(V3::Y), z: r(V3::Z), o: V3::ZERO }
    }
    /// Camera-style frame at `eye`: -z looks at `to`, y is as close to `up` as possible.
    pub fn look_at(eye: V3, to: V3, up: V3) -> Xf {
        let z = (eye - to).norm();
        let mut x = up.cross(z);
        if x.len2() < 1e-8 {
            x = V3::X;
        }
        let x = x.norm();
        Xf { x, y: z.cross(x), z, o: eye }
    }
    #[inline(always)]
    pub fn point(&self, p: V3) -> V3 {
        self.x * p.x + self.y * p.y + self.z * p.z + self.o
    }
    #[inline(always)]
    pub fn vector(&self, v: V3) -> V3 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }
    /// Transform a normal; `self` must be the *inverse* of the object transform.
    #[inline(always)]
    pub fn normal_by_inverse(&self, n: V3) -> V3 {
        v3(self.x.dot(n), self.y.dot(n), self.z.dot(n))
    }
    /// Is it anywhere, and as large as one can say?
    pub fn is_finite(&self) -> bool {
        [self.x, self.y, self.z, self.o].iter().all(|v| v.is_finite())
    }
    pub fn det(&self) -> f32 {
        self.x.dot(self.y.cross(self.z))
    }
    pub fn inverse(&self) -> Xf {
        let d = 1.0 / self.det();
        let (r0, r1, r2) = (self.y.cross(self.z) * d, self.z.cross(self.x) * d, self.x.cross(self.y) * d);
        let x = v3(r0.x, r1.x, r2.x);
        let y = v3(r0.y, r1.y, r2.y);
        let z = v3(r0.z, r1.z, r2.z);
        let o = -(x * self.o.x + y * self.o.y + z * self.o.z);
        Xf { x, y, z, o }
    }
    /// The outer axis each of its own lies along, as near as an exchange of
    /// axes comes to it.
    pub fn axes(&self) -> [usize; 3] {
        const ORDERS: [[usize; 3]; 6] = [[1, 2, 0], [2, 0, 1], [0, 2, 1], [2, 1, 0], [1, 0, 2], [0, 1, 2]];
        let own = [self.x, self.y, self.z].map(|v| v.norm());
        let fit = |to: &[usize; 3]| (0..3).map(|k| own[k][to[k]].abs()).sum::<f32>();
        ORDERS.into_iter().max_by(|a, b| fit(a).total_cmp(&fit(b))).unwrap()
    }
    /// Component-wise blend: exact for translation, good for the small
    /// rotations that happen inside one shutter interval.
    pub fn lerp(&self, b: &Xf, t: f32) -> Xf {
        Xf { x: self.x.mix(b.x, t), y: self.y.mix(b.y, t), z: self.z.mix(b.z, t), o: self.o.mix(b.o, t) }
    }
    /// Cube root of the volume change: the typical length scale factor.
    pub fn mean_scale(&self) -> f32 {
        self.det().abs().cbrt()
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Aabb {
    pub lo: V3,
    pub hi: V3,
}

impl Default for Aabb {
    fn default() -> Self {
        Aabb::EMPTY
    }
}

impl Aabb {
    pub const EMPTY: Aabb = Aabb { lo: V3::splat(f32::INFINITY), hi: V3::splat(f32::NEG_INFINITY) };

    pub fn new(lo: V3, hi: V3) -> Aabb {
        Aabb { lo, hi }
    }
    pub fn is_empty(&self) -> bool {
        self.lo.x > self.hi.x
    }
    #[inline(always)]
    pub fn grow(&mut self, p: V3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }
    #[inline(always)]
    pub fn union(&self, o: &Aabb) -> Aabb {
        Aabb { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) }
    }
    pub fn moved(&self, by: V3) -> Aabb {
        Aabb { lo: self.lo + by, hi: self.hi + by }
    }
    /// Whether the point is inside.
    pub fn holds(&self, p: V3) -> bool {
        (0..3).all(|k| (self.lo[k]..=self.hi[k]).contains(&p[k]))
    }
    /// Whether the two overlap.
    pub fn meets(&self, o: &Aabb) -> bool {
        self.lo.x < o.hi.x && o.lo.x < self.hi.x && self.lo.y < o.hi.y && o.lo.y < self.hi.y && self.lo.z < o.hi.z && o.lo.z < self.hi.z
    }
    pub fn center(&self) -> V3 {
        (self.lo + self.hi) * 0.5
    }
    pub fn size(&self) -> V3 {
        self.hi - self.lo
    }
    /// Half the surface area, the quantity SAH builders compare.
    #[inline(always)]
    pub fn half_area(&self) -> f32 {
        let d = self.hi - self.lo;
        if d.x < 0.0 {
            0.0
        } else {
            d.x * d.y + d.y * d.z + d.z * d.x
        }
    }
    /// Distances from `o` along `d` between which a line is inside. Outside
    /// altogether if the first is larger.
    pub fn span(&self, o: V3, d: V3) -> (f32, f32) {
        let inv = d.map(|d| 1.0 / d);
        let (a, b) = ((self.lo - o) * inv, (self.hi - o) * inv);
        let far = a.max(b);
        (a.min(b).max_comp(), far.x.min(far.y).min(far.z))
    }
    pub fn corners(&self) -> [V3; 8] {
        std::array::from_fn(|i| {
            v3(
                if i & 1 == 0 { self.lo.x } else { self.hi.x },
                if i & 2 == 0 { self.lo.y } else { self.hi.y },
                if i & 4 == 0 { self.lo.z } else { self.hi.z },
            )
        })
    }
    pub fn transformed(&self, m: &Xf) -> Aabb {
        let mut b = Aabb::EMPTY;
        if !self.is_empty() {
            for c in self.corners() {
                b.grow(m.point(c));
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_round_trips() {
        let m = Xf::translate(v3(1.0, -2.0, 3.0))
            * Xf::rotate(v3(1.0, 2.0, -0.5).norm(), 0.7)
            * Xf::scale(v3(2.0, 0.5, 1.5));
        let p = v3(0.3, 4.0, -7.0);
        assert!((m.inverse().point(m.point(p)) - p).len() < 1e-4);
        let n = m.inverse().normal_by_inverse(V3::Z);
        assert!(n.dot(m.vector(V3::X)).abs() < 1e-5 && n.dot(m.vector(V3::Y)).abs() < 1e-5);
    }

    #[test]
    fn basis_is_orthonormal() {
        for n in [V3::Z, -V3::Z, v3(0.3, -0.8, 0.1).norm(), v3(-1.0, 1.0, -1.0).norm()] {
            let (a, b) = n.basis();
            assert!((a.cross(b) - n).len() < 1e-5);
        }
    }
}
