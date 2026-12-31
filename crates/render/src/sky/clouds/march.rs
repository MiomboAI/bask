//! Looking through a layer of cloud, whatever its bodies are like: first how
//! much of what lies behind each stretch of the way hides, then the light of a
//! few places that make up most of what is seen.

use super::light::{ambient, glow, Lamps, BESIDE, DENSE};
use super::{at, reach, FAR};
use em_base::{Fx8, Ix8, V3x8, V3};

/// Steps at most, and four-point Gauss-Legendre quadrature over the seen share
/// of a ray's optical depth.
const STEPS: usize = 400;
pub const LIT: usize = 4;
const GAUSS_U: [f32; LIT] = [0.069_431_84, 0.330_009_48, 0.669_990_52, 0.930_568_16];
const GAUSS_W: [f32; LIT] = [0.173_927_42, 0.326_072_58, 0.326_072_58, 0.173_927_42];
/// Depth of cloud through which nothing shows but, twice as deep, the glow
/// next to the sun.
const DEEP: f32 = 4.6;
/// Steps through a layer at least, straight or slanting: with few of them the
/// last one, which ends beyond it, would count for too much.
const THROUGH: f32 = 10.0;
/// Length of a step beside the cloud, in units of `size`.
const WIDE: f32 = 0.4;
/// Share of the depth, as a function has it, that surely lies before a cloud.
const NEAR: f32 = 0.3;
/// Width of the shadow of a heap and those beside it in its street.
const SHADOW: f32 = 1.2;

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// How closely one looks: with bubbles of so many sizes, and with rags or not;
/// and how long and how high a stretch it is that one look stands for, in units
/// of `size`.
#[derive(Copy, Clone)]
pub struct Detail {
    pub bubbles: u32,
    pub rags: bool,
    pub over: [f32; 2],
}

impl Detail {
    /// All there is to see at one point.
    pub const FULL: Detail = Detail { bubbles: 5, rags: true, over: [0.0; 2] };
}

/// A layer of cloud, as those need to know it who look through it and light it.
pub trait Droplets: Send + Sync {
    /// Heights between which it lies, km.
    fn span(&self) -> [f32; 2];
    /// Distance between its bodies, km.
    fn size(&self) -> f32;
    /// Length of a step within it that shows what there is to see, km, on a
    /// way that rises by `sin`.
    fn fine(&self, sin: Fx8) -> Fx8;
    /// Droplets at `p` as a share of the most there can be, and how deep that is
    /// in the cloud in units of `size`, negative outside. `width` is as far as
    /// one sample reaches.
    fn droplets(&self, p: V3x8, width: Fx8, look: Detail) -> (Fx8, Fx8);
    /// Distance in kilometres around `p` that is guaranteed free of droplets,
    /// or zero where the cloud must be queried directly.
    fn clear(&self, _p: V3x8) -> Fx8 {
        Fx8::zero()
    }
    /// True when the march and side ambient probes along `d` are bit-identical
    /// to the sun-independent cloud layout and may be reused across sun positions.
    fn matches_uncut(&self, _d: V3) -> bool {
        false
    }
}

/// Geometry found by marching through a cloud layer before shading.
#[derive(Copy, Clone)]
pub struct Trace {
    pub met: Fx8,
    pub ts: [Fx8; LIT],
}

/// What eight rays meet in a layer.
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

