//! Hash-based Owen-scrambled Sobol points (Burley 2020), eight lanes at a time.
//!
//! Each lane is one path: a pixel seed plus a sample index. Every call names
//! the *dimension pair* it wants, so stages can run in any order.

use crate::hash;
use crate::simd::{Fx8, Ix8, Mx8};

#[derive(Copy, Clone)]
pub struct Sampler8 {
    pub seed: Ix8,
    pub index: Ix8,
}

#[inline(always)]
fn combine(a: Ix8, b: u32) -> Ix8 {
    hash::mix8(a ^ Ix8::splat(b.wrapping_mul(0x9e37_79b9).wrapping_add(0x7f4a_7c15) as i32))
}

/// Laine-Karras permutation: an Owen scramble acting on bit-reversed input.
#[inline(always)]
fn laine_karras(mut x: Ix8, seed: Ix8) -> Ix8 {
    x = x ^ (x * Ix8::splat(0x3d20_adea));
    x += seed;
    x = x * (seed.shr::<16>() | Ix8::splat(1));
    x = x ^ (x * Ix8::splat(0x0552_6c56));
    x ^ (x * Ix8::splat(0x53a2_2864))
}

/// Second Sobol dimension, returned bit-reversed.
#[inline(always)]
fn sobol1_rev(index: Ix8) -> Ix8 {
    // The direction matrix is Pascal's triangle mod 2; applying it is a
    // carry-less prefix that takes five shift-xor-mask steps.
    let mut x = index;
    x ^= x.shr::<1>() & Ix8::splat(0x5555_5555);
    x ^= x.shr::<2>() & Ix8::splat(0x3333_3333);
    x ^= x.shr::<4>() & Ix8::splat(0x0f0f_0f0f);
    x ^= x.shr::<8>() & Ix8::splat(0x00ff_00ff);
    x ^ (x.shr::<16>() & Ix8::splat(0x0000_ffff))
}

#[inline(always)]
fn to_unit(x: Ix8) -> Fx8 {
    x.shr::<8>().to_float() * (1.0 / 16_777_216.0)
}

impl Sampler8 {
    /// Two well-distributed coordinates in [0, 1) for dimension pair `dim`.
    #[inline(always)]
    pub fn get2(&self, dim: u32) -> (Fx8, Fx8) {
        let s = combine(self.seed, dim);
        // Shuffle the index, then scramble each output dimension. Working in
        // the bit-reversed domain saves most of the reversals.
        let i = laine_karras(self.index.reverse_bits(), s).reverse_bits();
        let x = laine_karras(i, combine(s, 1)).reverse_bits();
        let y = laine_karras(sobol1_rev(i), combine(s, 2)).reverse_bits();
        (to_unit(x), to_unit(y))
    }

    /// One coordinate for dimension pair `dim`.
    #[inline(always)]
    pub fn get1(&self, dim: u32) -> Fx8 {
        let s = combine(self.seed, dim);
        let i = laine_karras(self.index.reverse_bits(), s).reverse_bits();
        to_unit(laine_karras(i, combine(s, 1)).reverse_bits())
    }
}

/// Numbers in [0, 1) for sample `index`, for single paths that would leave
/// most lanes of a `Sampler8` empty. As the index goes on, each of the first
/// three fills the line evenly, and the last two together fill the square.
pub fn evenly(seed: u32, index: u32) -> [f32; 5] {
    // Steps that are hard to approximate by fractions: the golden ratio, the
    // roots of 2 and 3, and the pair of Roberts (2018) for the plane.
    const STEP: [f64; 5] = [0.618_033_988_75, 0.414_213_562_37, 0.732_050_807_57, 0.754_877_666_25, 0.569_840_290_99];
    std::array::from_fn(|k| {
        let step = (STEP[k] * 4_294_967_296.0) as u32;
        hash::unit(hash::combine(seed, k as u32).wrapping_add(index.wrapping_mul(step)))
    })
}

/// Uniform point on the unit disc (concentric map).
#[inline(always)]
pub fn disc(u: Fx8, v: Fx8) -> (Fx8, Fx8) {
    let (a, b) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
    let wide = a.abs().gt(b.abs());
    let r = wide.select(a, b);
    let den = r.abs().lt(Fx8::splat(1e-9)).select(Fx8::one(), r);
    let q = wide.select(b, a) / den * std::f32::consts::FRAC_PI_4;
    let phi = wide.select(q, Fx8::splat(std::f32::consts::FRAC_PI_2) - q);
    let (s, c) = phi.sin_cos();
    (r * c, r * s)
}

