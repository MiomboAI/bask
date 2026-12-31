//! Procedural noise on `Fx8`, with analytic gradients and footprint filters.
//!
//! Every function takes `width`, the footprint of one sample in the space of
//! `p`. Detail finer than that fades to its mean instead of aliasing, and the
//! variance that went missing is reported, so that a surface can turn lost
//! relief into roughness and a lost pattern into partial coverage.

use em_base::{Fx8, Ix8, Mx8, V3x8};

/// A filtered value, the variance filtered out of it and out of each of its
/// slopes, and its gradient (zero unless asked for with `G`).
pub struct Noise {
    pub v: Fx8,
    pub lost: Fx8,
    pub lost_slope: Fx8,
    pub g: V3x8,
}

impl Noise {
    pub(crate) fn zero() -> Noise {
        Noise { v: Fx8::zero(), lost: Fx8::zero(), lost_slope: Fx8::zero(), g: V3x8::zero() }
    }
}

/// Variance of a pattern and of its slope along any one axis, at one pattern
/// cell per unit. Measured; the tests hold them to that.
#[derive(Copy, Clone)]
struct Spread {
    value: f32,
    slope: f32,
}
const GRADIENT: Spread = Spread { value: 0.0570, slope: 0.388 };
const SPOTS: Spread = Spread { value: 0.00660, slope: 0.234 };
const SCRATCH: Spread = Spread { value: 0.00389, slope: 11.7 };
const WAVES: Spread = Spread { value: 0.0465, slope: 0.823 };
const SPOTS_MEAN: f32 = 0.0140;
const SCRATCH_MEAN: f32 = 0.0090;

/// Share of a pattern with `freq` cells per unit that a footprint resolves.
#[inline(always)]
pub(crate) fn keep(width: Fx8, freq: f32) -> Fx8 {
    (Fx8::splat(1.5) - width * (freq * 2.0)).saturate()
}

#[inline(always)]
pub(crate) fn lattice_hash(x: Ix8, y: Ix8, z: Ix8) -> Ix8 {
    let mut h = x * Ix8::splat(0x27d4_eb2f) + y * Ix8::splat(0x1656_67b1) + z * Ix8::splat(0x9e37_79b1u32 as i32);
    h = (h ^ h.shr::<15>()) * Ix8::splat(0x85eb_ca77u32 as i32);
    h ^ h.shr::<13>()
}

/// Three independent values in [-1, 1) from one hash.
#[inline(always)]
pub(crate) fn signed3(h: Ix8) -> V3x8 {
    let m = Ix8::splat(1023);
    let k = 1.0 / 512.0;
    let f = |v: Ix8| (v & m).to_float() * k - 1.0;
    V3x8::new(f(h), f(h.shr::<10>()), f(h.shr::<20>()))
}

/// A value in [0, 1), independent of `signed3` of the same hash.
#[inline(always)]
fn unit(h: Ix8) -> Fx8 {
    (h * Ix8::splat(0x2c1b_3c6d)).shr::<8>().to_float() * (1.0 / 16_777_216.0)
}

/// Cell of `p`, and the position inside it.
#[inline(always)]
fn cell(p: V3x8) -> ([Ix8; 3], V3x8) {
    let f = V3x8::new(p.x.floor(), p.y.floor(), p.z.floor());
    ([f.x.to_int(), f.y.to_int(), f.z.to_int()], p - f)
}

/// Turn a point, or with `BACK` undo it. Objects are mostly boxes, and a
/// lattice in line with their faces shows as rows.
#[inline(always)]
fn turned<const BACK: bool>(p: V3x8) -> V3x8 {
    // Orthonormal, with no short integer combination of its rows near an axis.
    const M: [[f32; 3]; 3] = [
        [0.788_078, -0.208_106, 0.579_331],
        [0.521_089, 0.726_561, -0.447_857],
        [-0.327_717, 0.654_829, 0.681_029],
    ];
    let at = |r: usize, c: usize| if BACK { M[c][r] } else { M[r][c] };
    let row = |r: usize| p.x * at(r, 0) + p.y * at(r, 1) + p.z * at(r, 2);
    V3x8::new(row(0), row(1), row(2))
}