/// Share of light from the sun or moon that gets through a layer of cloud
/// along `d`, without working out how the cloud itself is lit.
pub fn pass(cloud: &dyn Droplets, d: V3x8, step: f32) -> Fx8 {
    let ([low, high], size, finest) = (cloud.span(), cloud.size(), cloud.fine(d.y));
    let (lo, hi) = (reach(d.y, low), reach(d.y, high).min(splat(FAR)));
    let enough = splat(2.0 * DEEP);
    let grain = noise_of(d);
    let longest = (hi - lo) * (1.0 / THROUGH);
    let mut t = lo + grain * (0.01 * size);
    let mut met = Fx8::zero();
    for k in 0..STEPS {
        let live = t.lt(hi) & met.lt(enough);
        if !live.any() {
            break;
        }
        // Keep full step resolution in the bright outer skin and widen steps
        // deeper inside the cloud where attenuation has already dimmed them.
        let grow = (met - 1.5).max(Fx8::zero()) * 0.6 + 1.0;
        let base_fine = ((t * step).min(longest).max(finest) * grow).min(longest.max(finest));
        let fine = base_fine * ((grain + k as f32 * 0.618).fract() * 0.6 + 0.7);
        let pos = at(d, t + fine * 0.5);
        let wid = t * step;
        // Finished lanes repeat an active one so they neither pull empty steps
        // into fine detail nor keep octaves alive.
        let (pos, wid) = if live.all() {
            (pos, wid)
        } else {
            let first = live.bits().trailing_zeros() as usize;
            (V3x8::select(live, pos, V3x8::splat(pos.lane(first))), live.select(wid, Fx8::splat(wid.lane(first))))
        };
        let skip = cloud.clear(pos);
        let (rho, free) = if skip.gt(fine).all() {
            (Fx8::zero(), skip)
        } else {
            let (rho, depth) = cloud.droplets(pos, wid, Detail::FULL);
            (rho, (depth * (-NEAR * size)).min(splat(WIDE * size)).max(skip))
        };
        let go = live.select(rho.gt(Fx8::zero()).select(fine, free.max(fine)), Fx8::zero());
        t += go;
        met += rho * go * DENSE;
    }
    (met * -1.0).exp()
}

/// Follow rays through a cloud layer to find optical depth and Gauss-Legendre
/// sample distances, without lighting them. Every lane is bit-independent of
/// the other seven lanes in the packet.
pub fn trace(cloud: &dyn Droplets, d: V3x8, step: f32, to_sun: V3) -> Trace {
    let ([low, high], size, finest) = (cloud.span(), cloud.size(), cloud.fine(d.y));
    let (lo, hi) = (reach(d.y, low), reach(d.y, high).min(splat(FAR)));
    let c = d.dot(V3x8::splat(to_sun));
    let enough = c.gt(splat(BESIDE)).select(splat(2.0 * DEEP), splat(DEEP));
    let grain = noise_of(d);
    let longest = (hi - lo) * (1.0 / THROUGH);
    let mut t = lo + grain * (0.01 * size);
    let mut met = Fx8::zero();
    // Distances, and how much cloud lies before each; allocated only once a ray
    // actually meets droplets.
    let mut way: Vec<(Fx8, Fx8)> = Vec::new();
    let mut start = t;
    for k in 0..STEPS {
        let live = t.lt(hi) & met.lt(enough);
        if !live.any() {
            break;
        }
        // Keep full step resolution in the bright outer skin and widen steps
        // deeper inside the cloud where attenuation has already dimmed them.
        let grow = (met - 1.5).max(Fx8::zero()) * 0.6 + 1.0;
        let base_fine = ((t * step).min(longest).max(finest) * grow).min(longest.max(finest));
        let fine = base_fine * ((grain + k as f32 * 0.618).fract() * 0.6 + 0.7);
        let pos = at(d, t + fine * 0.5);
        let wid = t * step;
        // Finished lanes repeat an active one so they neither pull empty steps
        // into fine detail nor keep octaves alive.
        let (pos, wid) = if live.all() {
            (pos, wid)
        } else {
            let first = live.bits().trailing_zeros() as usize;
            (V3x8::select(live, pos, V3x8::splat(pos.lane(first))), live.select(wid, Fx8::splat(wid.lane(first))))
        };
        let skip = cloud.clear(pos);
        let use_skip = skip.gt(fine);
        let (rho, free) = if use_skip.all() {
            (Fx8::zero(), skip)
        } else {
            let (rho, depth) = cloud.droplets(pos, wid, Detail::FULL);
            // As far as there surely is nothing; keep skipped lanes independent
            // of sibling lanes that enter a cloud.
            let free = (depth * (-NEAR * size)).min(splat(WIDE * size)).max(skip);
            (use_skip.select(Fx8::zero(), rho), use_skip.select(skip, free))
        };
        let go = live.select(rho.gt(Fx8::zero()).select(fine, free.max(fine)), Fx8::zero());
        let hit_now = (rho.gt(Fx8::zero()) & live).any();
        if way.is_empty() {
            if hit_now {
                way.reserve(32);
                way.push((start, Fx8::zero()));
            } else {
                t += go;
                start = t;
                continue;
            }
        }
        t += go;
        met += rho * go * DENSE;
        way.push((t, met));
    }
    let pass = (met * -1.0).exp();
    let hidden = Fx8::one() - pass;
    let mut ts = [hi; LIT];
    if hidden.gt(splat(1e-4)).any() {
        for k in 0..LIT {
            let before = (Fx8::one() - hidden * GAUSS_U[k]).ln() * -1.0;
            let mut found = [0.0; 8];
            for (l, f) in found.iter_mut().enumerate() {
                if hidden.lane(l) <= 1e-4 {
                    *f = hi.lane(l);
                    continue;
                }
                let i = way.partition_point(|w| w.1.lane(l) < before.lane(l)).clamp(1, way.len() - 1);
                let [ta, a, tb, b] = [way[i - 1].0, way[i - 1].1, way[i].0, way[i].1].map(|v| v.lane(l));
                *f = ta + (tb - ta) * ((before.lane(l) - a) / (b - a).max(1e-9)).clamp(0.0, 1.0);
            }
            ts[k] = Fx8::from_array(found);
        }
    }
    Trace { met, ts }
}

