//! Elementary functions on `Fx8`. Single-precision accurate to a few ulp over
//! the ranges the renderer uses; no special handling of NaN inputs.

use super::*;

/// Horner evaluation, highest power first.
#[inline(always)]
fn poly<const N: usize>(x: Fx8, c: [f32; N]) -> Fx8 {
    let mut r = Fx8::splat(c[0]);
    for &k in &c[1..] {
        r = r.mul_add(x, Fx8::splat(k));
    }
    r
}

impl Fx8 {
    /// e^x, saturating outside +-87.
    #[inline(always)]
    pub fn exp(self) -> Self {
        let x = self.clamp(-87.0, 88.0);
        let n = (x * std::f32::consts::LOG2_E).round();
        let r = n.mul_add(Fx8::splat(-0.693_359_4), x);
        let r = n.mul_add(Fx8::splat(2.121_944_4e-4), r);
        let p = poly(r, [1.987_569_1e-4, 1.398_199_9e-3, 8.333_452e-3, 4.166_579_6e-2, 1.666_666_5e-1, 0.5]);
        let y = p.mul_add(r * r, r) + 1.0;
        // Times two to the power of `n`.
        (y.to_bits() + n.to_int().shl::<23>()).from_bits()
    }

    /// Natural logarithm; x <= 0 returns a large negative number.
    #[inline(always)]
    pub fn ln(self) -> Self {
        let b = self.max(Fx8::splat(f32::MIN_POSITIVE)).to_bits();
        // Bits counted from those of the root of a half: what their exponent says is how often to
        // halve or double, and without that a number between this root and that of two is left.
        let whole = (b - Ix8::splat(std::f32::consts::FRAC_1_SQRT_2.to_bits() as i32)) & Ix8::splat(!0x007f_ffff);
        let m = (b - whole).from_bits() - 1.0;
        let e = whole.to_float();
        const ONCE: f32 = 1.0 / 8_388_608.0;
        let z = m * m;
        let p = poly(
            m,
            [
                7.037_683_6e-2,
                -1.151_461e-1,
                1.167_699_9e-1,
                -1.242_014_1e-1,
                1.424_932_3e-1,
                -1.666_805_8e-1,
                2.000_071_5e-1,
                -2.499_999_4e-1,
                3.333_333e-1,
            ],
        );
        // Half of `z` and the larger part of the logarithm of two, which has few digits, are exact.
        let y = z.mul_add(Fx8::splat(-0.5), p * m * z + e * (-2.121_944_4e-4 * ONCE));
        e.mul_add(Fx8::splat(0.693_359_4 * ONCE), m + y)
    }

    /// `self^p` for non-negative bases.
    #[inline(always)]
    pub fn powf(self, p: Fx8) -> Self {
        let r = (self.ln() * p).exp();
        self.le(Fx8::zero()).select(Fx8::zero(), r)
    }

    #[inline(always)]
    pub fn sin_cos(self) -> (Self, Self) {
        // Reduce to [-pi/4, pi/4] with a three-part pi/2.
        let q = (self * std::f32::consts::FRAC_2_PI).round();
        let r = q.mul_add(Fx8::splat(-1.570_312_5), self);
        let r = q.mul_add(Fx8::splat(-4.837_513e-4), r);
        let r = q.mul_add(Fx8::splat(-7.549_79e-8), r);
        let z = r * r;
        let s = poly(z, [-1.951_529_6e-4, 8.332_161e-3, -1.666_665_5e-1]).mul_add(z * r, r);
        let c = poly(z, [2.443_315_7e-5, -1.388_731_6e-3, 4.166_664_6e-2]) * z * z - z * 0.5 + 1.0;
        let qi = q.to_int();
        let one = Ix8::splat(1);
        let swap = (qi & one).eq(one);
        let sin_sign = (qi & Ix8::splat(2)).shl::<30>();
        let cos_sign = ((qi + one) & Ix8::splat(2)).shl::<30>();
        let s0 = swap.select(c, s);
        let c0 = swap.select(s, c);
        ((s0.to_bits() ^ sin_sign).from_bits(), (c0.to_bits() ^ cos_sign).from_bits())
    }

    #[inline(always)]
    pub fn sin(self) -> Self {
        self.sin_cos().0
    }

    #[inline(always)]
    pub fn cos(self) -> Self {
        self.sin_cos().1
    }

    /// Four-quadrant arctangent of `self / x`.
    #[inline(always)]
    pub fn atan2(self, x: Fx8) -> Self {
        let (ay, ax) = (self.abs(), x.abs());
        let hi = ax.max(ay).max(Fx8::splat(1e-30));
        let a = ax.min(ay) / hi;
        let z = a * a;
        let p = poly(
            z,
            [
                2.866_226e-3, -1.616_573_7e-2, 4.290_961_4e-2, -7.528_964e-2, 1.065_626_4e-1, -1.420_889_9e-1,
                1.999_355_1e-1, -3.333_314_5e-1,
            ],
        );
        let r = p.mul_add(z * a, a);
        let r = ay.gt(ax).select(Fx8::splat(std::f32::consts::FRAC_PI_2) - r, r);
        let r = x.lt(Fx8::zero()).select(Fx8::splat(std::f32::consts::PI) - r, r);
        r.copysign(self)
    }

