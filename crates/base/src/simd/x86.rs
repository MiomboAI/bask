//! AVX2 + FMA backend for the 8-wide types. Same API as `portable.rs`.

use crate::vec::{Xf, V3};
use std::arch::x86_64::*;
use std::ops::*;

/// Whether this processor, and the system it runs, have all that the program
/// was built for: x86-64-v3. Asked by hand, since the library takes for granted
/// what a program is built for. Without it the program would end at the first
/// step that needs it, and not say why.
pub fn fits() -> bool {
    let has = |word: u32, bits: &[u32]| bits.iter().all(|b| word >> b & 1 == 1);
    // FMA, MOVBE, the system's care for wide registers, AVX and F16C.
    has(__cpuid(1).ecx, &[12, 22, 27, 28, 29])
        && unsafe { _xgetbv(0) } & 6 == 6
        // BMI1, AVX2 and BMI2; LZCNT.
        && has(__cpuid_count(7, 0).ebx, &[3, 5, 8])
        && has(__cpuid(0x8000_0001).ecx, &[5])
}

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

/// Panics unless every index is below `len`.
#[inline(always)]
fn check(i: &[u32; 8], len: usize) {
    let ok = unsafe {
        let v = _mm256_loadu_si256(i.as_ptr() as *const __m256i);
        let last = _mm256_set1_epi32((len as u32).wrapping_sub(1) as i32);
        _mm256_movemask_epi8(_mm256_cmpeq_epi32(_mm256_min_epu32(v, last), v))
    };
    assert!(ok == -1 && len - 1 < u32::MAX as usize, "index out of range");
}

/// Four floats at each of eight places, as columns.
#[inline(always)]
unsafe fn columns4_at(p: [*const f32; 8]) -> [Fx8; 4] {
    unsafe {
        let r = |i: usize| _mm256_insertf128_ps::<1>(_mm256_castps128_ps256(_mm_loadu_ps(p[i])), _mm_loadu_ps(p[i + 4]));
        let (a, b, c, d) = (r(0), r(1), r(2), r(3));
        let (ab, cd) = (_mm256_castps_pd(_mm256_unpacklo_ps(a, b)), _mm256_castps_pd(_mm256_unpacklo_ps(c, d)));
        let (ef, gh) = (_mm256_castps_pd(_mm256_unpackhi_ps(a, b)), _mm256_castps_pd(_mm256_unpackhi_ps(c, d)));
        [
            Fx8(_mm256_castpd_ps(_mm256_unpacklo_pd(ab, cd))),
            Fx8(_mm256_castpd_ps(_mm256_unpackhi_pd(ab, cd))),
            Fx8(_mm256_castpd_ps(_mm256_unpacklo_pd(ef, gh))),
            Fx8(_mm256_castpd_ps(_mm256_unpackhi_pd(ef, gh))),
        ]
    }
}

/// Eight rows of three as columns: lane `l` of column `c` is `rows[l][c]`.
#[inline(always)]
pub fn columns3(rows: &[[u32; 3]; 8]) -> [Ix8; 3] {
    unsafe {
        let p = rows.as_ptr() as *const f32;
        // Row 0 up to 3 in the lower halves, 4 up to 7 in the upper ones.
        let four = |k: usize| _mm256_insertf128_ps::<1>(_mm256_castps128_ps256(_mm_loadu_ps(p.add(k))), _mm_loadu_ps(p.add(k + 12)));
        let (a, b, c) = (four(0), four(4), four(8));
        let (last, first) = (_mm256_shuffle_ps::<0b10_01_11_10>(b, c), _mm256_shuffle_ps::<0b01_00_10_01>(a, b));
        let columns = [
            _mm256_shuffle_ps::<0b10_00_11_00>(a, last),
            _mm256_shuffle_ps::<0b11_01_10_00>(first, last),
            _mm256_shuffle_ps::<0b11_00_11_01>(first, c),
        ];
        columns.map(|c| Ix8(_mm256_castps_si256(c)))
    }
}

/// Eight rows of four as columns: lane `l` of column `c` is `rows[l][c]`.
#[inline(always)]
pub fn columns4(rows: [&[f32; 4]; 8]) -> [Fx8; 4] {
    unsafe { columns4_at(rows.map(|r| r.as_ptr())) }
}

/// Eight rows of eight as columns: lane `l` of column `c` is `rows[l][c]`.
#[inline(always)]
pub fn columns8(rows: [&[f32; 8]; 8]) -> [Fx8; 8] {
    unsafe {
        let p = rows.map(|r| r.as_ptr());
        let [a, b, c, d] = columns4_at(p);
        let [e, f, g, h] = columns4_at(p.map(|p| p.add(4)));
        [a, b, c, d, e, f, g, h]
    }
}

