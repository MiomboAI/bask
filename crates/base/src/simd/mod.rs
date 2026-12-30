//! 8-wide float, int and mask types, and the vector maths built on them.
//!
//! Everything hot in the engine (shading, noise, sampling, filtering) is
//! written once against `Fx8`/`Ix8`/`Mx8`. The backend is chosen at compile
//! time; both backends expose the same API.

#[cfg(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma"))]
mod x86;
#[cfg(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma"))]
pub use x86::*;

#[cfg(not(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma")))]
mod portable;
#[cfg(not(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma")))]
pub use portable::*;

/// What the program has been built for, in words, and whether that is all that
/// the engine can make use of.
pub const BUILT_FOR: (&str, bool) = if cfg!(all(target_arch = "x86_64", target_feature = "avx2", target_feature = "fma")) {
    ("x86-64 with AVX2", true)
} else if cfg!(target_arch = "x86_64") {
    ("x86-64 without AVX2", false)
} else if cfg!(target_arch = "aarch64") {
    ("arm64", true)
} else {
    ("any processor", false)
};

mod bytes;
mod math;
mod stack;
mod vec8;
mod xf8;
pub use bytes::Bx32;
pub use stack::Stack;
pub use vec8::V3x8;
pub use xf8::{Normals8, Xf8};

pub const LANES: usize = 8;

impl From<f32> for Fx8 {
    #[inline(always)]
    fn from(v: f32) -> Self {
        Fx8::splat(v)
    }
}

macro_rules! scalar_rhs {
    ($($tr:ident $f:ident),*) => {$(
        impl std::ops::$tr<f32> for Fx8 {
            type Output = Fx8;
            #[inline(always)]
            fn $f(self, o: f32) -> Fx8 {
                std::ops::$tr::$f(self, Fx8::splat(o))
            }
        }
    )*};
}
scalar_rhs!(Add add, Sub sub, Mul mul, Div div);

macro_rules! assign {
    ($t:ty: $($tr:ident $f:ident $op:tt),*) => {$(
        impl std::ops::$tr for $t {
            #[inline(always)]
            fn $f(&mut self, o: $t) {
                *self = *self $op o;
            }
        }
    )*};
}
assign!(Fx8: AddAssign add_assign +, SubAssign sub_assign -, MulAssign mul_assign *, DivAssign div_assign /);
assign!(Ix8: AddAssign add_assign +, BitXorAssign bitxor_assign ^, BitOrAssign bitor_assign |, MulAssign mul_assign *);
assign!(Mx8: BitAndAssign bitand_assign &, BitOrAssign bitor_assign |);

impl Fx8 {
    #[inline(always)]
    pub fn zero() -> Self {
        Fx8::splat(0.0)
    }
    #[inline(always)]
    pub fn one() -> Self {
        Fx8::splat(1.0)
    }
    #[inline(always)]
    pub fn gt(self, o: Self) -> Mx8 {
        o.lt(self)
    }
    #[inline(always)]
    pub fn ge(self, o: Self) -> Mx8 {
        o.le(self)
    }
    #[inline(always)]
    pub fn clamp(self, lo: f32, hi: f32) -> Self {
        self.max(Fx8::splat(lo)).min(Fx8::splat(hi))
    }
    #[inline(always)]
    pub fn saturate(self) -> Self {
        self.clamp(0.0, 1.0)
    }
    #[inline(always)]
    pub fn sq(self) -> Self {
        self * self
    }
    #[inline(always)]
    pub fn fract(self) -> Self {
        self - self.floor()
    }
    /// `a + (b - a) * self`
    #[inline(always)]
    pub fn mix(self, a: Self, b: Self) -> Self {
        (b - a).mul_add(self, a)
    }
    /// `1 - self`
    #[inline(always)]
    pub fn inv(self) -> Self {
        Fx8::one() - self
    }
    #[inline(always)]
    pub fn recip(self) -> Self {
        Fx8::one() / self
    }
    #[inline(always)]
    pub fn lane(self, i: usize) -> f32 {
        self.to_array()[i]
    }
    /// Lane `l` gets what lane `l + k` has, round and round.
    #[inline(always)]
    pub fn turned(self, k: usize) -> Self {
        self.arranged(Ix8::from_array([0, 1, 2, 3, 4, 5, 6, 7]) + Ix8::splat(k as i32))
    }
    /// `s[i[l]] = self` for the lanes set in `lanes`.
    #[inline(always)]
    pub fn store_at(self, s: &mut [f32], i: &[u32; 8], lanes: Mx8) {
        let a = self.to_array();
        lanes.each().for_each(|l| s[i[l] as usize] = a[l]);
    }
    #[inline(always)]
    pub fn is_finite(self) -> Mx8 {
        self.abs().lt(Fx8::splat(f32::INFINITY))
    }
}

impl Ix8 {
    /// `s[i[l]]` in lane `l`; indices must be in range.
    #[inline(always)]
    pub fn load_at(s: &[u32], i: &[u32; 8]) -> Self {
        Ix8::from_array(i.map(|k| s[k as usize] as i32))
    }
    /// The first eight numbers of three bytes each, the lowest byte first. Where a row has fewer
    /// there is nothing in the other lanes.
    #[inline(always)]
    pub fn load24(s: &[u8]) -> Self {
        match s.first_chunk() {
            Some(s) => Ix8::from_bytes24(s),
            None => Ix8::from_bytes24(&ended(s)),
        }
    }
    /// The lower three bytes of every lane, for as many as a row has room.
    #[inline(always)]
    pub fn store24(self, s: &mut [u8]) {
        match s.first_chunk_mut() {
            Some(s) => self.to_bytes24(s),
            None => {
                let mut all = [0; 24];
                self.to_bytes24(&mut all);
                s.copy_from_slice(&all[..s.len()]);
            }
        }
    }
}

/// The end of a row that has fewer than `N`, and nothing behind it.
#[cold]
fn ended<T: Copy + Default, const N: usize>(s: &[T]) -> [T; N] {
    std::array::from_fn(|i| s.get(i).copied().unwrap_or_default())
}

impl Mx8 {
    /// Is lane `i` set?
    #[inline(always)]
    pub fn has(self, i: usize) -> bool {
        self.bits() >> i & 1 == 1
    }
    /// Numbers of the lanes that are set.
    #[inline(always)]
    pub fn each(self) -> impl Iterator<Item = usize> {
        let mut bits = self.bits();
        std::iter::from_fn(move || {
            let i = bits.trailing_zeros() as usize;
            bits &= bits.wrapping_sub(1);
            (i < LANES).then_some(i)
        })
    }
}

impl std::fmt::Debug for Fx8 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.to_array())
    }
}
impl std::fmt::Debug for Ix8 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.to_array())
    }
}
impl std::fmt::Debug for Mx8 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:08b}", self.bits())
    }
}
