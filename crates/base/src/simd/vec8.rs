//! Eight 3-vectors in structure-of-arrays form. Also used for linear RGB.

use super::*;
use crate::vec::V3;
use std::ops::*;

#[derive(Copy, Clone, Debug)]
pub struct V3x8 {
    pub x: Fx8,
    pub y: Fx8,
    pub z: Fx8,
}

macro_rules! vbin {
    ($($tr:ident $f:ident $op:tt),*) => {$(
        impl $tr for V3x8 {
            type Output = V3x8;
            #[inline(always)]
            fn $f(self, o: V3x8) -> V3x8 {
                V3x8 { x: self.x $op o.x, y: self.y $op o.y, z: self.z $op o.z }
            }
        }
        impl $tr<Fx8> for V3x8 {
            type Output = V3x8;
            #[inline(always)]
            fn $f(self, o: Fx8) -> V3x8 {
                V3x8 { x: self.x $op o, y: self.y $op o, z: self.z $op o }
            }
        }
        impl $tr<f32> for V3x8 {
            type Output = V3x8;
            #[inline(always)]
            fn $f(self, o: f32) -> V3x8 {
                self $op Fx8::splat(o)
            }
        }
    )*};
}
vbin!(Add add +, Sub sub -, Mul mul *, Div div /);

impl AddAssign for V3x8 {
    #[inline(always)]
    fn add_assign(&mut self, o: V3x8) {
        *self = *self + o;
    }
}

impl Neg for V3x8 {
    type Output = V3x8;
    #[inline(always)]
    fn neg(self) -> V3x8 {
        V3x8 { x: -self.x, y: -self.y, z: -self.z }
    }
}

