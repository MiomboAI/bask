//! The air before things: what it adds and what it lets through on the way to them,
//! along all lines of sight that rise equally steeply.

use super::matter::share;
use super::ring::{Ring, AROUND, REACH, STEPS};
use super::{all_around, Gathered, NUMBERS};
use em_base::{Fx8, Ix8, LANES, V3};

/// Every `KEEP`-th step on the way is kept as a distance slice.
const KEEP: usize = 2;
const SLICES: usize = STEPS / KEEP;

/// What it adds and what it lets through, up to each slice.
pub struct Before {
    /// Light gathered, by azimuth and distance, in 16 bits: a view from a hill needs
    /// that for all elevations.
    gain: Vec<u16>,
    /// What a kept number has to be multiplied by.
    scale: f32,
    /// Light let through, the same all around.
    pass: [V3; SLICES],
}

/// Below this a float has nothing in its first four bits, and the next sixteen hold
/// it to a four thousandth of itself, down to a thousand millionth of this.
const HIGH: f32 = 1.0 / (1u128 << 96) as f32;

impl Before {
    /// With the sun as strong as `power`.
    pub fn new(ring: &Ring, power: V3) -> Before {
        let (mut all, mut pass) = (vec![[[0.0; NUMBERS]; SLICES]; AROUND], [V3::ONE; SLICES]);
        ring.things(|i, sum| {
            if (i + 1) % KEEP == 0 {
                let k = i / KEEP;
                pass[k] = share(sum.left);
                for (all, light) in all.chunks_exact_mut(LANES).zip(all_around(sum, power)) {
                    all.iter_mut().zip(&light).for_each(|(all, light)| all[k] = light.0);
                }
            }
        });
        let all = all.as_flattened().as_flattened();
        let most = all.chunks_exact(LANES).fold(Fx8::splat(1e-30), |most, some| most.max(Fx8::load(some))).most();
        let mut gain = vec![0; all.len()];
        for (to, from) in gain.chunks_exact_mut(LANES).zip(all.chunks_exact(LANES)) {
            ((Fx8::load(from) * (HIGH / most)).to_bits() + Ix8::splat(1 << 11)).shr::<12>().store16(to);
        }
        Before { gain, scale: most / HIGH, pass }
    }

    /// Light gathered up to a distance of `km`, a part `on` of the way from the azimuth
    /// `x` to the next one, and light let through.
    #[inline(always)]
    pub fn at(&self, x: usize, on: f32, km: f32) -> (Gathered, V3) {
        let s = (km / REACH as f32).clamp(0.0, 1.0).sqrt() * SLICES as f32;
        let k = (s as usize).min(SLICES - 1);
        // Little air adds light in proportion to its length.
        let f = if k == 0 { s * s } else { s - k as f32 };
        let gain = |x: usize| {
            let i = x * SLICES + k;
            let end = self.gain(i);
            if k == 0 { end.scale(f) } else { self.gain(i - 1).mix(end, f) }
        };
        let start = if k == 0 { V3::ONE } else { self.pass[k - 1] };
        (gain(x).mix(gain(x + 1), on), start.mix(self.pass[k], f))
    }

    /// Share of light let through up to `km`, independent of azimuth.
    #[inline(always)]
    pub fn pass_at(&self, km: f32) -> V3 {
        let s = (km / REACH as f32).clamp(0.0, 1.0).sqrt() * SLICES as f32;
        let k = (s as usize).min(SLICES - 1);
        let f = if k == 0 { s * s } else { s - k as f32 };
        let start = if k == 0 { V3::ONE } else { self.pass[k - 1] };
        start.mix(self.pass[k], f)
    }

