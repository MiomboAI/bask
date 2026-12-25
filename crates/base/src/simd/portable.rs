//! Array backend for the 8-wide types, used where AVX2 is not available.
//! Loops are fixed-length so the compiler turns them into NEON/SSE.

use std::array::from_fn;
use std::ops::*;

#[derive(Copy, Clone)]
#[repr(C, align(32))]
pub struct Fx8(pub [f32; 8]);

#[derive(Copy, Clone)]
#[repr(C, align(32))]
pub struct Ix8(pub [i32; 8]);

#[derive(Copy, Clone)]
#[repr(C, align(32))]
pub struct Mx8(pub [bool; 8]);

macro_rules! bin {
    ($t:ty, $tr:ident, $f:ident, |$a:ident, $b:ident| $e:expr) => {
        impl $tr for $t {
            type Output = $t;
            #[inline(always)]
            fn $f(self, o: $t) -> $t {
                Self(from_fn(|i| {
                    let ($a, $b) = (self.0[i], o.0[i]);
                    $e
                }))
            }
        }
    };
}
bin!(Fx8, Add, add, |a, b| a + b);
bin!(Fx8, Sub, sub, |a, b| a - b);
bin!(Fx8, Mul, mul, |a, b| a * b);
bin!(Fx8, Div, div, |a, b| a / b);
bin!(Ix8, Add, add, |a, b| a.wrapping_add(b));
bin!(Ix8, Sub, sub, |a, b| a.wrapping_sub(b));
bin!(Ix8, Mul, mul, |a, b| a.wrapping_mul(b));
bin!(Ix8, BitAnd, bitand, |a, b| a & b);
bin!(Ix8, BitOr, bitor, |a, b| a | b);
bin!(Ix8, BitXor, bitxor, |a, b| a ^ b);
bin!(Mx8, BitAnd, bitand, |a, b| a & b);
bin!(Mx8, BitOr, bitor, |a, b| a | b);
bin!(Mx8, BitXor, bitxor, |a, b| a ^ b);

impl Not for Mx8 {
    type Output = Mx8;
    #[inline(always)]
    fn not(self) -> Mx8 {
        Mx8(self.0.map(|b| !b))
    }
}

impl Neg for Fx8 {
    type Output = Fx8;
    #[inline(always)]
    fn neg(self) -> Fx8 {
        Fx8(self.0.map(|a| -a))
    }
}

impl Fx8 {
    #[inline(always)]
    pub fn splat(v: f32) -> Self {
        Fx8([v; 8])
    }
    #[inline(always)]
    pub fn from_array(a: [f32; 8]) -> Self {
        Fx8(a)
    }
    #[inline(always)]
    pub fn to_array(self) -> [f32; 8] {
        self.0
    }
    #[inline(always)]
    pub fn load(s: &[f32]) -> Self {
        Fx8(s[..8].try_into().unwrap())
    }
    #[inline(always)]
    pub fn store(self, s: &mut [f32]) {
        s[..8].copy_from_slice(&self.0)
    }
    /// `s[i[k]]` per lane. Indices are clamped to the slice, so this is safe.
    #[inline(always)]
    pub fn gather(s: &[f32], i: Ix8) -> Self {
        let hi = s.len() - 1;
        Fx8(i.0.map(|k| s[(k as u32 as usize).min(hi)]))
    }
    /// `self * a + b`
    #[inline(always)]
    pub fn mul_add(self, a: Self, b: Self) -> Self {
        Fx8(from_fn(|i| self.0[i].mul_add(a.0[i], b.0[i])))
    }
    /// `self * a - b`
    #[inline(always)]
    pub fn mul_sub(self, a: Self, b: Self) -> Self {
        Fx8(from_fn(|i| self.0[i].mul_add(a.0[i], -b.0[i])))
    }
    // min/max follow x86 semantics: the second operand wins on NaN.
    #[inline(always)]
    pub fn min(self, o: Self) -> Self {
        Fx8(from_fn(|i| if self.0[i] < o.0[i] { self.0[i] } else { o.0[i] }))
    }
    #[inline(always)]
    pub fn max(self, o: Self) -> Self {
        Fx8(from_fn(|i| if self.0[i] > o.0[i] { self.0[i] } else { o.0[i] }))
    }
    #[inline(always)]
    pub fn sqrt(self) -> Self {
        Fx8(self.0.map(f32::sqrt))
    }
    #[inline(always)]
    pub fn floor(self) -> Self {
        Fx8(self.0.map(f32::floor))
    }
    #[inline(always)]
    pub fn round(self) -> Self {
        Fx8(self.0.map(f32::round_ties_even))
    }
    #[inline(always)]
    pub fn abs(self) -> Self {
        Fx8(self.0.map(f32::abs))
    }
    /// Magnitude of `self`, sign of `s`.
    #[inline(always)]
    pub fn copysign(self, s: Self) -> Self {
        Fx8(from_fn(|i| self.0[i].copysign(s.0[i])))
    }
    #[inline(always)]
    pub fn lt(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| self.0[i] < o.0[i]))
    }
    #[inline(always)]
    pub fn le(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| self.0[i] <= o.0[i]))
    }
    #[inline(always)]
    pub fn eq(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| self.0[i] == o.0[i]))
    }
    /// Truncate toward zero.
    #[inline(always)]
    pub fn to_int(self) -> Ix8 {
        Ix8(self.0.map(|a| a as i32))
    }
    #[inline(always)]
    pub fn to_bits(self) -> Ix8 {
        Ix8(self.0.map(|a| a.to_bits() as i32))
    }
}

