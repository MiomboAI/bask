//! Bytes, thirty-two at a time, for what goes into files.

use super::Ix8;

#[cfg(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma"))]
mod own {
    use super::Ix8;
    use std::arch::x86_64::*;

    #[derive(Copy, Clone)]
    pub struct Bx32(__m256i);

    impl Bx32 {
        #[inline(always)]
        pub fn splat(v: u8) -> Self {
            unsafe { Bx32(_mm256_set1_epi8(v as i8)) }
        }
        #[inline(always)]
        pub fn load(s: &[u8]) -> Self {
            assert!(s.len() >= 32);
            unsafe { Bx32(_mm256_loadu_si256(s.as_ptr() as *const __m256i)) }
        }
        #[inline(always)]
        pub fn store(self, s: &mut [u8]) {
            assert!(s.len() >= 32);
            unsafe { _mm256_storeu_si256(s.as_mut_ptr() as *mut __m256i, self.0) }
        }
        /// The difference as far as a byte holds it, round and round.
        #[inline(always)]
        pub fn less(self, o: Self) -> Self {
            unsafe { Bx32(_mm256_sub_epi8(self.0, o.0)) }
        }
        /// How far the two are apart.
        #[inline(always)]
        pub fn apart(self, o: Self) -> Self {
            unsafe { Bx32(_mm256_or_si256(_mm256_subs_epu8(self.0, o.0), _mm256_subs_epu8(o.0, self.0))) }
        }
        /// Half of the sum, rounded down.
        #[inline(always)]
        pub fn middle(self, o: Self) -> Self {
            unsafe {
                let odd = _mm256_and_si256(_mm256_xor_si256(self.0, o.0), _mm256_set1_epi8(1));
                Bx32(_mm256_sub_epi8(_mm256_avg_epu8(self.0, o.0), odd))
            }
        }
        /// 255 where the two are the same, and 0 where they are not.
        #[inline(always)]
        pub fn eq(self, o: Self) -> Self {
            unsafe { Bx32(_mm256_cmpeq_epi8(self.0, o.0)) }
        }
        /// 255 where this is no more than the other.
        #[inline(always)]
        pub fn le(self, o: Self) -> Self {
            unsafe { Bx32(_mm256_cmpeq_epi8(_mm256_min_epu8(self.0, o.0), self.0)) }
        }
        #[inline(always)]
        pub fn or(self, o: Self) -> Self {
            unsafe { Bx32(_mm256_or_si256(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn and(self, o: Self) -> Self {
            unsafe { Bx32(_mm256_and_si256(self.0, o.0)) }
        }
        /// `a` where this is 255, and `b` where it is 0.
        #[inline(always)]
        pub fn select(self, a: Self, b: Self) -> Self {
            unsafe { Bx32(_mm256_blendv_epi8(b.0, a.0, self.0)) }
        }
        /// A bit for every byte: its highest.
        #[inline(always)]
        pub fn bits(self) -> u32 {
            unsafe { _mm256_movemask_epi8(self.0) as u32 }
        }
        /// How far each is from 0 if it is taken as a number with a sign.
        #[inline(always)]
        pub fn size(self) -> Self {
            unsafe { Bx32(_mm256_abs_epi8(self.0)) }
        }
        /// Sums of eight bytes each. They add up to the sum of all.
        #[inline(always)]
        pub fn sums(self) -> Ix8 {
            unsafe { Ix8(_mm256_sad_epu8(self.0, _mm256_setzero_si256())) }
        }
        /// Sums of four each, the first byte times 32, the next one times 31 and so on.
        #[inline(always)]
        pub fn falling_sums(self) -> Ix8 {
            unsafe {
                let by = _mm256_setr_epi8(32, 31, 30, 29, 28, 27, 26, 25, 24, 23, 22, 21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1);
                Ix8(_mm256_madd_epi16(_mm256_maddubs_epi16(self.0, by), _mm256_set1_epi16(1)))
            }
        }
    }
}

#[cfg(not(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma")))]
mod own {
    use super::Ix8;
    use std::array::from_fn;

    #[derive(Copy, Clone)]
    pub struct Bx32([u8; 32]);

    impl Bx32 {
        #[inline(always)]
        fn with(self, o: Self, f: impl Fn(u8, u8) -> u8) -> Self {
            Bx32(from_fn(|i| f(self.0[i], o.0[i])))
        }
        #[inline(always)]
        pub fn splat(v: u8) -> Self {
            Bx32([v; 32])
        }
        #[inline(always)]
        pub fn load(s: &[u8]) -> Self {
            Bx32(from_fn(|i| s[i]))
        }
        #[inline(always)]
        pub fn store(self, s: &mut [u8]) {
            s[..32].copy_from_slice(&self.0);
        }
        /// The difference as far as a byte holds it, round and round.
        #[inline(always)]
        pub fn less(self, o: Self) -> Self {
            self.with(o, u8::wrapping_sub)
        }
        /// How far the two are apart.
        #[inline(always)]
        pub fn apart(self, o: Self) -> Self {
            self.with(o, u8::abs_diff)
        }
        /// Half of the sum, rounded down.
        #[inline(always)]
        pub fn middle(self, o: Self) -> Self {
            self.with(o, |a, b| (a & b) + ((a ^ b) >> 1))
        }
        /// 255 where the two are the same, and 0 where they are not.
        #[inline(always)]
        pub fn eq(self, o: Self) -> Self {
            self.with(o, |a, b| (a == b) as u8 * 255)
        }
        /// 255 where this is no more than the other.
        #[inline(always)]
        pub fn le(self, o: Self) -> Self {
            self.with(o, |a, b| (a <= b) as u8 * 255)
        }
        #[inline(always)]
        pub fn or(self, o: Self) -> Self {
            self.with(o, |a, b| a | b)
        }
        #[inline(always)]
        pub fn and(self, o: Self) -> Self {
            self.with(o, |a, b| a & b)
        }
        /// `a` where this is 255, and `b` where it is 0.
        #[inline(always)]
        pub fn select(self, a: Self, b: Self) -> Self {
            Bx32(from_fn(|i| self.0[i] & a.0[i] | !self.0[i] & b.0[i]))
        }
        /// A bit for every byte: its highest.
        #[inline(always)]
        pub fn bits(self) -> u32 {
            self.0.iter().enumerate().fold(0, |all, (i, v)| all | (*v as u32 >> 7) << i)
        }
        /// How far each is from 0 if it is taken as a number with a sign.
        #[inline(always)]
        pub fn size(self) -> Self {
            Bx32(self.0.map(|v| (v as i8).unsigned_abs()))
        }
        /// Sums of eight bytes each. They add up to the sum of all.
        #[inline(always)]
        pub fn sums(self) -> Ix8 {
            Ix8(from_fn(|k| if k % 2 == 0 { self.0[4 * k..][..8].iter().map(|v| *v as i32).sum() } else { 0 }))
        }
        /// Sums of four each, the first byte times 32, the next one times 31 and so on.
        #[inline(always)]
        pub fn falling_sums(self) -> Ix8 {
            Ix8(from_fn(|k| (4 * k..4 * k + 4).map(|i| (32 - i as i32) * self.0[i] as i32).sum()))
        }
    }
}

pub use own::Bx32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_reckoned_with_by_themselves() {
        let some = |seed: u32| -> Vec<u8> { (0..32u32).map(|i| (i.wrapping_mul(2_654_435).wrapping_add(seed).wrapping_mul(40_503) >> 7) as u8).collect() };
        let to = |v: Bx32| {
            let mut all = [0; 32];
            v.store(&mut all);
            all
        };
        for seed in 0..64 {
            let (a, mut b) = (some(seed), some(seed * 7 + 3));
            b[5] = a[5];
            let (x, y) = (Bx32::load(&a), Bx32::load(&b));
            type Two = (&'static str, fn(Bx32, Bx32) -> Bx32, fn(u8, u8) -> u8);
            let ways: [Two; 7] = [
                ("less", Bx32::less, u8::wrapping_sub),
                ("apart", Bx32::apart, u8::abs_diff),
                ("middle", Bx32::middle, |a, b| ((a as u32 + b as u32) / 2) as u8),
                ("eq", Bx32::eq, |a, b| if a == b { 255 } else { 0 }),
                ("le", Bx32::le, |a, b| if a <= b { 255 } else { 0 }),
                ("or", Bx32::or, |a, b| a | b),
                ("and", Bx32::and, |a, b| a & b),
            ];
            for (name, all, one) in ways {
                assert!((0..32).all(|i| to(all(x, y))[i] == one(a[i], b[i])), "{name} of {a:?} and {b:?}");
            }
            assert!((0..32).all(|i| to(x.size())[i] == (a[i] as i8).unsigned_abs() && to(x.le(y).select(x, y))[i] == a[i].min(b[i])));
            assert!((0..32).all(|i| (x.bits() >> i & 1 == 1) == (a[i] > 127)));
            let sum = |v: Ix8| v.to_array().iter().sum::<i32>();
            assert_eq!(sum(x.sums()), a.iter().map(|v| *v as i32).sum::<i32>());
            assert_eq!(sum(x.falling_sums()), a.iter().zip((1..33).rev()).map(|(v, k)| *v as i32 * k).sum::<i32>());
        }
        assert_eq!(to(Bx32::splat(9)), [9; 32]);
    }
}
