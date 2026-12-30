//! Integer hashing: random numbers that depend only on their key, so results
//! never depend on thread order.

use crate::simd::Ix8;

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

/// Uniform in [0, 1).
#[inline(always)]
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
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
