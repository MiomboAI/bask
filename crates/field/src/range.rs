//! A range of mountains that has been worn once and is looked at at any size.

use crate::erosion::{worn, SIDE};
use crate::noise::Noise;
use em_base::{Fx8, Ix8, V3x8};
use std::sync::LazyLock;

/// Root mean square of the slopes.
const STEEP: f32 = 1.3;

/// One mip level of `Range`: offset into `Range::h`, grid side and precomputed
/// spline coordinate constants.
#[derive(Copy, Clone)]
struct Level {
    from: i32,
    n: i32,
    last: i32,
    per: f32,
    shift: f32,
}

/// The finished piece at every size of mesh, the finest first.
pub struct Range {
    h: Vec<f32>,
    levels: Vec<Level>,
    bounds: [f32; 2],
}

impl Range {
    fn new() -> Range {
        let (side, mut h) = worn();
        let bounds = h.iter().fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], &v| [lo.min(v), hi.max(v)]);
        h.reserve(side * side / 3 + 64);
        let make = |from: usize, n: usize| Level {
            from: from as i32,
            n: n as i32,
            last: n as i32 - 1,
            per: n as f32 * (1.0 / SIDE),
            // Points of coarser levels lie in the middle of those they stand for.
            shift: (side as f32 / n as f32).recip() * 0.5 - 0.5,
        };
        let mut levels = vec![make(0, side)];
        while let Some(&lv) = levels.last().filter(|l| l.n > 8) {
            let (from, n) = (lv.from as usize, lv.n as usize);
            let m = n / 2;
            let dst = h.len();
            levels.push(make(dst, m));
            h.resize(dst + m * m, 0.0);
            for z in 0..m {
                let r0 = from + 2 * z * n;
                let r1 = r0 + n;
                let out = dst + z * m;
                for x in 0..m {
                    let x2 = 2 * x;
                    h[out + x] = 0.25 * (h[r0 + x2] + h[r0 + x2 + 1] + h[r1 + x2] + h[r1 + x2 + 1]);
                }
            }
        }
        Range { h, levels, bounds }
    }

    fn side(&self) -> usize {
        self.levels[0].n as usize
    }

    /// Height (and slopes when `G`) on one mip level shared by all eight lanes.
    #[inline(never)]
    fn level_uniform<const G: bool>(&self, x: Fx8, z: Fx8, idx: usize) -> [Fx8; 3] {
        let lv = self.levels[idx];
        let start = lv.from as usize;
        let slice = &self.h[start..start + (lv.n * lv.n) as usize];
        let per = Fx8::splat(lv.per);
        let shift = Fx8::splat(lv.shift);
        let (x, z) = (x * per + shift, z * per + shift);
        let (cx, cz) = (x.round(), z.round());
        let (fx, fz) = (x - cx, z - cz);
        let (ax, bx) = (Fx8::splat(0.5) - fx, fx + 0.5);
        let wx = [ax * ax * 0.5, Fx8::splat(0.75) - fx * fx, bx * bx * 0.5];
        let (az, bz) = (Fx8::splat(0.5) - fz, fz + 0.5);
        let wz = [az * az * 0.5, Fx8::splat(0.75) - fz * fz, bz * bz * 0.5];
        let last = Ix8::splat(lv.last);
        let n = Ix8::splat(lv.n);
        let (cx, cz) = (cx.to_int(), cz.to_int());
        let col = [(cx + Ix8::splat(-1)) & last, cx & last, (cx + Ix8::splat(1)) & last];
        if !G {
            let mut out0 = Fx8::zero();
            for j in 0..3 {
                let row = ((cz + Ix8::splat(j as i32 - 1)) & last) * n;
                let h = Fx8::gather(slice, row + col[0]) * wx[0]
                    + Fx8::gather(slice, row + col[1]) * wx[1]
                    + Fx8::gather(slice, row + col[2]) * wx[2];
                out0 += h * wz[j];
            }
            [out0, Fx8::zero(), Fx8::zero()]
        } else {
            let dx = [-ax, fx * -2.0, bx];
            let dz = [-az, fz * -2.0, bz];
            let mut out = [Fx8::zero(); 3];
            for j in 0..3 {
                let row = ((cz + Ix8::splat(j as i32 - 1)) & last) * n;
                let (mut h, mut s) = (Fx8::zero(), Fx8::zero());
                for i in 0..3 {
                    let v = Fx8::gather(slice, row + col[i]);
                    h += v * wx[i];
                    s += v * dx[i];
                }
                out[0] += h * wz[j];
                out[1] += s * wz[j];
                out[2] += h * dz[j];
            }
            [out[0], out[1] * per, out[2] * per]
        }
    }

    /// Height (and slopes when `G`) on level `l`, from the nine points around.
    #[inline(never)]
    fn level<const G: bool>(&self, x: Fx8, z: Fx8, l: Ix8) -> [Fx8; 3] {
        let arr = l.to_array();
        if l.eq(Ix8::splat(arr[0])).bits() == 0xff {
            return self.level_uniform::<G>(x, z, arr[0] as usize);
        }
        let lvs = arr.map(|k| self.levels[k as usize]);
        let from = Ix8::from_array(lvs.map(|lv| lv.from));
        let n = Ix8::from_array(lvs.map(|lv| lv.n));
        let last = Ix8::from_array(lvs.map(|lv| lv.last));
        let per = Fx8::from_array(lvs.map(|lv| lv.per));
        let shift = Fx8::from_array(lvs.map(|lv| lv.shift));
        let (x, z) = (x * per + shift, z * per + shift);
        let (cx, cz) = (x.round(), z.round());
        let (fx, fz) = (x - cx, z - cz);
        let (ax, bx) = (Fx8::splat(0.5) - fx, fx + 0.5);
        let wx = [ax * ax * 0.5, Fx8::splat(0.75) - fx * fx, bx * bx * 0.5];
        let (az, bz) = (Fx8::splat(0.5) - fz, fz + 0.5);
        let wz = [az * az * 0.5, Fx8::splat(0.75) - fz * fz, bz * bz * 0.5];
        let (cx, cz) = (cx.to_int(), cz.to_int());
        let col = [(cx + Ix8::splat(-1)) & last, cx & last, (cx + Ix8::splat(1)) & last];
        if !G {
            let mut out0 = Fx8::zero();
            for j in 0..3 {
                let row = from + ((cz + Ix8::splat(j as i32 - 1)) & last) * n;
                let h = Fx8::gather(&self.h, row + col[0]) * wx[0]
                    + Fx8::gather(&self.h, row + col[1]) * wx[1]
                    + Fx8::gather(&self.h, row + col[2]) * wx[2];
                out0 += h * wz[j];
            }
            [out0, Fx8::zero(), Fx8::zero()]
        } else {
            let dx = [-ax, fx * -2.0, bx];
            let dz = [-az, fz * -2.0, bz];
            let mut out = [Fx8::zero(); 3];
            for j in 0..3 {
                let row = from + ((cz + Ix8::splat(j as i32 - 1)) & last) * n;
                let (mut h, mut s) = (Fx8::zero(), Fx8::zero());
                for i in 0..3 {
                    let v = Fx8::gather(&self.h, row + col[i]);
                    h += v * wx[i];
                    s += v * dx[i];
                }
                out[0] += h * wz[j];
                out[1] += s * wz[j];
                out[2] += h * dz[j];
            }
            [out[0], out[1] * per, out[2] * per]
        }
    }

    /// Height (and slopes when `G`) along x and z, as seen in samples `width` wide.
    fn at<const G: bool>(&self, x: Fx8, z: Fx8, width: Fx8) -> [Fx8; 3] {
        let scaled = width * (self.side() as f32 / SIDE);
        if scaled.most() <= 1.0 {
            return self.level_uniform::<G>(x, z, 0);
        }
        let l = scaled.max(Fx8::one()).ln() * std::f32::consts::LOG2_E;
        let l = l.min(Fx8::splat(self.levels.len() as f32 - 1.001));
        let low = l.floor();
        let frac = l - low;
        let low_i = low.to_int();
        let a = self.level::<G>(x, z, low_i);
        if frac.most() == 0.0 {
            return a;
        }
        let b = self.level::<G>(x, z, low_i + Ix8::splat(1));
        if !G {
            [frac.mix(a[0], b[0]), Fx8::zero(), Fx8::zero()]
        } else {
            std::array::from_fn(|k| frac.mix(a[k], b[k]))
        }
    }
}