    /// First-scatter (molecules and aerosol) gathered up to `lit` km, plus
    /// multi-scatter and transmittance up to `km` km, unpacking only the
    /// channels actually needed at each distance.
    #[inline(always)]
    pub fn shaded_at(&self, x: usize, on: f32, km: f32, lit: f32) -> (Gathered, V3) {
        if km == lit {
            return self.at(x, on, km);
        }
        let s_all = (km / REACH as f32).clamp(0.0, 1.0).sqrt() * SLICES as f32;
        let k_all = (s_all as usize).min(SLICES - 1);
        let f_all = if k_all == 0 { s_all * s_all } else { s_all - k_all as f32 };
        let start_p = if k_all == 0 { V3::ONE } else { self.pass[k_all - 1] };
        let pass = start_p.mix(self.pass[k_all], f_all);

        let s_lit = (lit / REACH as f32).clamp(0.0, 1.0).sqrt() * SLICES as f32;
        let k_lit = (s_lit as usize).min(SLICES - 1);
        let f_lit = if k_lit == 0 { s_lit * s_lit } else { s_lit - k_lit as f32 };

        let mut out = [0.0f32; NUMBERS];
        // Channels 0..6 come from `lit`, channels 6..9 from `km`.
        let i0_lit = x * SLICES + k_lit;
        let i1_lit = i0_lit + SLICES;
        let g0_lit = &self.gain[NUMBERS * i0_lit..][..6];
        let g1_lit = &self.gain[NUMBERS * i1_lit..][..6];
        if k_lit == 0 {
            let w0 = (1.0 - on) * f_lit * self.scale;
            let w1 = on * f_lit * self.scale;
            for c in 0..6 {
                out[c] = f32::from_bits((g0_lit[c] as u32) << 12) * w0 + f32::from_bits((g1_lit[c] as u32) << 12) * w1;
            }
        } else {
            let p0_lit = &self.gain[NUMBERS * (i0_lit - 1)..][..6];
            let p1_lit = &self.gain[NUMBERS * (i1_lit - 1)..][..6];
            for c in 0..6 {
                let a = f32::from_bits((p0_lit[c] as u32) << 12);
                let b = f32::from_bits((g0_lit[c] as u32) << 12);
                let u = a + (b - a) * f_lit;
                let a = f32::from_bits((p1_lit[c] as u32) << 12);
                let b = f32::from_bits((g1_lit[c] as u32) << 12);
                let v = a + (b - a) * f_lit;
                out[c] = (u + (v - u) * on) * self.scale;
            }
        }
        let i0_all = x * SLICES + k_all;
        let i1_all = i0_all + SLICES;
        let g0_all = &self.gain[NUMBERS * i0_all + 6..][..3];
        let g1_all = &self.gain[NUMBERS * i1_all + 6..][..3];
        if k_all == 0 {
            let w0 = (1.0 - on) * f_all * self.scale;
            let w1 = on * f_all * self.scale;
            for c in 0..3 {
                out[6 + c] = f32::from_bits((g0_all[c] as u32) << 12) * w0 + f32::from_bits((g1_all[c] as u32) << 12) * w1;
            }
        } else {
            let p0_all = &self.gain[NUMBERS * (i0_all - 1) + 6..][..3];
            let p1_all = &self.gain[NUMBERS * (i1_all - 1) + 6..][..3];
            for c in 0..3 {
                let a = f32::from_bits((p0_all[c] as u32) << 12);
                let b = f32::from_bits((g0_all[c] as u32) << 12);
                let u = a + (b - a) * f_all;
                let a = f32::from_bits((p1_all[c] as u32) << 12);
                let b = f32::from_bits((g1_all[c] as u32) << 12);
                let v = a + (b - a) * f_all;
                out[6 + c] = (u + (v - u) * on) * self.scale;
            }
        }
        (Gathered(out), pass)
    }

    #[inline(always)]
    fn gain(&self, i: usize) -> Gathered {
        let kept = &self.gain[NUMBERS * i..][..NUMBERS];
        Gathered(std::array::from_fn(|k| f32::from_bits((kept[k] as u32) << 12) * self.scale))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ring::Day;
    use super::*;

    /// At the end of every other step one reads what the lines of sight have gathered
    /// by then, also by the faint light of the moon.
    #[test]
    fn sixteen_bits_are_enough() {
        let (day, power) = (Day::new(0.1, 2.0, V3::splat(0.3)), V3::splat(2e-6));
        let ring = Ring::new(&day, 0.02);
        let before = Before::new(&ring, power);
        ring.things(|i, sum| {
            if (i + 1) % KEEP != 0 {
                return;
            }
            let km = REACH as f32 * ((i + 1) as f32 / STEPS as f32).powi(2);
            for (a, want) in all_around(sum, power).flatten().enumerate() {
                let x = a.min(AROUND - 2);
                let (got, pass) = before.at(x, (a - x) as f32, km);
                let near = |a: f32, b: f32| (a - b).abs() <= b * (1.0 / 4000.0) + before.scale * HIGH * 1e-9;
                assert!(got.0.iter().zip(&want.0).all(|(a, b)| near(*a, *b)), "{i} {a}: {:?} {:?}", got.0, want.0);
                assert!((pass - share(sum.left)).len() < 1e-5, "{i}: {pass:?}");
            }
        });
    }

    /// Close by, twice as much air adds twice as much light and takes twice as much away.
    #[test]
    fn a_little_air_counts_by_its_length() {
        let before = Before::new(&Ring::new(&Day::new(0.5, 1.0, V3::splat(0.3)), 0.1), V3::ONE);
        let [(gain, pass), (more, less)] = [0.1, 0.2].map(|km| before.at(20, 0.5, km));
        assert!(gain.0.iter().zip(&more.0).all(|(gain, more)| *gain > 0.0 && (gain * 2.0 - more).abs() < 1e-5 * more), "{:?} {:?}", gain.0, more.0);
        assert!(((V3::ONE - pass) * 2.0 - (V3::ONE - less)).len() < 1e-6 && less.max_comp() < 1.0, "{pass:?} {less:?}");
    }
}
