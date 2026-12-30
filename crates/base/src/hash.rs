//! Integer hashing: random numbers that depend only on their key, so results
//! never depend on thread order.

use crate::simd::{Fx8, Ix8};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Finaliser with full avalanche (Wellons' `prospector` constants).
#[inline(always)]
pub fn mix32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x21f0_aaad);
    x ^= x >> 15;
    x = x.wrapping_mul(0xd35a_2d97);
    x ^ (x >> 15)
}

/// `mix32` on eight lanes.
#[inline(always)]
pub fn mix8(mut x: Ix8) -> Ix8 {
    x ^= x.shr::<16>();
    x *= Ix8::splat(0x21f0_aaad);
    x ^= x.shr::<15>();
    x *= Ix8::splat(0xd35a_2d97u32 as i32);
    x ^ x.shr::<15>()
}

#[inline(always)]
pub fn combine(a: u32, b: u32) -> u32 {
    mix32(a ^ b.wrapping_mul(0x9e37_79b9).wrapping_add(0x7f4a_7c15))
}

/// `combine` on eight lanes.
#[inline(always)]
pub fn combine8(a: Ix8, b: u32) -> Ix8 {
    mix8(a ^ Ix8::splat(b.wrapping_mul(0x9e37_79b9).wrapping_add(0x7f4a_7c15) as i32))
}

/// Uniform in [0, 1).
#[inline(always)]
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// `unit` on eight lanes.
#[inline(always)]
pub fn unit8(h: Ix8) -> Fx8 {
    h.shr::<8>().to_float() * (1.0 / 16_777_216.0)
}

/// FNV-1a over bytes, for content keys. Tables that are made while the program is built use it
/// too.
pub const fn bytes64(b: &[u8]) -> u64 {
    let (mut h, mut i) = (0xcbf2_9ce4_8422_2325, 0);
    while i < b.len() {
        h = (h ^ b[i] as u64).wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}

pub fn combine64(a: u64, b: u64) -> u64 {
    let mut x = a ^ b.wrapping_add(0x9e37_79b9_7f4a_7c15).wrapping_add(a << 6).wrapping_add(a >> 2);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A map whose keys nobody chose in order to make it slow, which is what the
/// standard one takes its time to guard against.
pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<Mixer>>;

/// `combine64` over all that a key is made of.
#[derive(Default)]
pub struct Mixer(u64);

impl Hasher for Mixer {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for some in bytes.chunks(8) {
            let mut eight = [0; 8];
            eight[..some.len()].copy_from_slice(some);
            self.write_u64(u64::from_le_bytes(eight));
        }
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.0 = combine64(self.0, n);
    }
    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Small sequential generator for set-up code (scatter, simulation seeds).
#[derive(Clone, Debug)]
pub struct Rng {
    key: u32,
    n: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng { key: mix32(seed ^ 0x5bd1_e995), n: 0 }
    }
    pub fn u32(&mut self) -> u32 {
        self.n = self.n.wrapping_add(1);
        combine(self.key, self.n)
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        unit(self.u32())
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    /// Standard normal.
    pub fn gauss(&mut self) -> f32 {
        let (a, b) = (self.f().max(1e-7), self.f());
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::Hash;

    /// The bits of round numbers are mostly zeros, and all of them end alike: a map looks for
    /// its place by the last bits of a hash and tells neighbours apart by the first ones.
    #[test]
    fn places_on_a_grid_are_spread_all_over_a_map() {
        const N: u32 = 24;
        let (mut last, mut first) = ([0; 512], [0; 128]);
        for k in 0..N * N * N {
            let mut h = Mixer::default();
            [k % N, k / N % N, k / N / N].map(|c| (c as f32).to_bits()).hash(&mut h);
            last[h.finish() as usize % 512] += 1;
            first[(h.finish() >> 57) as usize] += 1;
        }
        let even = |count: &[u32]| {
            let each = (N * N * N) as f32 / count.len() as f32;
            count.iter().all(|c| (*c as f32 - each).abs() < 5.0 * each.sqrt())
        };
        assert!(even(&last) && even(&first), "{last:?} {first:?}");
    }
}
