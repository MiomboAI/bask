//! Looking through a sheet of heaps: first how much of what lies behind each
//! stretch of the way hides, then the light of a few places that make up most
//! of what is seen.

use super::heaps::{Detail, Heaps};
use super::light::{Lamps, DENSE};
use super::{at, reach, FAR};
use em_base::{Fx8, Ix8, V3x8};

/// Steps at most, and places whose light is worked out for every ray.
const STEPS: usize = 400;
const LIT: usize = 8;
/// Lengths of a step in the cloud and beside it, in units of `size`.
const FINE: f32 = 0.007;
const WIDE: f32 = 0.4;
/// Share of the depth, as a function has it, that surely lies before a cloud.
const NEAR: f32 = 0.3;
/// Width of the shadow of a heap and those beside it in its street.
const SHADOW: f32 = 1.2;

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// What eight rays meet in a sheet.
pub struct Met {
    pub light: V3x8,
    pub pass: Fx8,
    /// Mean distance of what is seen, km.
    pub far: Fx8,
}

/// A random number in [0, 1) for every direction.
fn noise_of(d: V3x8) -> Fx8 {
    let h = (d.x.to_bits() * Ix8::splat(0x27d4_eb2f)) ^ (d.y.to_bits() * Ix8::splat(0x1656_67b1)) ^ d.z.to_bits();
    let h = (h ^ h.shr::<15>()) * Ix8::splat(0x2c1b_3c6d);
    (h ^ h.shr::<12>()).shr::<8>().to_float() * (1.0 / 16_777_216.0)
}

impl Heaps {
    /// Follow rays from the ground whose neighbours are `step` radians away.
    pub fn march(&self, d: V3x8, step: f32, lamps: &Lamps) -> Met {
        let (lo, hi) = (reach(d.y, self.base), reach(d.y, self.top()).min(splat(FAR)));
        let grain = noise_of(d);
        let mut t = lo + grain * (0.01 * self.size);
        let mut pass = Fx8::one();
        // Distances, and what still gets through there.
        let mut way: Vec<(Fx8, Fx8)> = vec![(t, pass)];
        for k in 0..STEPS {
            let live = t.lt(hi) & pass.gt(splat(0.01));
            if !live.any() {
                break;
            }
            let fine = (t * step).max(splat(FINE * self.size)) * ((grain + k as f32 * 0.618).fract() * 0.6 + 0.7);
            let (rho, depth) = self.droplets(at(d, t + fine * 0.5), t * step, Detail { bubbles: 5, rags: true });
            // As far as there surely is nothing.
            let free = (depth * (-NEAR * self.size)).min(splat(WIDE * self.size));
            let go = rho.gt(Fx8::zero()).select(fine, free.max(fine));
            let kept = (rho * go * -DENSE).exp();
            t += live.select(go, Fx8::zero());
            pass = live.select(pass * kept, pass);
            way.push((t, pass));
        }
        let hidden = Fx8::one() - pass;
        let mut met = Met { light: V3x8::zero(), pass, far: hi };
        if !hidden.gt(splat(1e-4)).any() {
            return met;
        }
        let c = d.dot(V3x8::splat(lamps.to_sun()));
        let mut sum = Fx8::zero();
        for k in 0..LIT {
            // Each stands for an equal share of what is seen of the cloud.
            let left = Fx8::one() - hidden * ((k as f32 + 0.5) / LIT as f32);
            let mut found = [0.0; 8];
            for (l, f) in found.iter_mut().enumerate() {
                let i = way.partition_point(|w| w.1.lane(l) > left.lane(l)).clamp(1, way.len() - 1);
                let [ta, a, tb, b] = [way[i - 1].0, way[i - 1].1, way[i].0, way[i].1].map(|v| v.lane(l));
                *f = ta + (tb - ta) * ((a - left.lane(l)) / (a - b).max(1e-9)).clamp(0.0, 1.0);
            }
            let t = Fx8::from_array(found);
            met.light += self.glow(at(d, t), t * step, c, lamps) * (hidden * (1.0 / LIT as f32));
            sum += t;
        }
        met.far = sum * (1.0 / LIT as f32);
        met
    }

    /// How much of the `t` km of air in front of a heap the sun shines on, if
    /// seen at this cosine to it. The rest lies in the shadow of the heap:
    /// against the light this is most of the way, and makes it dark.
    pub fn sunlit(&self, t: Fx8, c: Fx8) -> Fx8 {
        let across = (Fx8::one() - c * c).sqrt().max(splat(0.03));
        let shadow = (c * 4.0).saturate() * (SHADOW * self.size) / across;
        t * t / (t + shadow).max(splat(1e-3))
    }
}