    #[inline(always)]
    pub fn acos(self) -> Self {
        let x = self.clamp(-1.0, 1.0);
        (Fx8::one() - x * x).max(Fx8::zero()).sqrt().atan2(x)
    }

    #[inline(always)]
    pub fn asin(self) -> Self {
        let x = self.clamp(-1.0, 1.0);
        x.atan2((Fx8::one() - x * x).max(Fx8::zero()).sqrt())
    }

    /// Cubic step between `a` and `b`.
    #[inline(always)]
    pub fn smoothstep(self, a: Fx8, b: Fx8) -> Self {
        let d = b - a;
        let safe = d.abs().lt(Fx8::splat(1e-12)).select(Fx8::splat(1e-12), d);
        let x = ((self - a) / safe).saturate();
        x * x * (Fx8::splat(3.0) - x * 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, lo: f32, hi: f32, tol: f32, f: impl Fn(Fx8) -> Fx8, g: impl Fn(f32) -> f32) {
        for k in 0..4000 {
            let x = lo + (hi - lo) * k as f32 / 3999.0;
            let (a, b) = (f(Fx8::splat(x)).lane(3), g(x));
            assert!((a - b).abs() <= tol * b.abs().max(1.0), "{name}({x}) = {a}, want {b}");
        }
    }

    #[test]
    fn matches_std() {
        check("exp", -20.0, 20.0, 3e-6, |x| x.exp(), f32::exp);
        check("ln", 1e-6, 1e4, 2e-6, |x| x.ln(), f32::ln);
        check("sin", -200.0, 200.0, 3e-6, |x| x.sin(), f32::sin);
        check("cos", -200.0, 200.0, 3e-6, |x| x.cos(), f32::cos);
        check("acos", -1.0, 1.0, 2e-6, |x| x.acos(), f32::acos);
        check("asin", -1.0, 1.0, 2e-6, |x| x.asin(), f32::asin);
        for (y, x) in [(1.0f32, 2.0f32), (-1.0, 2.0), (1.0, -2.0), (-3.0, -0.1), (0.0, -1.0), (5.0, 0.0)] {
            let a = Fx8::splat(y).atan2(Fx8::splat(x)).lane(0);
            assert!((a - y.atan2(x)).abs() < 2e-6, "atan2({y},{x}) = {a}");
        }
        let p = Fx8::splat(2.5).powf(Fx8::splat(3.2)).lane(1);
        assert!((p - 2.5f32.powf(3.2)).abs() < 1e-4);
    }

    /// Wherever a logarithm begins with another power of two, and an exponential with another
    /// multiple of its logarithm, both are as good as in between, from the smallest numbers to the
    /// greatest. Beyond these they stay what they are at the end.
    #[test]
    fn powers_of_two_meet_without_a_step() {
        let near = |x: f32| (0..5).map(move |k| f32::from_bits(x.to_bits() + k - 2));
        for k in -125..127 {
            let power = f32::from_bits(((k + 127) << 23) as u32);
            for x in near(power).chain(near(power * std::f32::consts::FRAC_1_SQRT_2)) {
                let (got, want) = (Fx8::splat(x).ln().lane(5), (x as f64).ln());
                assert!((got as f64 - want).abs() < 1.5e-7 * want.abs().max(1.0), "ln({x}) = {got}, want {want}");
            }
            for x in near((k as f32 + 0.5) * std::f32::consts::LN_2) {
                let (got, want) = (Fx8::splat(x).exp().lane(5), (x as f64).exp());
                assert!((got as f64 / want - 1.0).abs() < 2e-7, "exp({x}) = {got}, want {want}");
            }
        }
        let ends = [-1e9, -87.0, 88.0, 1e9].map(|x| Fx8::splat(x).exp().lane(0));
        assert!(ends[0] == ends[1] && ends[0] > 0.0 && ends[2] == ends[3] && ends[2].is_finite(), "{ends:?}");
        assert!(Fx8::splat(-1.0).ln().lane(0) == Fx8::zero().ln().lane(0) && Fx8::zero().ln().lane(0) < -87.0);
    }

    #[test]
    fn rows_of_three_become_columns() {
        let rows: [[u32; 3]; 8] = std::array::from_fn(|l| [l as u32, 100 + l as u32, u32::MAX - l as u32]);
        for (c, column) in columns3(&rows).into_iter().enumerate() {
            assert_eq!(column.to_array().map(|i| i as u32), rows.map(|r| r[c]), "{c}");
        }
    }

    #[test]
    fn indexed_loads_and_stores_agree_with_scalars() {
        let src: Vec<crate::V3> = (0..20).map(|i| crate::v3(i as f32, i as f32 + 0.25, -(i as f32))).collect();
        let flat: Vec<f32> = src.iter().map(|v| v.y).collect();
        // The second set touches the last element, which has nothing after it.
        for i in [[3u32, 0, 7, 7, 12, 18, 1, 2], [19, 4, 19, 0, 5, 6, 19, 11]] {
            let v = V3x8::load_at(&src, &i);
            let y = Fx8::load_at(&flat, &i);
            assert!((0..8).all(|l| v.lane(l) == src[i[l] as usize] && y.lane(l) == flat[i[l] as usize]));
        }
        let i = [2u32, 19, 5, 0, 8, 11, 3, 6];
        let mut dst = vec![crate::V3::ONE; 20];
        let some = Mx8::from_bits(0b0101_1011);
        V3x8::load_at(&src, &i).store_at(&mut dst, &i, some);
        assert!(some.each().eq([0, 1, 3, 4, 6]) && Mx8::splat(true).each().eq(0..8) && Mx8::splat(false).each().next().is_none());
        for (k, d) in dst.iter().enumerate() {
            let lane = i.iter().position(|&x| x as usize == k).filter(|&l| some.has(l));
            assert_eq!(*d, if lane.is_some() { src[k] } else { crate::V3::ONE }, "element {k}");
        }
        let rows: [[f32; 8]; 8] = std::array::from_fn(|r| std::array::from_fn(|c| (r * 8 + c) as f32));
        let cols = columns8(std::array::from_fn(|r| &rows[r]));
        assert!((0..64).all(|k| cols[k % 8].lane(k / 8) == k as f32));
        assert_eq!(Mx8::from_bits(0b1010_0110).bits(), 0b1010_0110);
    }

    #[test]
    #[should_panic(expected = "index out of")]
    fn indexed_loads_check_their_range() {
        V3x8::load_at(&[crate::V3::ONE; 9], &[0, 1, 2, 3, 4, 5, 9, 7]);
    }

    #[test]
    fn integer_ops() {
        let v = [1, 2, 3, 0x1234_5678, -1, 77, 1 << 30, 0];
        let r = Ix8::from_array(v).reverse_bits().to_array();
        for i in 0..8 {
            assert_eq!(r[i], v[i].reverse_bits());
        }
        assert_eq!(Mx8::first(3).bits(), 0b111);
        // Bytes are compared as they are, without a sign, and each by itself.
        let word = |bytes: [u8; 4]| Ix8::splat(i32::from_le_bytes(bytes));
        let like = |o: [u8; 4]| word([10, 250, 0, 7]).like(word(o), word([3, 3, 0, 255])).bits();
        assert_eq!([[10, 250, 0, 7], [13, 247, 0, 250], [7, 253, 0, 0]].map(like), [0xff; 3]);
        assert_eq!([[14, 250, 0, 7], [6, 250, 0, 7], [10, 246, 0, 7], [10, 254, 0, 7], [10, 250, 1, 7]].map(like), [0; 5]);
        let (a, b) = (word([10, 250, 0, 7]), word([13, 4, 0, 250]));
        assert_eq!((a.bytes_apart(b).to_array(), a.bytes_added(b).to_array()), (word([3, 246, 0, 243]).to_array(), word([23, 254, 0, 255]).to_array()));
        // Three of the four bytes of each go into a row, and nothing beyond them.
        let mut row = [7; 25];
        Ix8::from_array(std::array::from_fn(|l| i32::from_le_bytes([1, 2, 3, 100].map(|k| k + 10 * l as u8)))).store24(&mut row);
        assert!((0..24).all(|i| row[i] as usize == i % 3 + 1 + i / 3 * 10) && row[24] == 7, "{row:?}");
        let s = [10.0, 11.0, 12.0];
        let g = Fx8::gather(&s, Ix8::from_array([0, 1, 2, 3, -1, 0, 1, 2])).to_array();
        assert_eq!(g, [10.0, 11.0, 12.0, 12.0, 12.0, 10.0, 11.0, 12.0]);
    }

    /// They are read and written from anywhere in a row, and nothing beyond its end.
    #[test]
    fn three_bytes_make_a_number() {
        let row: Vec<u8> = (0..60).map(|i| (i * 37 + 5) as u8).collect();
        for from in (0..60).step_by(3) {
            let (end, v) = ((from + 24).min(60), Ix8::load24(&row[from..]).to_array());
            let want = |l: usize| row[from..].chunks(3).nth(l).map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], 0]));
            assert!((0..8).all(|l| v[l] == want(l)), "from {from}: {v:?}");
            let mut back = vec![7; 60];
            (Ix8::from_array(v) | Ix8::splat(0x5500_0000)).store24(&mut back[from..]);
            assert!(back[from..end] == row[from..end] && back[end..].iter().all(|b| *b == 7), "from {from}: {back:?}");
        }
    }
}
