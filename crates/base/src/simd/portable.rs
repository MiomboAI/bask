//! Array backend for the 8-wide types, used where AVX2 is not available.
//! Loops are fixed-length so the compiler turns them into NEON/SSE.

use crate::vec::{Xf, V3};
use std::array::from_fn;
use std::ops::*;

/// Whether this processor has all that the program was built for.
pub fn fits() -> bool {
    true
}

/// `a * b + c`, in one step where the processor has one. Where it has not, that
/// would be a call into a library for every lane.
#[inline(always)]
fn fused(a: f32, b: f32, c: f32) -> f32 {
    if cfg!(any(target_arch = "aarch64", target_feature = "fma")) { a.mul_add(b, c) } else { a * b + c }
}

#[derive(Copy, Clone)]
#[repr(C, align(32))]
pub struct Fx8(pub [f32; 8]);

#[derive(Copy, Clone)]
#[repr(C, align(32))]
pub struct Ix8(pub [i32; 8]);

/// Lane mask: every lane is all ones or all zeros, as wide as what it chooses
/// between.
#[derive(Copy, Clone)]
#[repr(C, align(32))]
pub struct Mx8(pub [u32; 8]);

/// A lane of it.
#[inline(always)]
fn mask(b: bool) -> u32 {
    (b as u32).wrapping_neg()
}

/// Eight rows of three as columns: lane `l` of column `c` is `rows[l][c]`.
#[inline(always)]
pub fn columns3(rows: &[[u32; 3]; 8]) -> [Ix8; 3] {
    from_fn(|c| Ix8(from_fn(|l| rows[l][c] as i32)))
}

/// Eight rows of four as columns: lane `l` of column `c` is `rows[l][c]`.
#[inline(always)]
pub fn columns4(rows: [&[f32; 4]; 8]) -> [Fx8; 4] {
    from_fn(|c| Fx8(from_fn(|l| rows[l][c])))
}

/// Eight rows of eight as columns: lane `l` of column `c` is `rows[l][c]`.
#[inline(always)]
pub fn columns8(rows: [&[f32; 8]; 8]) -> [Fx8; 8] {
    from_fn(|c| Fx8(from_fn(|l| rows[l][c])))
}

/// Eight that lie one after another, as three columns.
#[inline(always)]
pub(super) fn load3(s: &[V3; 8]) -> [Fx8; 3] {
    from_fn(|c| Fx8(from_fn(|l| s[l][c])))
}

/// Three columns to eight that lie one after another.
#[inline(always)]
pub(super) fn store3([x, y, z]: [Fx8; 3], s: &mut [V3; 8]) {
    *s = from_fn(|l| V3::new(x.0[l], y.0[l], z.0[l]));
}

/// Eight numbers side by side from `N` places in `s`: the first at `first`, the
/// others `apart` from each other.
#[inline(always)]
pub fn loads<const N: usize>(s: &[f32], first: usize, apart: usize) -> [Fx8; N] {
    from_fn(|k| Fx8::load(&s[first + k * apart..]))
}

/// The twelve numbers of eight transforms, as columns.
#[inline(always)]
pub(super) fn load12(m: [&Xf; 8]) -> [Fx8; 12] {
    from_fn(|c| Fx8(from_fn(|l| [m[l].x, m[l].y, m[l].z, m[l].o][c / 3][c % 3])))
}

/// `s[i[l]]` for eight lanes, as three columns.
#[inline(always)]
pub(super) fn load3_at(s: &[V3], i: &[u32; 8]) -> [Fx8; 3] {
    from_fn(|c| Fx8(from_fn(|l| s[i[l] as usize][c])))
}

