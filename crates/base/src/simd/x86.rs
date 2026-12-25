//! AVX2 + FMA backend for the 8-wide types. Same API as `portable.rs`.

use std::arch::x86_64::*;
use std::ops::*;

#[derive(Copy, Clone)]
#[repr(transparent)]
pub struct Fx8(pub __m256);

#[derive(Copy, Clone)]
#[repr(transparent)]
pub struct Ix8(pub __m256i);

/// Lane mask: every lane is all ones or all zeros.
#[derive(Copy, Clone)]
#[repr(transparent)]
pub struct Mx8(pub __m256);

macro_rules! bin {
    ($t:ty, $tr:ident, $f:ident, $i:ident) => {
        impl $tr for $t {
            type Output = $t;
            #[inline(always)]
            fn $f(self, o: $t) -> $t {
                unsafe { Self($i(self.0, o.0)) }
            }
        }
    };
}
bin!(Fx8, Add, add, _mm256_add_ps);
bin!(Fx8, Sub, sub, _mm256_sub_ps);
bin!(Fx8, Mul, mul, _mm256_mul_ps);
bin!(Fx8, Div, div, _mm256_div_ps);
bin!(Ix8, Add, add, _mm256_add_epi32);
bin!(Ix8, Sub, sub, _mm256_sub_epi32);
bin!(Ix8, Mul, mul, _mm256_mullo_epi32);
bin!(Ix8, BitAnd, bitand, _mm256_and_si256);
bin!(Ix8, BitOr, bitor, _mm256_or_si256);
bin!(Ix8, BitXor, bitxor, _mm256_xor_si256);
bin!(Mx8, BitAnd, bitand, _mm256_and_ps);
bin!(Mx8, BitOr, bitor, _mm256_or_ps);
bin!(Mx8, BitXor, bitxor, _mm256_xor_ps);

impl Not for Mx8 {
    type Output = Mx8;
    #[inline(always)]
    fn not(self) -> Mx8 {
        self ^ Mx8::splat(true)
    }
}

impl Neg for Fx8 {
    type Output = Fx8;
    #[inline(always)]
    fn neg(self) -> Fx8 {
        unsafe { Fx8(_mm256_xor_ps(self.0, _mm256_set1_ps(-0.0))) }
    }
}

impl Fx8 {
    #[inline(always)]
    pub fn splat(v: f32) -> Self {
        unsafe { Fx8(_mm256_set1_ps(v)) }
    }
    #[inline(always)]
    pub fn from_array(a: [f32; 8]) -> Self {
        unsafe { Fx8(_mm256_loadu_ps(a.as_ptr())) }
    }
    #[inline(always)]
    pub fn to_array(self) -> [f32; 8] {
        let mut a = [0.0; 8];
        unsafe { _mm256_storeu_ps(a.as_mut_ptr(), self.0) };
        a
    }
    #[inline(always)]
    pub fn load(s: &[f32]) -> Self {
        assert!(s.len() >= 8);
        unsafe { Fx8(_mm256_loadu_ps(s.as_ptr())) }
    }
    #[inline(always)]
    pub fn store(self, s: &mut [f32]) {
        assert!(s.len() >= 8);
        unsafe { _mm256_storeu_ps(s.as_mut_ptr(), self.0) }
    }
    /// `s[i[k]]` per lane. Indices are clamped to the slice, so this is safe.
    #[inline(always)]
    pub fn gather(s: &[f32], i: Ix8) -> Self {
        debug_assert!(!s.is_empty() && s.len() < i32::MAX as usize);
        unsafe {
            let hi = _mm256_set1_epi32(s.len() as i32 - 1);
            let i = _mm256_min_epu32(i.0, hi);
            Fx8(_mm256_i32gather_ps::<4>(s.as_ptr(), i))
        }
    }
    /// `self * a + b`
    #[inline(always)]
    pub fn mul_add(self, a: Self, b: Self) -> Self {
        unsafe { Fx8(_mm256_fmadd_ps(self.0, a.0, b.0)) }
    }
    /// `self * a - b`
    #[inline(always)]
    pub fn mul_sub(self, a: Self, b: Self) -> Self {
        unsafe { Fx8(_mm256_fmsub_ps(self.0, a.0, b.0)) }
    }
    #[inline(always)]
    pub fn min(self, o: Self) -> Self {
        unsafe { Fx8(_mm256_min_ps(self.0, o.0)) }
    }
    #[inline(always)]
    pub fn max(self, o: Self) -> Self {
        unsafe { Fx8(_mm256_max_ps(self.0, o.0)) }
    }
    #[inline(always)]
    pub fn sqrt(self) -> Self {
        unsafe { Fx8(_mm256_sqrt_ps(self.0)) }
    }
    #[inline(always)]
    pub fn floor(self) -> Self {
        unsafe { Fx8(_mm256_floor_ps(self.0)) }
    }
    #[inline(always)]
    pub fn round(self) -> Self {
        unsafe { Fx8(_mm256_round_ps::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(self.0)) }
    }
    #[inline(always)]
    pub fn abs(self) -> Self {
        unsafe { Fx8(_mm256_andnot_ps(_mm256_set1_ps(-0.0), self.0)) }
    }
    /// Magnitude of `self`, sign of `s`.
    #[inline(always)]
    pub fn copysign(self, s: Self) -> Self {
        unsafe {
            let m = _mm256_set1_ps(-0.0);
            Fx8(_mm256_or_ps(_mm256_andnot_ps(m, self.0), _mm256_and_ps(m, s.0)))
        }
    }
    #[inline(always)]
    pub fn lt(self, o: Self) -> Mx8 {
        unsafe { Mx8(_mm256_cmp_ps::<_CMP_LT_OQ>(self.0, o.0)) }
    }
    #[inline(always)]
    pub fn le(self, o: Self) -> Mx8 {
        unsafe { Mx8(_mm256_cmp_ps::<_CMP_LE_OQ>(self.0, o.0)) }
    }
    #[inline(always)]
    pub fn eq(self, o: Self) -> Mx8 {
        unsafe { Mx8(_mm256_cmp_ps::<_CMP_EQ_OQ>(self.0, o.0)) }
    }
    /// Truncate toward zero.
    #[inline(always)]
    pub fn to_int(self) -> Ix8 {
        unsafe { Ix8(_mm256_cvttps_epi32(self.0)) }
    }
    #[inline(always)]
    pub fn to_bits(self) -> Ix8 {
        unsafe { Ix8(_mm256_castps_si256(self.0)) }
    }
}

