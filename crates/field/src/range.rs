//! A range of mountains that has been worn once and is looked at at any size.

use crate::erosion::{worn, SIDE};
use crate::noise::Noise;
use em_base::{Fx8, Ix8, V3x8};
use std::sync::LazyLock;

/// Root mean square of the slopes.
const STEEP: f32 = 1.3;

/// The finished piece at every size of mesh, the finest first.
pub struct Range {
    h: Vec<f32>,
    /// Where each level begins, and how many points are along its sides.
    levels: Vec<(usize, usize)>,
}

impl Range {
    fn new() -> Range {
        let (side, mut h) = worn();
        let mut levels = vec![(0, side)];
        while let Some(&(from, n)) = levels.last().filter(|l| l.1 > 8) {
            let m = n / 2;
            levels.push((h.len(), m));
            for i in 0..m * m {
                let (x, z) = (2 * (i % m), 2 * (i / m));
                h.push(0.25 * [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|(a, b)| h[from + (z + b) * n + x + a]).sum::<f32>());
            }
        }
        Range { h, levels }
    }

    fn side(&self) -> usize {
        self.levels[0].1
    }

    /// Height and its slopes on level `l`, from the nine points around.
    fn level(&self, x: Fx8, z: Fx8, l: Ix8) -> [Fx8; 3] {
        let l = l.to_array().map(|l| self.levels[l as usize]);
        let from = Ix8::from_array(l.map(|l| l.0 as i32));
        let n = Ix8::from_array(l.map(|l| l.1 as i32));
        let per = n.to_float() * (1.0 / SIDE);
        // Points of coarser levels lie in the middle of those they stand for.
        let shift = (Fx8::splat(self.side() as f32) / n.to_float()).recip() * 0.5 - 0.5;
        let (x, z) = (x * per + shift, z * per + shift);
        let (cx, cz) = (x.round(), z.round());
        let spline = |f: Fx8| {
            let (a, b) = (Fx8::splat(0.5) - f, f + 0.5);
            ([a * a * 0.5, Fx8::splat(0.75) - f * f, b * b * 0.5], [-a, f * -2.0, b])
        };
        let ((wx, dx), (wz, dz)) = (spline(x - cx), spline(z - cz));
        let last = n - Ix8::splat(1);
        let (cx, cz) = (cx.to_int(), cz.to_int());
        let mut out = [Fx8::zero(); 3];
        for (j, (wz, dz)) in wz.into_iter().zip(dz).enumerate() {
            let row = from + ((cz + Ix8::splat(j as i32 - 1)) & last) * n;
            let (mut h, mut s) = (Fx8::zero(), Fx8::zero());
            for (i, (wx, dx)) in wx.into_iter().zip(dx).enumerate() {
                let v = Fx8::gather(&self.h, row + ((cx + Ix8::splat(i as i32 - 1)) & last));
                h += v * wx;
                s += v * dx;
            }
            out[0] += h * wz;
            out[1] += s * wz;
            out[2] += h * dz;
        }
        [out[0], out[1] * per, out[2] * per]
    }

    /// Height and its slopes along x and z, as seen in samples `width` wide.
    fn at(&self, x: Fx8, z: Fx8, width: Fx8) -> [Fx8; 3] {
        let l = (width * (self.side() as f32 / SIDE)).max(Fx8::one()).ln() * std::f32::consts::LOG2_E;
        let l = l.min(Fx8::splat(self.levels.len() as f32 - 1.001));
        let low = l.floor();
        let (a, b) = (self.level(x, z, low.to_int()), self.level(x, z, low.to_int() + Ix8::splat(1)));
        std::array::from_fn(|k| (l - low).mix(a[k], b[k]))
    }
}

/// Too long to write down, but as constant as any other number here.
static RANGE: LazyLock<Range> = LazyLock::new(Range::new);

/// Height of worn mountains in [0, 1], one of them about as wide as a unit;
/// what is smaller than `1 / 2^detail` of that is left out. Works on x and z; y
/// picks another range.
pub fn eroded<const G: bool>(p: V3x8, width: Fx8, detail: u32) -> Noise {
    let other = p.y.floor();
    let width = width.max(Fx8::splat(em_base::power(0.5, detail as i32)));
    let [v, gx, gz] = RANGE.at(p.x + other * 1.37, p.z - other * 0.83, width);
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