impl V3x8 {
    #[inline(always)]
    pub fn new(x: Fx8, y: Fx8, z: Fx8) -> Self {
        V3x8 { x, y, z }
    }
    #[inline(always)]
    pub fn splat(v: V3) -> Self {
        V3x8 { x: Fx8::splat(v.x), y: Fx8::splat(v.y), z: Fx8::splat(v.z) }
    }
    #[inline(always)]
    pub fn gray(v: Fx8) -> Self {
        V3x8 { x: v, y: v, z: v }
    }
    #[inline(always)]
    pub fn zero() -> Self {
        Self::gray(Fx8::zero())
    }
    /// Lane `l` gets what lane `l + k` has, round and round.
    #[inline(always)]
    pub fn turned(self, k: usize) -> Self {
        V3x8 { x: self.x.turned(k), y: self.y.turned(k), z: self.z.turned(k) }
    }
    #[inline(always)]
    pub fn one() -> Self {
        Self::gray(Fx8::one())
    }
    #[inline(always)]
    pub fn dot(self, o: Self) -> Fx8 {
        self.x.mul_add(o.x, self.y.mul_add(o.y, self.z * o.z))
    }
    #[inline(always)]
    pub fn cross(self, o: Self) -> Self {
        V3x8 {
            x: self.y.mul_sub(o.z, self.z * o.y),
            y: self.z.mul_sub(o.x, self.x * o.z),
            z: self.x.mul_sub(o.y, self.y * o.x),
        }
    }
    #[inline(always)]
    pub fn len2(self) -> Fx8 {
        self.dot(self)
    }
    #[inline(always)]
    pub fn len(self) -> Fx8 {
        self.len2().sqrt()
    }
    /// Unit vector; the zero vector maps to itself.
    #[inline(always)]
    pub fn norm(self) -> Self {
        self * self.len2().max(Fx8::splat(1e-30)).sqrt().recip()
    }
    /// `self + d * t`
    #[inline(always)]
    pub fn madd(self, d: Self, t: Fx8) -> Self {
        V3x8 { x: d.x.mul_add(t, self.x), y: d.y.mul_add(t, self.y), z: d.z.mul_add(t, self.z) }
    }
    #[inline(always)]
    pub fn reflect(self, n: Self) -> Self {
        n * (self.dot(n) * 2.0) - self
    }
    #[inline(always)]
    pub fn select(m: Mx8, a: Self, b: Self) -> Self {
        V3x8 { x: m.select(a.x, b.x), y: m.select(a.y, b.y), z: m.select(a.z, b.z) }
    }
    #[inline(always)]
    pub fn mix(a: Self, b: Self, t: Fx8) -> Self {
        a + (b - a) * t
    }
    #[inline(always)]
    pub fn min(self, o: Self) -> Self {
        V3x8 { x: self.x.min(o.x), y: self.y.min(o.y), z: self.z.min(o.z) }
    }
    #[inline(always)]
    pub fn max(self, o: Self) -> Self {
        V3x8 { x: self.x.max(o.x), y: self.y.max(o.y), z: self.z.max(o.z) }
    }
    #[inline(always)]
    pub fn abs(self) -> Self {
        Self::new(self.x.abs(), self.y.abs(), self.z.abs())
    }
    #[inline(always)]
    pub fn max_comp(self) -> Fx8 {
        self.x.max(self.y).max(self.z)
    }
    /// Rec.709 luminance.
    #[inline(always)]
    pub fn luma(self) -> Fx8 {
        self.x.mul_add(Fx8::splat(0.2126), self.y.mul_add(Fx8::splat(0.7152), self.z * 0.0722))
    }
    #[inline(always)]
    pub fn exp(self) -> Self {
        V3x8 { x: self.x.exp(), y: self.y.exp(), z: self.z.exp() }
    }
    #[inline(always)]
    pub fn lane(self, i: usize) -> V3 {
        V3::new(self.x.lane(i), self.y.lane(i), self.z.lane(i))
    }
    #[inline(always)]
    pub fn to_lanes(self) -> [V3; 8] {
        let (x, y, z) = (self.x.to_array(), self.y.to_array(), self.z.to_array());
        std::array::from_fn(|i| V3::new(x[i], y[i], z[i]))
    }
    /// `s[i[l]]` in lane `l`; indices must be in range.
    #[inline(always)]
    pub fn load_at(s: &[V3], i: &[u32; 8]) -> Self {
        let [x, y, z] = load3_at(s, i);
        V3x8 { x, y, z }
    }
    /// `s[i[l]] = self` for the lanes set in `lanes`.
    #[inline(always)]
    pub fn store_at(self, s: &mut [V3], i: &[u32; 8], lanes: Mx8) {
        store3_at([self.x, self.y, self.z], s, i, lanes.bits())
    }
    #[inline(always)]
    pub fn from_lanes(f: impl Fn(usize) -> V3) -> Self {
        let mut a = [[0.0f32; 8]; 3];
        for i in 0..8 {
            let v = f(i);
            a[0][i] = v.x;
            a[1][i] = v.y;
            a[2][i] = v.z;
        }
        V3x8 { x: Fx8::from_array(a[0]), y: Fx8::from_array(a[1]), z: Fx8::from_array(a[2]) }
    }
    /// Two unit vectors completing a right-handed frame around unit `self`
    /// (Duff et al. 2017).
    #[inline(always)]
    pub fn basis(self) -> (Self, Self) {
        let s = Fx8::one().copysign(self.z);
        let a = -(s + self.z).recip();
        let b = self.x * self.y * a;
        (
            V3x8 { x: (s * self.x * self.x).mul_add(a, Fx8::one()), y: s * b, z: -(s * self.x) },
            V3x8 { x: b, y: (self.y * self.y).mul_add(a, s), z: -self.y },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_turn_round() {
        let x = Fx8::from_array(std::array::from_fn(|l| l as f32));
        let v = V3x8::new(x, x * 2.0, x * 3.0);
        for k in 0..8 {
            for l in 0..8 {
                let from = (l + k) % 8;
                assert_eq!(v.turned(k).lane(l), v.lane(from), "{k} {l}");
            }
        }
    }
}