impl Ix8 {
    #[inline(always)]
    pub fn splat(v: i32) -> Self {
        Ix8([v; 8])
    }
    #[inline(always)]
    pub fn from_array(a: [i32; 8]) -> Self {
        Ix8(a)
    }
    #[inline(always)]
    pub fn to_array(self) -> [i32; 8] {
        self.0
    }
    #[inline(always)]
    pub fn load(s: &[u32]) -> Self {
        Ix8(from_fn(|i| s[i] as i32))
    }
    #[inline(always)]
    pub fn store(self, s: &mut [u32]) {
        for i in 0..8 {
            s[i] = self.0[i] as u32;
        }
    }
    #[inline(always)]
    pub fn gather(s: &[u32], i: Ix8) -> Self {
        let hi = s.len() - 1;
        Ix8(i.0.map(|k| s[(k as u32 as usize).min(hi)] as i32))
    }
    #[inline(always)]
    pub fn shl<const N: i32>(self) -> Self {
        Ix8(self.0.map(|a| ((a as u32) << N) as i32))
    }
    /// Logical shift right.
    #[inline(always)]
    pub fn shr<const N: i32>(self) -> Self {
        Ix8(self.0.map(|a| ((a as u32) >> N) as i32))
    }
    #[inline(always)]
    pub fn eq(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| self.0[i] == o.0[i]))
    }
    /// Signed greater-than.
    #[inline(always)]
    pub fn gt(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| self.0[i] > o.0[i]))
    }
    /// Signed integer to float.
    #[inline(always)]
    pub fn to_float(self) -> Fx8 {
        Fx8(self.0.map(|a| a as f32))
    }
    #[inline(always)]
    pub fn from_bits(self) -> Fx8 {
        Fx8(self.0.map(|a| f32::from_bits(a as u32)))
    }
    #[inline(always)]
    pub fn reverse_bits(self) -> Self {
        Ix8(self.0.map(i32::reverse_bits))
    }
}

impl Mx8 {
    #[inline(always)]
    pub fn splat(b: bool) -> Self {
        Mx8([b; 8])
    }
    /// Lanes `0..n` set.
    #[inline(always)]
    pub fn first(n: usize) -> Self {
        Mx8(from_fn(|i| i < n))
    }
    /// One bit per lane, lane 0 in bit 0.
    #[inline(always)]
    pub fn bits(self) -> u32 {
        (0..8).fold(0, |m, i| m | (self.0[i] as u32) << i)
    }
    #[inline(always)]
    pub fn any(self) -> bool {
        self.bits() != 0
    }
    #[inline(always)]
    pub fn all(self) -> bool {
        self.bits() == 255
    }
    #[inline(always)]
    pub fn select(self, a: Fx8, b: Fx8) -> Fx8 {
        Fx8(from_fn(|i| if self.0[i] { a.0[i] } else { b.0[i] }))
    }
    #[inline(always)]
    pub fn select_int(self, a: Ix8, b: Ix8) -> Ix8 {
        Ix8(from_fn(|i| if self.0[i] { a.0[i] } else { b.0[i] }))
    }
}