/// Coordinates of the next finer layer. The offset hides the alignment of
/// the lattices.
#[inline(always)]
fn finer(p: V3x8) -> V3x8 {
    p * 2.0 + V3x8::new(Fx8::splat(17.13), Fx8::splat(-9.71), Fx8::splat(31.37))
}

/// Gradient noise, roughly in [-1, 1], and its gradient if `G`.
#[inline(always)]
pub fn gradient<const G: bool>(p: V3x8) -> (Fx8, V3x8) {
    let ([ix, iy, iz], V3x8 { x, y, z }) = cell(p);
    // Quintic fade and its derivative.
    let fade = |t: Fx8| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let dfade = |t: Fx8| t * t * 30.0 * (t * (t - 2.0) + 1.0);
    let (u, v, w) = (fade(x), fade(y), fade(z));
    let one = Ix8::splat(1);
    let corner = |i: i32| {
        let (cx, cy, cz) = (i & 1, i >> 1 & 1, i >> 2);
        let pick = |b: Ix8, c: i32| if c == 1 { b + one } else { b };
        let g = signed3(lattice_hash(pick(ix, cx), pick(iy, cy), pick(iz, cz)));
        let d = V3x8::new(x - cx as f32, y - cy as f32, z - cz as f32);
        (g.dot(d), g)
    };
    let c: [(Fx8, V3x8); 8] = std::array::from_fn(|i| corner(i as i32));
    let lerp = |t: Fx8, a: (Fx8, V3x8), b: (Fx8, V3x8)| {
        (t.mix(a.0, b.0), if G { V3x8::mix(a.1, b.1, t) } else { a.1 })
    };
    let (x00, x10) = (lerp(u, c[0], c[1]), lerp(u, c[2], c[3]));
    let (x01, x11) = (lerp(u, c[4], c[5]), lerp(u, c[6], c[7]));
    let (y0, y1) = (lerp(v, x00, x10), lerp(v, x01, x11));
    let (n, mut g) = lerp(w, y0, y1);
    const SCALE: f32 = 1.25;
    if !G {
        return (n * SCALE, V3x8::zero());
    }
    let slope_x = w.mix(v.mix(c[1].0 - c[0].0, c[3].0 - c[2].0), v.mix(c[5].0 - c[4].0, c[7].0 - c[6].0));
    let slope_y = w.mix(x10.0 - x00.0, x11.0 - x01.0);
    g.x += slope_x * dfade(x);
    g.y += slope_y * dfade(y);
    g.z += (y1.0 - y0.0) * dfade(z);
    (n * SCALE, g * SCALE)
}

/// Sum of `octaves` layers of a pattern, each twice as fine as the last and
/// `gain` times as strong. `layer` returns deviations from the pattern's mean
/// for a position, given the share of it to keep.
#[inline(always)]
fn layers(
    p: V3x8,
    width: Fx8,
    octaves: u32,
    gain: f32,
    spread: Spread,
    layer: impl Fn(V3x8) -> (Fx8, V3x8),
) -> Noise {
    let mut sum = Noise::zero();
    let (mut amp, mut freq) = (1.0f32, 1.0f32);
    let mut q = turned::<false>(p);
    for _ in 0..octaves {
        let k = keep(width, freq);
        let gone = (k * k).inv();
        sum.lost += gone * (spread.value * amp * amp);
        sum.lost_slope += gone * (spread.slope * (amp * freq).powi(2));
        if k.gt(Fx8::zero()).any() {
            let (n, g) = layer(q);
            sum.v += n * k * amp;
            sum.g += g * (k * (amp * freq));
            q = finer(q);
        }
        amp *= gain;
        freq *= 2.0;
    }
    sum.g = turned::<true>(sum.g);
    sum
}