/// Light a precomputed cloud `Trace`, optionally reusing cached ambient depths
/// along `±side` at the two endpoints. Returns the shaded layer and the
/// computed `±side` ambient depths for caching.
pub fn shade(
    cloud: &dyn Droplets,
    d: V3x8,
    step: f32,
    lamps: &Lamps,
    tr: &Trace,
    cached_side: Option<[[Fx8; 2]; 2]>,
) -> (Met, [[Fx8; 2]; 2]) {
    let ([_, high], size) = (cloud.span(), cloud.size());
    let hi = reach(d.y, high).min(splat(FAR));
    let pass = (tr.met * -1.0).exp();
    let hidden = Fx8::one() - pass;
    let mut seen = Met { light: V3x8::zero(), pass, far: hi };
    let zero_side = [[Fx8::zero(); 2]; 2];
    if !hidden.gt(splat(1e-4)).any() {
        return (seen, zero_side);
    }
    let c = d.dot(V3x8::splat(lamps.to_sun()));
    let ts = tr.ts;
    let span = ts[LIT - 1] - ts[0];
    let thin = span.lt(splat(0.12 * size));
    let t0 = thin.select((ts[0] + ts[LIT - 1]) * 0.5, ts[0]);
    let amb0 = ambient(cloud, at(d, t0), t0 * step, lamps, cached_side.map(|s| s[0]));
    let amb1 = if thin.all() {
        amb0
    } else {
        let a1 = ambient(cloud, at(d, ts[LIT - 1]), ts[LIT - 1] * step, lamps, cached_side.map(|s| s[1]));
        std::array::from_fn(|j| thin.select(amb0[j], a1[j]))
    };
    let inv_span = span.max(splat(1e-6)).recip();
    let mut sum = Fx8::zero();
    for k in 0..LIT {
        let before = (Fx8::one() - hidden * GAUSS_U[k]).ln() * -1.0;
        let t = ts[k];
        let rest = if thin.all() {
            amb0
        } else {
            let frac = ((t - ts[0]) * inv_span).saturate();
            std::array::from_fn(|j| amb0[j] + (amb1[j] - amb0[j]) * frac)
        };
        seen.light += glow(cloud, at(d, t), t * step, c, tr.met - before, rest, lamps) * (hidden * GAUSS_W[k]);
        sum += t * GAUSS_W[k];
    }
    let active = hidden.gt(splat(1e-4));
    seen.light = V3x8::select(active, seen.light, V3x8::zero());
    seen.far = active.select(sum, hi);
    (seen, [[amb0[1], amb0[2]], [amb1[1], amb1[2]]])
}

/// Follow rays from the ground whose neighbours are `step` radians away.
pub fn march(cloud: &dyn Droplets, d: V3x8, step: f32, lamps: &Lamps) -> Met {
    let tr = trace(cloud, d, step, lamps.to_sun());
    shade(cloud, d, step, lamps, &tr, None).0
}

/// How much of the `t` km of air in front of a body of cloud, `size` km from the
/// next, the sun shines on, if seen at this cosine to it. The rest lies in the
/// shadow of the body: against the light this is most of the way, and makes it
/// dark.
pub fn sunlit(size: f32, t: Fx8, c: Fx8) -> Fx8 {
    let across = (Fx8::one() - c * c).sqrt().max(splat(0.03));
    let shadow = (c * 4.0).saturate() * (SHADOW * size) / across;
    t * t / (t + shadow).max(splat(1e-3))
}