impl Ix8 {
    #[inline(always)]
    pub fn splat(v: i32) -> Self {
        unsafe { Ix8(_mm256_set1_epi32(v)) }
    }
    #[inline(always)]
    pub fn from_array(a: [i32; 8]) -> Self {
        unsafe { Ix8(_mm256_loadu_si256(a.as_ptr() as *const __m256i)) }
    }
    #[inline(always)]
    pub fn to_array(self) -> [i32; 8] {
        let mut a = [0; 8];
        unsafe { _mm256_storeu_si256(a.as_mut_ptr() as *mut __m256i, self.0) };
        a
    }
    #[inline(always)]
    pub fn load(s: &[u32]) -> Self {
        assert!(s.len() >= 8);
        unsafe { Ix8(_mm256_loadu_si256(s.as_ptr() as *const __m256i)) }
    }
    #[inline(always)]
    pub fn store(self, s: &mut [u32]) {
        assert!(s.len() >= 8);
        unsafe { _mm256_storeu_si256(s.as_mut_ptr() as *mut __m256i, self.0) }
    }
    #[inline(always)]
    pub fn gather(s: &[u32], i: Ix8) -> Self {
        debug_assert!(!s.is_empty() && s.len() < i32::MAX as usize);
        unsafe {
            let hi = _mm256_set1_epi32(s.len() as i32 - 1);
            let i = _mm256_min_epu32(i.0, hi);
            Ix8(_mm256_i32gather_epi32::<4>(s.as_ptr() as *const i32, i))
        }
    }
    #[inline(always)]
    pub fn shl<const N: i32>(self) -> Self {
        unsafe { Ix8(_mm256_slli_epi32::<N>(self.0)) }
    }
    /// Logical shift right.
    #[inline(always)]
    pub fn shr<const N: i32>(self) -> Self {
        unsafe { Ix8(_mm256_srli_epi32::<N>(self.0)) }
    }
    #[inline(always)]
    pub fn eq(self, o: Self) -> Mx8 {
        unsafe { Mx8(_mm256_castsi256_ps(_mm256_cmpeq_epi32(self.0, o.0))) }
    }
    /// Signed greater-than.
    #[inline(always)]
    pub fn gt(self, o: Self) -> Mx8 {
        unsafe { Mx8(_mm256_castsi256_ps(_mm256_cmpgt_epi32(self.0, o.0))) }
    }
    /// Signed integer to float.
    #[inline(always)]
    pub fn to_float(self) -> Fx8 {
        unsafe { Fx8(_mm256_cvtepi32_ps(self.0)) }
    }
    #[inline(always)]
    pub fn from_bits(self) -> Fx8 {
        unsafe { Fx8(_mm256_castsi256_ps(self.0)) }
    }
    #[inline(always)]
    pub fn reverse_bits(self) -> Self {
        unsafe {
            let bswap = _mm256_setr_epi8(
                3, 2, 1, 0, 7, 6, 5, 4, 11, 10, 9, 8, 15, 14, 13, 12, 3, 2, 1, 0, 7, 6, 5, 4, 11, 10, 9, 8, 15, 14, 13,
                12,
            );
            let lut = _mm256_setr_epi8(
                0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15, 0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7,
                15,
            );
            let m = _mm256_set1_epi8(0x0f);
            let v = _mm256_shuffle_epi8(self.0, bswap);
            let lo = _mm256_shuffle_epi8(lut, _mm256_and_si256(v, m));
            let hi = _mm256_shuffle_epi8(lut, _mm256_and_si256(_mm256_srli_epi16::<4>(v), m));
            Ix8(_mm256_or_si256(_mm256_slli_epi16::<4>(lo), hi))
        }
    }
}

impl Mx8 {
    #[inline(always)]
    pub fn splat(b: bool) -> Self {
        unsafe { Mx8(_mm256_castsi256_ps(_mm256_set1_epi32(if b { -1 } else { 0 }))) }
    }
    /// Lanes `0..n` set.
    #[inline(always)]
    pub fn first(n: usize) -> Self {
        Ix8::splat(n as i32).gt(Ix8::from_array([0, 1, 2, 3, 4, 5, 6, 7]))
    }
    /// One bit per lane, lane 0 in bit 0.
    #[inline(always)]
    pub fn bits(self) -> u32 {
        unsafe { _mm256_movemask_ps(self.0) as u32 }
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
        unsafe { Fx8(_mm256_blendv_ps(b.0, a.0, self.0)) }
    }
    #[inline(always)]
    pub fn select_int(self, a: Ix8, b: Ix8) -> Ix8 {
        unsafe {
            Ix8(_mm256_castps_si256(_mm256_blendv_ps(
                _mm256_castsi256_ps(b.0),
                _mm256_castsi256_ps(a.0),
                self.0,
            )))
        }
    }
}