/// Cosine-weighted direction around +z; pdf is z/pi.
#[inline(always)]
pub fn cosine(u: Fx8, v: Fx8) -> crate::V3x8 {
    let (x, y) = disc(u, v);
    let z = (Fx8::one() - x * x - y * y).max(Fx8::splat(1e-7)).sqrt();
    crate::V3x8::new(x, y, z)
}

/// Uniform direction inside a cone of half-angle `acos(cos_max)` around +z.
#[inline(always)]
pub fn cone(u: Fx8, v: Fx8, cos_max: Fx8) -> crate::V3x8 {
    let z = u.mix(Fx8::one(), cos_max);
    let r = (Fx8::one() - z * z).max(Fx8::zero()).sqrt();
    let (s, c) = (v * std::f32::consts::TAU).sin_cos();
    crate::V3x8::new(r * c, r * s, z)
}

/// Lanes that take a probability-`p` branch, plus the variate rescaled for reuse.
#[inline(always)]
pub fn split(u: Fx8, p: Fx8) -> (Mx8, Fx8) {
    let m = u.lt(p);
    let a = u / p.max(Fx8::splat(1e-12));
    let b = (u - p) / (Fx8::one() - p).max(Fx8::splat(1e-12));
    (m, m.select(a, b).clamp(0.0, 0.999_999_94))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every elementary interval of a (0,2)-net holds exactly one point.
    #[test]
    fn pairs_are_stratified() {
        const N: usize = 256;
        for dim in [0u32, 3, 17] {
            let mut pts = vec![];
            for k in (0..N as i32).step_by(8) {
                let s = Sampler8 {
                    seed: Ix8::splat(12345),
                    index: Ix8::from_array(std::array::from_fn(|i| k + i as i32)),
                };
                let (x, y) = s.get2(dim);
                let (x, y) = (x.to_array(), y.to_array());
                (0..8).for_each(|i| pts.push((x[i], y[i])));
            }
            for lx in 0..=8 {
                let (nx, ny) = (1usize << lx, N >> lx);
                let mut seen = vec![false; N];
                for &(x, y) in &pts {
                    let c = (x * nx as f32) as usize * ny + (y * ny as f32) as usize;
                    assert!(!std::mem::replace(&mut seen[c], true), "dim {dim} split {nx}x{ny}");
                }
            }
        }
    }

    #[test]
    fn numbers_of_a_pixel_leave_no_gaps() {
        let mut empty = 0;
        for seed in 0..1000 {
            let of = |k: usize, n: u32| (0..n).map(|i| evenly(seed, i)[k]).collect::<Vec<f32>>();
            for (k, n) in [(0, 8), (0, 32), (1, 8), (1, 32), (2, 8), (2, 32)] {
                let mut v = of(k, n);
                v.sort_by(f32::total_cmp);
                let gap = v.windows(2).map(|w| w[1] - w[0]).fold(v[0] + 1.0 - v[v.len() - 1], f32::max);
                assert!(gap * (n as f32) < 2.0, "number {k} leaves {gap} of {n}");
            }
            let mut seen = [false; 16];
            of(3, 16).iter().zip(of(4, 16)).for_each(|(x, y)| seen[(x * 4.0) as usize * 4 + (y * 4.0) as usize] = true);
            empty += seen.iter().filter(|s| !**s).count();
        }
        // By chance it would be 36 in a hundred.
        assert!(empty < 16_000 * 15 / 100, "{empty} of 16000 cells are empty");
    }

    #[test]
    fn disc_is_uniform() {
        let mut r2 = 0.0;
        for k in 0..512 {
            let s = Sampler8 { seed: Ix8::splat(k), index: Ix8::from_array([0, 1, 2, 3, 4, 5, 6, 7]) };
            let (u, v) = s.get2(0);
            let (x, y) = disc(u, v);
            r2 += (x * x + y * y).sum();
        }
        assert!((r2 / 4096.0 - 0.5).abs() < 0.01);
    }
}
