//! Whole numbers longer than the machine has them: `W` of 256 bits, in which places and planes
//! are kept, and `Long` of 640 for the few products of three of those.

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct W {
    hi: i128,
    lo: u128,
}

/// The remainders that stand for long numbers in a table are of a division by this prime.
pub const PRIME: u64 = (1 << 61) - 1;

impl W {
    pub fn of(a: i128) -> W {
        W { hi: a >> 127, lo: a as u128 }
    }

    pub fn product(a: i128, b: i128) -> W {
        let w = W::whole(a.unsigned_abs(), b.unsigned_abs());
        if (a < 0) != (b < 0) { -w } else { w }
    }

    fn whole(a: u128, b: u128) -> W {
        let low = u64::MAX as u128;
        let (a0, a1, b0, b1) = (a & low, a >> 64, b & low, b >> 64);
        if a1 == 0 && b1 == 0 {
            return W { hi: 0, lo: a0 * b0 };
        }
        let (p00, p01, p10, p11) = (a0 * b0, a0 * b1, a1 * b0, a1 * b1);
        let mid = (p00 >> 64) + (p01 & low) + (p10 & low);
        W { hi: (p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64)) as i128, lo: (p00 & low) | (mid << 64) }
    }

    /// -1, 0 or 1.
    pub fn sign(self) -> i32 {
        if self.hi < 0 { -1 } else { (self.hi != 0 || self.lo != 0) as i32 }
    }

    /// Off by no more than the last digit that the other kind of number has.
    pub fn real(self) -> f64 {
        const HIGH: f64 = 340_282_366_920_938_463_463_374_607_431_768_211_456.0;
        if self.hi < 0 {
            return -(-self).real();
        }
        self.hi as f64 * HIGH + self.lo as f64
    }

    /// The remainder after division by `PRIME`.
    pub fn rest(self) -> u64 {
        let w = if self.hi < 0 { -self } else { self };
        // Of a power of two only what its exponent leaves over after 61 counts.
        let part = |n: u128| (n as u64 & PRIME) + ((n >> 61) as u64 & PRIME) + (n >> 122) as u64;
        let rest = part(part(w.lo) as u128 + ((part(w.hi as u128) as u128) << 6)) % PRIME;
        if self.hi < 0 && rest > 0 { PRIME - rest } else { rest }
    }

    fn parts(self) -> [u64; 4] {
        [self.lo as u64, (self.lo >> 64) as u64, self.hi as u64, (self.hi >> 64) as u64]
    }
}

impl Neg for W {
    type Output = W;
    fn neg(self) -> W {
        let lo = (!self.lo).wrapping_add(1);
        W { hi: (!self.hi).wrapping_add((lo == 0) as i128), lo }
    }
}

impl Add for W {
    type Output = W;
    fn add(self, o: W) -> W {
        let (lo, over) = self.lo.overflowing_add(o.lo);
        W { hi: self.hi.wrapping_add(o.hi).wrapping_add(over as i128), lo }
    }
}

impl Sub for W {
    type Output = W;
    fn sub(self, o: W) -> W {
        self + -o
    }
}

impl Mul<i128> for W {
    type Output = W;
    fn mul(self, b: i128) -> W {
        let minus = (self.hi < 0) != (b < 0);
        let (a, b) = (if self.hi < 0 { -self } else { self }, b.unsigned_abs());
        let low = W::whole(a.lo, b);
        let w = W { hi: low.hi.wrapping_add((a.hi as u128).wrapping_mul(b) as i128), lo: low.lo };
        if minus { -w } else { w }
    }
}

/// `a * b` in the remainders of `PRIME`.
pub fn times(a: u64, b: u64) -> u64 {
    let w = a as u128 * b as u128;
    let sum = (w as u64 & PRIME) + (w >> 61) as u64;
    if sum >= PRIME { sum - PRIME } else { sum }
}