/// Eight that lie one after another, as three columns.
#[inline(always)]
pub(super) fn load3(s: &[V3; 8]) -> [Fx8; 3] {
    unsafe {
        let p = s.as_ptr() as *const f32;
        // Four of them fill three registers of four, and the next four begin like the first.
        let r = |k: usize| _mm256_insertf128_ps::<1>(_mm256_castps128_ps256(_mm_loadu_ps(p.add(k))), _mm_loadu_ps(p.add(k + 12)));
        let (a, b, c) = (r(0), r(4), r(8));
        let (xy, yz) = (_mm256_shuffle_ps::<0b10_01_11_10>(b, c), _mm256_shuffle_ps::<0b01_00_10_01>(a, b));
        [
            Fx8(_mm256_shuffle_ps::<0b10_00_11_00>(a, xy)),
            Fx8(_mm256_shuffle_ps::<0b11_01_10_00>(yz, xy)),
            Fx8(_mm256_shuffle_ps::<0b11_00_11_01>(yz, c)),
        ]
    }
}

/// Three columns to eight that lie one after another.
#[inline(always)]
pub(super) fn store3([x, y, z]: [Fx8; 3], s: &mut [V3; 8]) {
    unsafe {
        let p = s.as_mut_ptr() as *mut f32;
        let xy = _mm256_shuffle_ps::<0b10_00_10_00>(x.0, y.0);
        let yz = _mm256_shuffle_ps::<0b11_01_11_01>(y.0, z.0);
        let zx = _mm256_shuffle_ps::<0b11_01_10_00>(z.0, x.0);
        let rows = [
            _mm256_shuffle_ps::<0b10_00_10_00>(xy, zx),
            _mm256_shuffle_ps::<0b11_01_10_00>(yz, xy),
            _mm256_shuffle_ps::<0b11_01_11_01>(zx, yz),
        ];
        for (k, r) in rows.into_iter().enumerate() {
            _mm_storeu_ps(p.add(4 * k), _mm256_castps256_ps128(r));
            _mm_storeu_ps(p.add(4 * k + 12), _mm256_extractf128_ps::<1>(r));
        }
    }
}

/// Eight numbers side by side from `N` places in `s`: the first at `first`, the
/// others `apart` from each other.
#[inline(always)]
pub fn loads<const N: usize>(s: &[f32], first: usize, apart: usize) -> [Fx8; N] {
    // The first two keep the sum from running over.
    assert!(apart <= s.len() / N && first <= s.len() && first + (N - 1) * apart + 8 <= s.len());
    std::array::from_fn(|k| unsafe { Fx8(_mm256_loadu_ps(s.as_ptr().add(first + k * apart))) })
}

/// The twelve numbers of eight transforms, as columns.
#[inline(always)]
pub(super) fn load12(m: [&Xf; 8]) -> [Fx8; 12] {
    unsafe {
        let p = m.map(|m| m as *const Xf as *const f32);
        let [a, b, c, d] = columns4_at(p);
        let [e, f, g, h] = columns4_at(p.map(|p| p.add(4)));
        let [i, j, k, l] = columns4_at(p.map(|p| p.add(8)));
        [a, b, c, d, e, f, g, h, i, j, k, l]
    }
}

/// `s[i[l]]` for eight lanes, as three columns.
#[inline(always)]
pub(super) fn load3_at(s: &[V3], i: &[u32; 8]) -> [Fx8; 3] {
    check(i, s.len());
    unsafe {
        // A row is read with the float after it, so stay clear of the end.
        let last = s.len() as u32 - 1;
        if i.contains(&last) {
            let f = |k: usize| Fx8::from_array(std::array::from_fn(|l| s[i[l] as usize][k]));
            return [f(0), f(1), f(2)];
        }
        let [x, y, z, _] = columns4_at(i.map(|k| s.as_ptr().add(k as usize) as *const f32));
        [x, y, z]
    }
}