/// Too long to write down, but as constant as any other number here.
static RANGE: LazyLock<Range> = LazyLock::new(Range::new);

/// Conservative `[min, max]` height bounds across the worn mountain tile.
pub(crate) fn bounds() -> [f32; 2] {
    RANGE.bounds
}

/// Height of worn mountains in [0, 1], one of them about as wide as a unit;
/// what is smaller than `1 / 2^detail` of that is left out. Works on x and z; y
/// picks another range.
#[inline(never)]
pub fn eroded<const G: bool>(p: V3x8, width: Fx8, detail: u32) -> Noise {
    let other = p.y.floor();
    let width = width.max(Fx8::splat(em_base::power(0.5, detail as i32)));
    let [v, gx, gz] = RANGE.at::<G>(p.x + other * 1.37, p.z - other * 0.83, width);
    // What is left out rises and falls by about as much as slopes of this
    // steepness do over a sample.
    let lost = width * (0.3 * STEEP);
    let lost_slope = width / (width + 0.05) * (0.5 * STEEP * STEEP);
    let g = if G { V3x8::new(gx, Fx8::zero(), gz) } else { V3x8::zero() };
    Noise { v, lost: lost * lost, lost_slope, g }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(k: i32) -> V3x8 {
        let f = |s: f64| Fx8::from_array(std::array::from_fn(|i| (((k * 8 + i as i32) as f64 * s).fract() * 40.0) as f32));
        V3x8::new(f(0.754_877_666), Fx8::splat(0.5), f(0.569_840_291))
    }

    fn all(v: Fx8) -> impl Iterator<Item = f32> {
        v.to_array().into_iter()
    }

    #[test]
    fn heights_stay_in_range_and_slopes_are_theirs() {
        let (mut lo, mut hi, mut off) = (f32::MAX, f32::MIN, 0);
        let (w, e) = (Fx8::zero(), 4e-4);
        for k in 0..1000 {
            let n = eroded::<true>(at(k), w, 12);
            (lo, hi) = (lo.min(n.v.least()), hi.max(n.v.most()));
            let aside = |d: f32| eroded::<false>(at(k) + V3x8::new(Fx8::splat(d), w, w), w, 12).v;
            off += all((aside(e) - aside(-e)) * (0.5 / e) - n.g.x).filter(|d| d.abs() > 0.3).count();
        }
        assert!(lo >= 0.0 && hi < 1.0 && hi > 0.6, "{lo} {hi}");
        // Ridges have two slopes.
        assert!(off < 400, "{off} of 8000 slopes differ");
    }

    #[test]
    fn mountains_have_sharp_crests_and_open_valleys() {
        // Land that is as often above as below its surroundings is noise;
        // water leaves narrow crests between wide faces, and flat ground
        // where it comes to rest.
        let (w, wide) = (Fx8::zero(), Fx8::splat(0.25));
        let heights: Vec<f32> = (0..1000).flat_map(|k| all(eroded::<false>(at(k), w, 12).v)).collect();
        let mean = heights.iter().sum::<f32>() / heights.len() as f32;
        let low = heights.iter().filter(|h| **h < mean).count() as f32 / heights.len() as f32;
        assert!(low > 0.55, "{low} of the land lies below its mean height");
        let mass = |k| eroded::<false>(at(k), wide, 12).v;
        let near = |k| all(mass(k) - eroded::<false>(at(k), w, 12).v).map(|d| d * d).sum::<f32>();
        let rough = (0..1000).map(near).sum::<f32>() / 8000.0;
        assert!(rough.sqrt() > 0.02, "{rough}");
    }
}