/// What gives 1 when it is multiplied by `a`, which is not 0.
pub fn inverse(a: u64) -> u64 {
    if a == 1 {
        return 1;
    }
    // By Fermat it is the power PRIME - 2. That has 59 binary digits of 1, a 0 and a 1, and
    // powers of so many of them are made of those of fewer.
    let longer = |power: u64, by: u32| (0..by).fold(power, |p, _| times(p, p));
    let two = times(longer(a, 1), a);
    let three = times(longer(two, 1), a);
    let six = times(longer(three, 3), three);
    let seven = times(longer(six, 1), a);
    let fourteen = times(longer(seven, 7), seven);
    let some = times(longer(fourteen, 14), fourteen);
    let more = times(longer(some, 28), some);
    times(longer(times(longer(more, 3), three), 2), a)
}

const PARTS: usize = 10;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Long([u64; PARTS]);

impl Long {
    pub fn sign(self) -> i32 {
        if self.0[PARTS - 1] >> 63 == 1 { -1 } else { self.0.iter().any(|p| *p != 0) as i32 }
    }
}

impl From<W> for Long {
    fn from(w: W) -> Long {
        let mut parts = [if w.hi < 0 { u64::MAX } else { 0 }; PARTS];
        parts[..4].copy_from_slice(&w.parts());
        Long(parts)
    }
}

impl Neg for Long {
    type Output = Long;
    fn neg(self) -> Long {
        let mut over = true;
        Long(self.0.map(|p| {
            let (p, more) = (!p).overflowing_add(over as u64);
            over = more;
            p
        }))
    }
}

impl Add for Long {
    type Output = Long;
    fn add(mut self, o: Long) -> Long {
        let mut over = 0;
        for (a, b) in self.0.iter_mut().zip(o.0) {
            let sum = *a as u128 + b as u128 + over;
            (*a, over) = (sum as u64, sum >> 64);
        }
        self
    }
}

impl Sub for Long {
    type Output = Long;
    fn sub(self, o: Long) -> Long {
        self + -o
    }
}

impl Mul<W> for Long {
    type Output = Long;
    fn mul(self, b: W) -> Long {
        let minus = (self.sign() < 0) != (b.hi < 0);
        let a = if self.sign() < 0 { -self } else { self };
        let b = if b.hi < 0 { -b } else { b };
        let mut out = [0u64; PARTS];
        for (i, y) in b.parts().into_iter().enumerate().filter(|(_, y)| *y != 0) {
            let mut over = 0;
            for (to, x) in out[i..].iter_mut().zip(a.0) {
                let sum = x as u128 * y as u128 + *to as u128 + over;
                (*to, over) = (sum as u64, sum >> 64);
            }
        }
        let w = Long(out);
        if minus { -w } else { w }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIG: i128 = 0x7edc_ba98_7654_3210_0123_4567_89ab_cdef;

    #[test]
    fn long_products_have_the_right_digits() {
        // (a + b)(a - b) = aa - bb, in both kinds.
        for (a, b) in [(BIG, 12_345), (-BIG, BIG / 3), (3, -7), (1 << 100, (1 << 99) + 1)] {
            let (sum, less) = (a / 2 + b / 2, a / 2 - b / 2);
            let square = |n: i128| W::product(n, n);
            assert_eq!(W::product(sum, less), square(a / 2) - square(b / 2));
            let (s, l) = (W::product(sum, a), W::product(less, b));
            assert_eq!(Long::from(s) * l * l, Long::from(l) * s * l);
            assert_eq!((Long::from(s) * l + Long::from(s) * -l).sign(), 0);
            assert_eq!((Long::from(s) * l).sign(), s.sign() * l.sign());
            assert_eq!(W::of(a) * b, W::product(a, b));
            assert!((W::product(a, b).real() / (a as f64 * b as f64) - 1.0).abs() < 1e-15);
        }
    }

    #[test]
    fn remainders_are_those_of_the_prime() {
        let rest = |n: i128| n.rem_euclid(PRIME as i128) as u64;
        for a in [0, 1, -1, 77, BIG, -BIG, PRIME as i128, 1 << 90] {
            assert_eq!(W::of(a).rest(), rest(a));
            assert_eq!(W::product(a, BIG).rest(), times(rest(a), rest(BIG)));
            if rest(a) != 0 {
                assert_eq!(times(inverse(rest(a)), rest(a)), 1);
            }
        }
    }
}