/// `s[i[l]] = v` for the lanes set in `lanes`.
#[inline(always)]
pub(super) fn store3_at(v: [Fx8; 3], s: &mut [V3], i: &[u32; 8], lanes: u32) {
    for l in (0..8).filter(|l| lanes >> l & 1 == 1) {
        s[i[l] as usize] = V3::new(v[0].0[l], v[1].0[l], v[2].0[l]);
    }
}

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
        Mx8(self.0.map(|m| !m))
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
    /// `s[i[l]]` in lane `l`; indices must be in range.
    #[inline(always)]
    pub fn load_at(s: &[f32], i: &[u32; 8]) -> Self {
        Fx8(i.map(|k| s[k as usize]))
    }
    /// `self * a + b`
    #[inline(always)]
    pub fn mul_add(self, a: Self, b: Self) -> Self {
        Fx8(from_fn(|i| fused(self.0[i], a.0[i], b.0[i])))
    }
    /// `self * a - b`
    #[inline(always)]
    pub fn mul_sub(self, a: Self, b: Self) -> Self {
        Fx8(from_fn(|i| fused(self.0[i], a.0[i], -b.0[i])))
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
    /// Lane `l` gets what lane `from[l]` has.
    #[inline(always)]
    pub fn arranged(self, from: Ix8) -> Self {
        Fx8(from.0.map(|k| self.0[k as usize % 8]))
    }
    /// The first, the third and so on of sixteen in a row, and those between.
    #[inline(always)]
    pub fn dealt(a: Self, b: Self) -> [Self; 2] {
        from_fn(|k| Fx8(from_fn(|l| if l < 4 { a.0[2 * l + k] } else { b.0[2 * l - 8 + k] })))
    }
    /// Its lanes moved up by one place, and by two, where the last ones of `before` come first.
    #[inline(always)]
    pub fn moved_up(self, before: Self) -> [Self; 2] {
        [1, 2].map(|k| Fx8(from_fn(|l| if l < k { before.0[8 + l - k] } else { self.0[l - k] })))
    }
    /// The least of all lanes.
    #[inline(always)]
    pub fn least(self) -> f32 {
        self.0.into_iter().fold(f32::INFINITY, f32::min)
    }
    /// The greatest of all lanes.
    #[inline(always)]
    pub fn most(self) -> f32 {
        self.0.into_iter().fold(f32::NEG_INFINITY, f32::max)
    }
    /// Sum of all lanes, in a fixed order so results do not depend on the backend.
    #[inline(always)]
    pub fn sum(self) -> f32 {
        let a = self.0;
        ((a[0] + a[4]) + (a[1] + a[5])) + ((a[2] + a[6]) + (a[3] + a[7]))
    }
    /// The sums of four at once.
    #[inline(always)]
    pub fn sums(v: [Fx8; 4]) -> [f32; 4] {
        v.map(Fx8::sum)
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
        Mx8(from_fn(|i| mask(self.0[i] < o.0[i])))
    }
    #[inline(always)]
    pub fn le(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| mask(self.0[i] <= o.0[i])))
    }
    #[inline(always)]
    pub fn eq(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| mask(self.0[i] == o.0[i])))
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
    /// Eight numbers of 16 bits without a sign.
    #[inline(always)]
    pub fn load16(s: &[u16]) -> Self {
        Ix8(from_fn(|i| s[i] as i32))
    }
    /// The lower 16 bits of every lane.
    #[inline(always)]
    pub fn store16(self, s: &mut [u16]) {
        for i in 0..8 {
            s[i] = self.0[i] as u16;
        }
    }
    #[inline(always)]
    pub(super) fn from_bytes24(s: &[u8; 24]) -> Self {
        Ix8(from_fn(|i| i32::from_le_bytes([s[3 * i], s[3 * i + 1], s[3 * i + 2], 0])))
    }
    #[inline(always)]
    pub(super) fn to_bytes24(self, s: &mut [u8; 24]) {
        for i in 0..8 {
            s[3 * i..][..3].copy_from_slice(&self.0[i].to_le_bytes()[..3]);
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
        Mx8(from_fn(|i| mask(self.0[i] == o.0[i])))
    }
    /// Signed greater-than.
    #[inline(always)]
    pub fn gt(self, o: Self) -> Mx8 {
        Mx8(from_fn(|i| mask(self.0[i] > o.0[i])))
    }
    #[inline(always)]
    fn by_bytes(self, o: Self, f: impl Fn(u8, u8) -> u8) -> Self {
        Ix8(from_fn(|i| {
            let (a, b) = (self.0[i].to_le_bytes(), o.0[i].to_le_bytes());
            i32::from_le_bytes(from_fn(|k| f(a[k], b[k])))
        }))
    }
    /// How far each of the four bytes of a lane is from that of `o`.
    #[inline(always)]
    pub fn bytes_apart(self, o: Self) -> Self {
        self.by_bytes(o, u8::abs_diff)
    }
    /// The bytes of both added up, to no more than 255.
    #[inline(always)]
    pub fn bytes_added(self, o: Self) -> Self {
        self.by_bytes(o, u8::saturating_add)
    }
    /// Where none of the four bytes of a lane is farther from that of `o` than the one of `by` allows.
    #[inline(always)]
    pub fn like(self, o: Self, by: Self) -> Mx8 {
        self.bytes_apart(o).by_bytes(by, u8::saturating_sub).eq(Ix8([0; LANES]))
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
        Mx8([mask(b); 8])
    }
    /// Lanes `0..n` set.
    #[inline(always)]
    pub fn first(n: usize) -> Self {
        Mx8(from_fn(|i| mask(i < n)))
    }
    /// One bit per lane, lane 0 in bit 0.
    #[inline(always)]
    pub fn bits(self) -> u32 {
        (0..8).fold(0, |m, i| m | self.0[i] & 1 << i)
    }
    /// Inverse of `bits`.
    #[inline(always)]
    pub fn from_bits(b: u32) -> Self {
        Mx8(from_fn(|i| mask(b >> i & 1 == 1)))
    }
    #[inline(always)]
    pub fn any(self) -> bool {
        self.0.into_iter().fold(0, |all, m| all | m) != 0
    }
    #[inline(always)]
    pub fn all(self) -> bool {
        self.0.into_iter().fold(!0, |all, m| all & m) != 0
    }
    #[inline(always)]
    pub fn select(self, a: Fx8, b: Fx8) -> Fx8 {
        Fx8(from_fn(|i| f32::from_bits(self.0[i] & a.0[i].to_bits() | !self.0[i] & b.0[i].to_bits())))
    }
    #[inline(always)]
    pub fn select_int(self, a: Ix8, b: Ix8) -> Ix8 {
        Ix8(from_fn(|i| self.0[i] as i32 & a.0[i] | !self.0[i] as i32 & b.0[i]))
    }
}

/// Ask for the memory of `t` ahead of time; processors do so by themselves too.
#[inline(always)]
pub fn fetch<T>(_: &T) {}