/// `s[i[l]] = v` for the lanes set in `lanes`.
#[inline(always)]
pub(super) fn store3_at([x, y, z]: [Fx8; 3], s: &mut [V3], i: &[u32; 8], lanes: u32) {
    check(i, s.len());
    unsafe {
        let (lo, hi) = (_mm256_unpacklo_ps(x.0, y.0), _mm256_unpackhi_ps(x.0, y.0));
        let half = |v: __m256, h: bool| if h { _mm256_extractf128_ps::<1>(v) } else { _mm256_castps256_ps128(v) };
        for h in [false, true] {
            let (lo, hi, z) = (half(lo, h), half(hi, h), half(z.0, h));
            for k in 0..4 {
                let l = k + 4 * h as usize;
                if lanes >> l & 1 == 0 {
                    continue;
                }
                let p = s.as_mut_ptr().add(i[l] as usize) as *mut f32;
                let xy = _mm_castps_pd(if k < 2 { lo } else { hi });
                if k & 1 == 0 {
                    _mm_storel_pd(p as *mut f64, xy);
                } else {
                    _mm_storeh_pd(p as *mut f64, xy);
                }
                let z = match k {
                    0 => z,
                    1 => _mm_movehdup_ps(z),
                    2 => _mm_unpackhi_ps(z, z),
                    _ => _mm_shuffle_ps::<0xff>(z, z),
                };
                _mm_store_ss(p.add(2), z);
            }
        }
    }
}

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
    /// `s[i[l]]` in lane `l`; indices must be in range. Single loads beat the
    /// gather instruction when the indices are not in a register anyway.
    #[inline(always)]
    pub fn load_at(s: &[f32], i: &[u32; 8]) -> Self {
        check(i, s.len());
        unsafe {
            let p = |l: usize| _mm_load_ss(s.as_ptr().add(i[l] as usize));
            let four = |k: usize| {
                let v = _mm_insert_ps::<0x10>(p(k), p(k + 1));
                _mm_insert_ps::<0x30>(_mm_insert_ps::<0x20>(v, p(k + 2)), p(k + 3))
            };
            Fx8(_mm256_insertf128_ps::<1>(_mm256_castps128_ps256(four(0)), four(4)))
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
    /// Lane `l` gets what lane `from[l]` has.
    #[inline(always)]
    pub fn arranged(self, from: Ix8) -> Self {
        // Only the last three bits of an index count.
        Fx8(unsafe { _mm256_permutevar8x32_ps(self.0, from.0) })
    }
    /// The first, the third and so on of sixteen in a row, and those between.
    #[inline(always)]
    pub fn dealt(a: Self, b: Self) -> [Self; 2] {
        unsafe {
            let halves = [_mm256_shuffle_ps::<0b10_00_10_00>(a.0, b.0), _mm256_shuffle_ps::<0b11_01_11_01>(a.0, b.0)];
            halves.map(|v| Fx8(_mm256_castpd_ps(_mm256_permute4x64_pd::<0b11_01_10_00>(_mm256_castps_pd(v)))))
        }
    }
    /// Its lanes moved up by one place, and by two, where the last ones of `before` come first.
    #[inline(always)]
    pub fn moved_up(self, before: Self) -> [Self; 2] {
        unsafe {
            let between = _mm256_permute2f128_ps::<0x21>(before.0, self.0);
            let one = _mm256_alignr_epi8::<12>(_mm256_castps_si256(self.0), _mm256_castps_si256(between));
            [Fx8(_mm256_castsi256_ps(one)), Fx8(_mm256_shuffle_ps::<0b01_00_11_10>(between, self.0))]
        }
    }
    /// The least of all lanes.
    #[inline(always)]
    pub fn least(self) -> f32 {
        unsafe {
            let v = _mm_min_ps(_mm256_castps256_ps128(self.0), _mm256_extractf128_ps::<1>(self.0));
            let v = _mm_min_ps(v, _mm_movehl_ps(v, v));
            _mm_cvtss_f32(_mm_min_ss(v, _mm_movehdup_ps(v)))
        }
    }
    /// The greatest of all lanes.
    #[inline(always)]
    pub fn most(self) -> f32 {
        unsafe {
            let v = _mm_max_ps(_mm256_castps256_ps128(self.0), _mm256_extractf128_ps::<1>(self.0));
            let v = _mm_max_ps(v, _mm_movehl_ps(v, v));
            _mm_cvtss_f32(_mm_max_ss(v, _mm_movehdup_ps(v)))
        }
    }
    /// Sum of all lanes, in a fixed order so results do not depend on the backend.
    #[inline(always)]
    pub fn sum(self) -> f32 {
        unsafe {
            let v = _mm_add_ps(_mm256_castps256_ps128(self.0), _mm256_extractf128_ps::<1>(self.0));
            let v = _mm_add_ps(v, _mm_movehdup_ps(v));
            _mm_cvtss_f32(_mm_add_ss(v, _mm_movehl_ps(v, v)))
        }
    }
    /// The sums of four at once.
    #[inline(always)]
    pub fn sums(v: [Fx8; 4]) -> [f32; 4] {
        unsafe {
            let [a, b, c, d] = v.map(|v| _mm_add_ps(_mm256_castps256_ps128(v.0), _mm256_extractf128_ps::<1>(v.0)));
            let all = _mm_hadd_ps(_mm_hadd_ps(a, b), _mm_hadd_ps(c, d));
            let mut out = [0.0; 4];
            _mm_storeu_ps(out.as_mut_ptr(), all);
            out
        }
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
    /// Eight numbers of 16 bits without a sign.
    #[inline(always)]
    pub fn load16(s: &[u16]) -> Self {
        assert!(s.len() >= 8);
        unsafe { Ix8(_mm256_cvtepu16_epi32(_mm_loadu_si128(s.as_ptr() as *const __m128i))) }
    }
    /// The lower 16 bits of every lane.
    #[inline(always)]
    pub fn store16(self, s: &mut [u16]) {
        assert!(s.len() >= 8);
        unsafe {
            let low = _mm256_and_si256(self.0, _mm256_set1_epi32(0xffff));
            let pairs = _mm256_permute4x64_epi64::<0b1000>(_mm256_packus_epi32(low, low));
            _mm_storeu_si128(s.as_mut_ptr() as *mut __m128i, _mm256_castsi256_si128(pairs));
        }
    }
    #[inline(always)]
    pub(super) fn from_bytes24(s: &[u8; 24]) -> Self {
        unsafe {
            let p = s.as_ptr() as *const __m128i;
            let all = _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(_mm_loadu_si128(p)), _mm_loadl_epi64(p.add(1)));
            // Four of them to each half, and there every one to a lane.
            let halves = _mm256_permutevar8x32_epi32(all, _mm256_setr_epi32(0, 1, 2, 7, 3, 4, 5, 7));
            let apart = _mm_setr_epi8(0, 1, 2, -1, 3, 4, 5, -1, 6, 7, 8, -1, 9, 10, 11, -1);
            Ix8(_mm256_shuffle_epi8(halves, _mm256_broadcastsi128_si256(apart)))
        }
    }
    #[inline(always)]
    pub(super) fn to_bytes24(self, s: &mut [u8; 24]) {
        unsafe {
            let close = _mm_setr_epi8(0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14, -1, -1, -1, -1);
            let halves = _mm256_shuffle_epi8(self.0, _mm256_broadcastsi128_si256(close));
            let all = _mm256_permutevar8x32_epi32(halves, _mm256_setr_epi32(0, 1, 2, 4, 5, 6, 7, 7));
            let p = s.as_mut_ptr() as *mut __m128i;
            _mm_storeu_si128(p, _mm256_castsi256_si128(all));
            _mm_storel_epi64(p.add(1), _mm256_extracti128_si256::<1>(all));
        }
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
    /// How far each of the four bytes of a lane is from that of `o`.
    #[inline(always)]
    pub fn bytes_apart(self, o: Self) -> Self {
        unsafe { Ix8(_mm256_or_si256(_mm256_subs_epu8(self.0, o.0), _mm256_subs_epu8(o.0, self.0))) }
    }
    /// The bytes of both added up, to no more than 255.
    #[inline(always)]
    pub fn bytes_added(self, o: Self) -> Self {
        unsafe { Ix8(_mm256_adds_epu8(self.0, o.0)) }
    }
    /// Where none of the four bytes of a lane is farther from that of `o` than the one of `by` allows.
    #[inline(always)]
    pub fn like(self, o: Self, by: Self) -> Mx8 {
        unsafe { Mx8(_mm256_castsi256_ps(_mm256_cmpeq_epi32(_mm256_subs_epu8(self.bytes_apart(o).0, by.0), _mm256_setzero_si256()))) }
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
    /// Inverse of `bits`.
    #[inline(always)]
    pub fn from_bits(b: u32) -> Self {
        let k = Ix8::from_array([1, 2, 4, 8, 16, 32, 64, 128]);
        (Ix8::splat(b as i32) & k).eq(k)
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

/// Ask for the memory of `t` ahead of time, which costs next to nothing.
#[inline(always)]
pub fn fetch<T>(t: &T) {
    const LINE: usize = 64;
    let p = (t as *const T).cast::<i8>();
    for k in 0..size_of::<T>().div_ceil(LINE) {
        // The address lies within `t`; what is asked for is not read.
        unsafe { _mm_prefetch::<_MM_HINT_T0>(p.add(k * LINE)) };
    }
}