/// Fractal sum of `octaves` layers of gradient noise.
pub fn fbm<const G: bool>(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> Noise {
    layers(p, width, octaves, gain, GRADIENT, gradient::<G>)
}

/// Round domes, 1 at their centres and 0 between them, scattered with a wide
/// range of sizes: each octave halves the size and covers as much area.
pub fn spots<const G: bool>(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> Noise {
    let mut sum = layers(p, width, octaves, gain, SPOTS, |q| {
        let ([ix, iy, iz], f) = cell(q);
        let h = lattice_hash(ix, iy, iz);
        // Half of the cells hold one ball that does not touch their walls.
        let r = unit(h) * 0.7 - 0.25;
        let on = r.gt(Fx8::splat(0.1));
        let r = r.max(Fx8::splat(0.1));
        let d = f - (signed3(h) * (Fx8::splat(0.5) - r) + 0.5);
        let ir2 = (r * r).recip();
        let k = (Fx8::one() - d.len2() * ir2).max(Fx8::zero());
        let v = on.select(k * k, Fx8::zero()) - SPOTS_MEAN;
        let g = if G { d * on.select(k * ir2 * -4.0, Fx8::zero()) } else { V3x8::zero() };
        (v, g)
    });
    sum.v = sum.v + mean_of(SPOTS_MEAN, octaves, gain);
    sum
}

/// Fine straight scratches with random directions, fading at both ends, about
/// one cell long and a fiftieth of that wide.
pub fn scratch<const G: bool>(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> Noise {
    let mut sum = layers(p, width, octaves, gain, SCRATCH, |q| {
        let ([ix, iy, iz], f) = cell(q);
        let h = lattice_hash(ix, iy, iz);
        // A plane through the cell meets the surface in a line.
        let m = (signed3(h) + V3x8::new(Fx8::splat(1e-3), Fx8::zero(), Fx8::zero())).norm();
        let w = unit(h) * 0.02 + 0.01;
        let c = V3x8::gray(unit(h ^ Ix8::splat(0x5bd1)) * 0.4 + 0.3);
        let d = m.dot(f - c) / w;
        let line = (Fx8::one() - d.abs()).max(Fx8::zero());
        // Fade towards the walls of the cell.
        let e = f * (V3x8::one() - f) * 4.0;
        let fade = e.x * e.y * e.z;
        let v = line * line * (Fx8::splat(3.0) - line * 2.0);
        let g = if G {
            let dv = line * line.inv() * -6.0;
            let along = m * (dv * fade * Fx8::one().copysign(d) / w);
            let ends = (V3x8::one() - f * 2.0) * 4.0;
            along + V3x8::new(ends.x * e.y * e.z, ends.y * e.x * e.z, ends.z * e.x * e.y) * v
        } else {
            V3x8::zero()
        };
        (v * fade - SCRATCH_MEAN, g)
    });
    sum.v = sum.v + mean_of(SCRATCH_MEAN, octaves, gain);
    sum
}

/// The waves of one octave, all equally steep but for those that run across the
/// wind: how fast their phase grows along the wind and across it, the root of
/// both together, height and phase.
const RIPPLES: [[f32; 5]; 8] = [
    [5.9976, -0.4808, 2.4529, 0.1249, 0.0000],
    [7.3298, 2.6756, 2.7934, 0.0908, 3.1000],
    [4.3907, -2.5140, 2.2493, 0.1293, 1.3167],
    [4.9759, 4.2769, 2.5615, 0.0871, 0.9335],
    [4.6062, 0.5554, 2.1540, 0.1613, 1.9503],
    [6.8766, -1.9774, 2.6749, 0.1013, 4.3671],
    [2.9811, 4.6428, 2.3489, 0.0738, 1.9006],
    [5.2893, -6.6654, 2.9170, 0.0551, 0.8342],
];

/// Waves of water about 0, a unit long and running along x, with crests across
/// it; `p.y` is their clock. Longer ones are faster: a unit of time takes a
/// wave of length l on by its root over 2.5.
pub fn waves<const G: bool>(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> Noise {
    let mut sum = Noise::zero();
    let (mut amp, mut freq) = (1.0f32, 1.0f32);
    for k in 0..octaves {
        let shown = keep(width, freq);
        let gone = (shown * shown).inv();
        sum.lost += gone * (WAVES.value * amp * amp);
        sum.lost_slope += gone * (WAVES.slope * (amp * freq).powi(2));
        if shown.gt(Fx8::zero()).any() {
            // Every octave runs a little differently.
            let (side, rate) = (if k % 2 == 0 { freq } else { -freq }, freq.sqrt());
            for [along, across, root, high, phase] in RIPPLES {
                let (kx, kz, w) = (along * freq, across * side, root * rate);
                let (s, c) = (p.x * kx + p.z * kz - p.y * w + (phase + k as f32 * 2.4)).sin_cos();
                let high = shown * (high * amp);
                sum.v += c * high;
                if G {
                    let s = s * high;
                    sum.g += V3x8::new(s * -kx, s * w, s * -kz);
                }
            }
        }
        amp *= gain;
        freq *= 2.0;
    }
    sum
}

/// Mean of a layered pattern whose single layer has mean `one`.
fn mean_of(one: f32, octaves: u32, gain: f32) -> f32 {
    (0..octaves).map(|k| one * em_base::power(gain, k as i32)).sum()
}

/// A number in [0, 1) drawn by lot for each value of `p`, and the variance
/// filtered out of it. What is less than a 4096th apart counts as one value.
#[inline(always)]
pub fn lot(p: V3x8, width: Fx8) -> (Fx8, Fx8) {
    let ([ix, iy, iz], f) = cell(p);
    let place = |i: Ix8, f: Fx8| {
        let parts = (f * 4096.0 + 0.5).floor().to_int();
        // What is left of a whole number leads far away from it.
        i + parts.shr::<12>() + (parts & Ix8::splat(4095)) * Ix8::splat(0x0de5_c4e5)
    };
    let k = keep(width, 1.0);
    let h = lattice_hash(place(ix, f.x), place(iy, f.y), place(iz, f.z));
    ((unit(h) - 0.5) * k + 0.5, (k * k).inv() * (1.0 / 12.0))
}

/// Position on a scale of unit cells.
pub struct Saw {
    /// Fractional part, fading to one half, and its slope.
    pub part: Fx8,
    pub slope: Fx8,
    /// Number of the cell, fading to `x` less one half. Exact while cells
    /// can be told apart.
    pub whole: Fx8,
    /// Variance filtered out of the fraction.
    pub lost: Fx8,
}

#[inline(always)]
pub fn saw(x: Fx8, width: Fx8) -> Saw {
    let k = keep(width, 1.0);
    let floor = x.floor();
    let part = (x - floor - 0.5) * k + 0.5;
    let whole = k.ge(Fx8::one()).select(floor, x - part);
    Saw { part, slope: k, whole, lost: (k * k).inv() * (1.0 / 12.0) }
}

pub struct Cells {
    /// Distance to the nearest feature point.
    pub near: Fx8,
    /// How much further the second-nearest is: 0 where two cells meet.
    pub gap: Fx8,
    /// Random value in [0, 1) identifying the nearest point.
    pub id: Fx8,
    /// Share of all variance that was filtered out.
    pub lost: Fx8,
    pub g_near: V3x8,
    pub g_gap: V3x8,
}

/// Mean, variance, and variance of the slope along one axis, with one point
/// per unit cell. Distances have unit slope in a random direction.
const NEAR: (f32, f32, f32) = (0.520, 0.0297, 1.0 / 3.0);
const GAP: (f32, f32, f32) = (0.197, 0.0251, 0.754);
pub const CELLS_VARIANCE: [f32; 3] = [NEAR.1, GAP.1, 1.0 / 12.0];
pub const CELLS_SLOPE_VARIANCE: [f32; 2] = [NEAR.2, GAP.2];

/// Worley noise with one jittered point per unit cell.
pub fn cells<const G: bool>(p: V3x8, width: Fx8) -> Cells {
    let keep = keep(width, 1.0);
    let lost = (keep * keep).inv();
    if !keep.gt(Fx8::zero()).any() {
        let z = V3x8::zero();
        let k = Fx8::splat;
        return Cells { near: k(NEAR.0), gap: k(GAP.0), id: k(0.5), lost, g_near: z, g_gap: z };
    }
    let ([ix, iy, iz], f) = cell(turned::<false>(p));
    let mut d1 = Fx8::splat(1e9);
    let mut d2 = Fx8::splat(1e9);
    let (mut v1, mut v2) = (V3x8::zero(), V3x8::zero());
    let mut id = Ix8::splat(0);
    for k in 0..27 {
        let (cx, cy, cz) = (k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1);
        let h = lattice_hash(ix + Ix8::splat(cx), iy + Ix8::splat(cy), iz + Ix8::splat(cz));
        let j = signed3(h) * 0.5 + 0.5;
        let d = f - V3x8::new(j.x + cx as f32, j.y + cy as f32, j.z + cz as f32);
        let q = d.len2();
        let first: Mx8 = q.lt(d1);
        let second = q.lt(d2) & !first;
        d2 = first.select(d1, second.select(q, d2));
        d1 = first.select(q, d1);
        if G {
            v2 = V3x8::select(first, v1, V3x8::select(second, d, v2));
            v1 = V3x8::select(first, d, v1);
        }
        id = first.select_int(h, id);
    }
    let (f1, f2) = (d1.max(Fx8::splat(1e-12)).sqrt(), d2.max(Fx8::splat(1e-12)).sqrt());
    let part = |v: Fx8, mean: f32| (v - mean) * keep + mean;
    let (g1, g2) = (v1 * (keep / f1), v2 * (keep / f2));
    Cells {
        near: part(f1, NEAR.0),
        gap: part(f2 - f1, GAP.0),
        id: part(unit(id), 0.5),
        lost,
        g_near: turned::<true>(g1),
        g_gap: turned::<true>(g2 - g1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Pattern = fn(V3x8, Fx8) -> Noise;
    /// Every pattern, and the axes along which it lies in space.
    const PATTERNS: [(&str, [usize; 2], Pattern); 4] = [
        ("fbm", [0, 1], |p, w| fbm::<true>(p, w, 3, 0.5)),
        ("waves", [0, 2], |p, w| waves::<true>(p, w, 3, 0.5)),
        ("spots", [0, 1], |p, w| spots::<true>(p, w, 3, 0.7)),
        ("scratch", [0, 1], |p, w| scratch::<true>(p, w, 2, 0.7)),
    ];

    /// Points spread evenly over many cells.
    fn at(k: i32) -> V3x8 {
        let f = |s: f64| {
            Fx8::from_array(std::array::from_fn(|i| (((k * 8 + i as i32) as f64 * s).fract() * 61.0 - 30.0) as f32))
        };
        V3x8::new(f(0.754_877_666_246_69), f(0.569_840_290_998_05), f(0.362_156_878_126_3))
    }

    /// Fractions draw a number of their own, wherever they lie.
    #[test]
    fn each_value_has_its_lot() {
        let lot = |x: f32| lot(V3x8::splat(em_base::v3(x, 3.0, 0.0)), Fx8::zero()).0.lane(0);
        let mut seen: Vec<f32> = (0..3000).map(|i| lot(i as f32 / 1000.0)).collect();
        let mean = seen.iter().sum::<f32>() / seen.len() as f32;
        assert!((mean - 0.5).abs() < 0.02, "{mean}");
        seen.sort_by(f32::total_cmp);
        seen.dedup();
        assert!(seen.len() > 2990, "{} different ones", seen.len());
        // The same whether a whole number was reached from below or exactly.
        assert_eq!(lot(2.0), lot(2.0 - 1e-5));
        assert_eq!(lot(-1.0), lot(-1.0 - 1e-5));
    }

    /// Mean, variance, and mean square slope along one of `axes`.
    fn moments(n: i32, axes: [usize; 2], f: impl Fn(V3x8) -> (Fx8, V3x8)) -> (f32, f32, f32) {
        let (mut a, mut b, mut s) = (0.0f64, 0.0f64, 0.0f64);
        for k in 0..n {
            let (v, g) = f(at(k));
            a += v.sum() as f64;
            b += (v * v).sum() as f64;
            let g = [g.x, g.y, g.z];
            s += axes.map(|i| (g[i] * g[i]).sum() as f64).iter().sum::<f64>() / 2.0;
        }
        let n = n as f64 * 8.0;
        ((a / n) as f32, (b / n - (a / n).powi(2)) as f32, (s / n) as f32)
    }

    fn near(a: f32, b: f32, part: f32) -> bool {
        (a - b).abs() <= part * b.abs()
    }

    #[test]
    fn gradients_match_differences() {
        let e = 1e-3;
        let axes = [(e, 0.0, 0.0), (0.0, e, 0.0), (0.0, 0.0, e)].map(|(x, y, z)| V3x8::new(Fx8::splat(x), Fx8::splat(y), Fx8::splat(z)));
        for (name, _, f) in PATTERNS {
            for width in [0.0, 0.15] {
                let w = Fx8::splat(width);
                let mut bad = 0;
                for k in 0..200 {
                    let p = at(k) * 0.1;
                    let g = f(p, w).g;
                    for (d, g) in axes.iter().zip([g.x, g.y, g.z]) {
                        let fd = (f(p + *d, w).v - f(p - *d, w).v) / (2.0 * e);
                        bad += (fd - g).abs().gt(g.abs() * 0.05 + 0.06).bits().count_ones();
                    }
                }
                // Kinks where patterns end.
                assert!(bad < 60, "{name} at width {width}: {bad} of 4800 differ");
            }
        }
    }

    #[test]
    fn filters_report_the_variance_they_remove() {
        const N: i32 = 60_000;
        for (name, axes, f) in PATTERNS {
            let full = moments(N, axes, |p| {
                let n = f(p, Fx8::zero());
                (n.v, n.g)
            });
            for width in [0.1, 0.2, 0.4, 2.0] {
                let w = Fx8::splat(width);
                let part = moments(N, axes, |p| {
                    let n = f(p, w);
                    (n.v, n.g)
                });
                let n = f(at(0), w);
                let (lost, slope) = (n.lost.lane(0), n.lost_slope.lane(0));
                assert!((part.0 - full.0).abs() < 0.004, "{name} at {width}: mean {} became {}", full.0, part.0);
                assert!(near(part.1 + lost, full.1, 0.12), "{name} at {width}: {} + {lost} is not {}", part.1, full.1);
                assert!(near(part.2 + slope, full.2, 0.12), "{name} at {width}: slope {} + {slope} is not {}", part.2, full.2);
            }
        }
    }

    #[test]
    fn cells_keep_their_means() {
        let of = |w: f32, pick: fn(Cells) -> (Fx8, V3x8)| moments(20_000, [0, 1], |p| pick(cells::<true>(p, Fx8::splat(w))));
        let picks: [fn(Cells) -> (Fx8, V3x8); 3] = [|c| (c.near, c.g_near), |c| (c.gap, c.g_gap), |c| (c.id, V3x8::zero())];
        for (i, pick) in picks.into_iter().enumerate() {
            let (full, half, gone) = (of(0.0, pick), of(0.5, pick), of(2.0, pick));
            assert!(near(half.0, full.0, 0.02) && near(gone.0, full.0, 0.02), "output {i}: {full:?} {half:?} {gone:?}");
            assert!(near(full.1, CELLS_VARIANCE[i], 0.05), "output {i}: variance {}", full.1);
            assert!(i == 2 || near(full.2, CELLS_SLOPE_VARIANCE[i], 0.05), "output {i}: slope variance {}", full.2);
        }
    }

    #[test]
    fn noise_fills_its_range() {
        let (mut lo, mut hi) = (0.0f32, 0.0f32);
        for k in 0..20_000 {
            for v in gradient::<false>(at(k)).0.to_array() {
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        assert!(lo < -0.7 && lo > -1.6 && hi > 0.7 && hi < 1.6, "{lo} {hi}");
    }
}
