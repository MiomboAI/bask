//! The surface of open water as a sum of waves, drawn at random from the
//! spectrum that a wind raises over a stretch of water.
//!
//! JONSWAP spectrum with Donelan and Banner's spreading, heights limited by
//! what the fetch allows; particles move in circles, which makes crests sharp
//! and troughs wide. Lengths are cm, times seconds, the wind in m/s.

use em_base::hash::Rng;
use em_base::{par, Fx8, V3, V3x8};
use std::f32::consts::TAU;

const G: f32 = 9.81;
/// Surface tension over density, m³/s².
const SKIN: f32 = 7.2e-5;
/// Waves in the sum, and the shortest of them in metres.
const COUNT: usize = 448;
const SHORTEST: f32 = 0.05;
/// Waves shorter than this do not break, metres.
const BREAKING: f32 = 0.6;
/// Moments in the past at which a crest may have left foam, seconds.
const LAGS: [f32; 6] = [0.0, 0.35, 0.8, 1.5, 2.6, 4.2];
/// How far particles follow their circles sideways. All the way, the sum of
/// so many waves folds over at some crests.
const CHOP: f32 = 0.85;
/// Wind that ruffles all of the water, m/s, and the one from which on it does so
/// nearly alike everywhere. Less leaves calm lanes between the patches it
/// strikes.
const RUFFLES: f32 = 2.0;
const EVENLY: f32 = 4.0;
/// Winds, m/s, below which there are no ripples and from which on they are as
/// steep as longer waves: friction has to overcome the skin that the water of
/// every coast carries, and that breaks up at 7 m/s (after Elfouhaily et al.
/// 1997, and Cox and Munk for the skin). And lengths, metres, up to which waves
/// count as ripples and from which on they do not.
const RIPPLING: [f32; 2] = [2.3, 7.0];
const RIPPLES: [f32; 2] = [0.12, 0.6];
/// Wind of the days before, m/s, whose waves still run.
const BEFORE: f32 = 10.0;
/// Seconds in which foam fades to a third.
const FOAM_LIFE: f32 = 2.0;

/// What raised the waves.
#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    /// Speed 10 m above the water, and the horizontal unit vector it blows to.
    pub wind: f32,
    pub dir: V3,
    /// Open water upwind, km.
    pub fetch: f32,
    /// Height of old waves arriving from elsewhere, metres.
    pub swell: f32,
}

/// One wave: `a cos(k·x - w t + phase)`.
#[derive(Copy, Clone)]
struct Wave {
    /// Wave vector, rad/cm, and its unit direction.
    kx: f32,
    kz: f32,
    ux: f32,
    uz: f32,
    /// Amplitude, cm.
    a: f32,
    w: f32,
    phase: f32,
    length: f32,
}

/// Water at some points: where its particles are, and how that changes.
pub struct Surface {
    pub p: Vec<V3>,
    pub n: Vec<V3>,
    /// Way of each particle until the end of the exposure.
    pub motion: Vec<V3>,
    /// Share covered by foam, 0 to 1.
    pub foam: Vec<f32>,
    /// How ruffled the water is by the wind there, 1 on the average.
    pub gust: Vec<f32>,
}

pub struct Waves {
    /// Longest first.
    waves: Vec<Wave>,
    /// Slow swells of the wind that ruffle the water here and there, how much
    /// more or less than the mean they may, and what is left between them.
    gusts: Vec<Wave>,
    patchy: f32,
    calm: f32,
    /// Mean square slope that an octave of short waves adds, were ripples as
    /// steep as the others, and how steep they are compared with that.
    octave: f32,
    ripples: f32,
    /// How rare a crest must be to break, in standard deviations.
    rare: f32,
}

/// Angular frequency of waves with `k` rad/m on deep water.
fn frequency(k: f32) -> f32 {
    (G * k + SKIN * k * k * k).sqrt()
}

/// Wave number, rad/m, for an angular frequency.
fn number(w: f32) -> f32 {
    let mut k = w * w / G;
    for _ in 0..12 {
        k = w * w / (G + SKIN * k * k);
    }
    k
}

/// Share of the sea covered by whitecaps (Callaghan 2008).
fn whitecaps(wind: f32) -> f32 {
    if wind < 3.7 {
        0.0
    } else if wind < 10.2 {
        3.18e-5 * (wind - 3.7).powi(3)
    } else {
        4.82e-6 * (wind + 1.98).powi(3)
    }
}

/// How many standard deviations a normal variable exceeds with probability
/// `p` (Abramowitz and Stegun 26.2.23).
fn deviations(p: f32) -> f32 {
    let t = (-2.0 * p.clamp(1e-6, 0.5).ln()).sqrt();
    t - (2.515_517 + 0.802_853 * t + 0.010_328 * t * t) / (1.0 + 1.432_788 * t + 0.189_269 * t * t + 0.001_308 * t * t * t)
}

/// Raise the short waves until all slopes together have the mean square
/// `slope`. The spectrum fits heights, which the long waves make up; measured
/// slopes (Cox and Munk 1954) are up to three times what its tail contains.
/// Every octave gets the same share: were it more for the shortest, the water
/// would look like cloth.
fn steepen(waves: &mut [Wave], peak: f32, slope: f32) {
    let raised = |w: &Wave, k: f32| w.a * (1.0 + (k - 1.0) * ((w.w / (1.5 * peak)).ln()).clamp(0.0, 1.0));
    let sum = |k: f32| waves.iter().map(|w| (raised(w, k) * TAU / w.length).powi(2) * 0.5).sum::<f32>();
    let (mut lo, mut hi) = (1.0, 8.0);
    for _ in 0..24 {
        let k = 0.5 * (lo + hi);
        *if sum(k) < slope { &mut lo } else { &mut hi } = k;
    }
    waves.iter_mut().for_each(|w| w.a = raised(w, lo));
}

/// How much of its height a wave of some length, metres, has when ripples are
/// only so steep.
fn lowered(length: f32, ripples: f32) -> f32 {
    let short = ((RIPPLES[1] / length).ln() / (RIPPLES[1] / RIPPLES[0]).ln()).clamp(0.0, 1.0);
    1.0 + (ripples - 1.0) * short
}

impl Waves {
    pub fn new(at: &Weather, seed: u32) -> Waves {
        let u = at.wind.max(0.3);
        // Waves stop growing where they outrun the wind.
        let grown = |u: f32| (at.fetch * 1000.0).min(1737.0 * u * u);
        let highest = |u: f32| (22.0 * (G * G / (u * grown(u))).powf(1.0 / 3.0)).max(0.855 * G / u);
        let (fetch, peak) = (grown(u), highest(u));
        let mut r = Rng::new(seed);
        let turn = at.dir.z.atan2(at.dir.x);
        let make = |w: f32, a: f32, way: f32, r: &mut Rng| {
            let k = number(w);
            let (uz, ux) = way.sin_cos();
            Wave { kx: ux * k * 0.01, kz: uz * k * 0.01, ux, uz, a, w, phase: r.f() * TAU, length: TAU / k * 100.0 }
        };
        let energy = |w: f32| {
            let s = if w <= peak { 0.07 } else { 0.09 };
            let bump = (-(w - peak).powi(2) / (2.0 * (s * peak).powi(2))).exp();
            w.powi(-5) * (-1.25 * (peak / w).powi(4)).exp() * 3.3f32.powf(bump)
        };
        let (lo, hi) = ((0.7 * peak).ln(), frequency(TAU / SHORTEST).ln());
        let step = (hi - lo) / COUNT as f32;
        let mut waves: Vec<Wave> = (0..COUNT)
            .map(|i| {
                let w = (lo + (i as f32 + r.f()) * step).exp();
                // Rayleigh distributed heights, as real records show.
                let a = (2.0 * energy(w) * w * step * -(1.0 - r.f()).ln()).sqrt();
                let q = w / peak;
                let b = if q < 0.95 {
                    2.61 * q.powf(1.3)
                } else if q < 1.6 {
                    2.28 * q.powf(-1.3)
                } else {
                    10f32.powf(-0.4 + 0.8393 * (-0.567 * (q * q).ln()).exp())
                };
                let spread = ((2.0 * r.f() - 1.0) * (b * std::f32::consts::PI).tanh()).atanh() / b;
                make(w, a, turn + spread, &mut r)
            })
            .collect();
        // The formula fixes the shape; the height follows from growth laws.
        // They were fitted to winds that ruffle all of the water: light airs
        // do so only here and there, and a lake becomes a mirror.
        let calm = (u / RUFFLES).min(1.0);
        let tall = (0.0016 * u * (fetch / G).sqrt()).min(0.22 * u * u / G) * calm;
        let now = 4.0 * waves.iter().map(|w| w.a * w.a * 0.5).sum::<f32>().sqrt();
        waves.iter_mut().for_each(|w| w.a *= tall / now * 100.0);
        steepen(&mut waves, peak, 0.85 * (0.003 + 0.005_12 * u) * calm * calm);
        let near = waves.iter().filter(|w| w.length > 6.0 && w.length < 96.0);
        let octave = near.map(|w| (w.a * TAU / w.length).powi(2) * 0.5).sum::<f32>() / 4.0;
        // Glints on long waves are strokes along their crests. As many ripples
        // as in a fresh wind would break them up into dots.
        let ripples = ((u - RIPPLING[0]) / (RIPPLING[1] - RIPPLING[0])).clamp(0.0, 1.0);
        waves.iter_mut().for_each(|w| w.a *= lowered(w.length * 0.01, ripples));
        if at.swell > 0.0 {
            const N: usize = 24;
            let side = turn + 0.7;
            // Long on a sea, short on a pond.
            let long = TAU / number(highest(BEFORE));
            for i in 0..N {
                let length = long * 0.63 * 1.9f32.powf((i as f32 + r.f()) / N as f32);
                let a = at.swell * 100.0 / 4.0 * (2.0 / N as f32).sqrt();
                let way = side + 0.16 * r.gauss();
                waves.push(make(frequency(TAU / length), a, way, &mut r));
            }
        }
        waves.sort_by(|a, b| b.length.total_cmp(&a.length));
        const GUSTS: usize = 18;
        let gusts = (0..GUSTS)
            .map(|_| {
                let length = 900.0 * 60f32.powf(r.f());
                let (uz, ux) = (turn + 0.9 * r.gauss()).sin_cos();
                let k = TAU / length;
                // They travel with the wind.
                let w = k * u * 100.0 * 0.8;
                Wave { kx: ux * k, kz: uz * k, ux, uz, a: 0.115, w, phase: r.f() * TAU, length }
            })
            .collect();
        let even = (u / EVENLY).min(1.0);
        Waves { waves, gusts, patchy: 2.6 - 2.1 * even, calm: 0.05 + 0.4 * even, octave, ripples, rare: deviations(whitecaps(u)) }
    }

    /// The surface at rest positions `x`, `spacing` apart, at time `t`, and
    /// what moves until `t + dt`.
    pub fn at(&self, x: &[V3], spacing: &[f32], t: f32, dt: f32) -> Surface {
        const BATCH: usize = 1024;
        let parts = par::map(x.len().div_ceil(BATCH), |k| {
            let r = k * BATCH..((k + 1) * BATCH).min(x.len());
            self.batch(&x[r.clone()], &spacing[r], t, dt)
        });
        let mut s = Surface { p: vec![], n: vec![], motion: vec![], foam: vec![], gust: vec![] };
        for p in parts {
            s.p.extend(p.p);
            s.n.extend(p.n);
            s.motion.extend(p.motion);
            s.foam.extend(p.foam);
            s.gust.extend(p.gust);
        }
        s
    }

    fn batch(&self, x: &[V3], spacing: &[f32], t: f32, dt: f32) -> Surface {
        let n = x.len();
        let mut out = Surface { p: vec![V3::ZERO; n], n: vec![V3::ZERO; n], motion: vec![V3::ZERO; n], foam: vec![0.0; n], gust: vec![0.0; n] };
        for k in (0..n).step_by(8) {
            let lane = |l: usize| (k + l).min(n - 1);
            let px = Fx8::from_array(std::array::from_fn(|l| x[lane(l)].x));
            let pz = Fx8::from_array(std::array::from_fn(|l| x[lane(l)].z));
            let gap = Fx8::from_array(std::array::from_fn(|l| spacing[lane(l)]));
            let (at, normal, way, foam, gust) = self.eight(px, pz, gap, t, dt);
            let (at, normal, way) = (at.to_lanes(), normal.to_lanes(), way.to_lanes());
            let (foam, gust) = (foam.to_array(), gust.to_array());
            for l in 0..8.min(n - k) {
                let i = k + l;
                (out.p[i], out.n[i], out.motion[i]) = (x[i] + at[l], normal[l], way[l]);
                (out.foam[i], out.gust[i]) = (foam[l], gust[l]);
            }
        }
        out
    }

    /// Displacement, normal, motion, foam and gust of eight points.
    #[inline(always)]
    fn eight(&self, x: Fx8, z: Fx8, gap: Fx8, t: f32, dt: f32) -> (V3x8, V3x8, V3x8, Fx8, Fx8) {
        let zero = Fx8::zero();
        let mut gust = Fx8::zero();
        for g in &self.gusts {
            let phase = x * g.kx + z * g.kz + Fx8::splat(g.phase - g.w * t);
            gust = gust + phase.cos() * g.a;
        }
        let gust = (gust * self.patchy + 1.0).max(Fx8::splat(self.calm));
        let nearest = gap.to_array().into_iter().fold(f32::INFINITY, f32::min);
        let half = Fx8::splat(0.5) / gap;
        let (mut d, mut later) = (V3x8::zero(), V3x8::zero());
        // Derivatives of height and of the sideways way.
        let (mut hx, mut hz) = (zero, zero);
        let (mut dxx, mut dzz, mut dxz) = (zero, zero, zero);
        let mut past = [[zero; 3]; LAGS.len()];
        let mut steep = zero;
        for w in &self.waves {
            // Nothing shorter than two samples can be shown.
            if w.length < 2.0 * nearest {
                break;
            }
            let shown = (half * w.length - Fx8::one()).saturate();
            let ruffled = if w.length < 300.0 { gust } else { Fx8::one() };
            let a = shown * ruffled * w.a;
            let (s, c) = (x * w.kx + z * w.kz + Fx8::splat(w.phase - w.w * t)).sin_cos();
            let (sa, ca) = (s * a, c * a);
            let (ux, uz) = (w.ux * CHOP, w.uz * CHOP);
            d = d + V3x8::new(-(sa * ux), ca, -(sa * uz));
            let (sd, cd) = (w.w * dt).sin_cos();
            // A moment later the phase is smaller by w dt.
            let (sl, cl) = (sa * cd - ca * sd, ca * cd + sa * sd);
            later = later + V3x8::new(-(sl * ux), cl, -(sl * uz));
            hx = hx - sa * w.kx;
            hz = hz - sa * w.kz;
            dxx = dxx - ca * (ux * w.kx);
            dzz = dzz - ca * (uz * w.kz);
            dxz = dxz - ca * (ux * w.kz);
            if w.length > BREAKING * 100.0 {
                let k = TAU / w.length * CHOP;
                steep = steep + (a * k) * (a * k) * 0.5;
                for (q, lag) in past.iter_mut().zip(LAGS) {
                    let (sl, cl) = (w.w * lag).sin_cos();
                    let was = ca * cl - sa * sl;
                    q[0] = q[0] - was * (ux * w.kx);
                    q[1] = q[1] - was * (uz * w.kz);
                    q[2] = q[2] - was * (ux * w.kz);
                }
            }
        }
        let tx = V3x8::new(Fx8::one() + dxx, hx, dxz);
        let tz = V3x8::new(dxz, hz, Fx8::one() + dzz);
        let n = tz.cross(tx).norm();
        let mut foam = zero;
        if self.rare < 4.0 {
            let sigma = steep.sqrt().max(Fx8::splat(1e-4));
            for (q, lag) in past.iter().zip(LAGS) {
                let j = (Fx8::one() + q[0]) * (Fx8::one() + q[1]) - q[2] * q[2];
                // Where the surface is squeezed most, crests topple.
                let over = ((Fx8::one() - j) / sigma - Fx8::splat(self.rare)) * 1.6;
                foam = foam.max(over.saturate() * (-lag / FOAM_LIFE).exp());
            }
        }
        (d, n, later - d, foam, gust)
    }

    /// Mean square slope that an octave of the waves below a metre adds, and
    /// how steep ripples are compared with it.
    pub fn slope_per_octave(&self) -> (f32, f32) {
        (self.octave, self.ripples)
    }

    /// Standard deviation of the height, cm.
    pub fn swing(&self) -> f32 {
        self.waves.iter().map(|w| w.a * w.a * 0.5).sum::<f32>().sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    fn sea(wind: f32) -> Waves {
        Waves::new(&Weather { wind, dir: V3::X, fetch: 1e4, swell: 0.0 }, 5)
    }

    fn patch(side: f32, n: usize) -> Vec<V3> {
        let at = |i: usize| (i as f32 / n as f32 - 0.5) * side;
        (0..n * n).map(|i| v3(at(i % n), 0.0, at(i / n))).collect()
    }

    #[test]
    fn a_lake_becomes_a_mirror_when_the_wind_dies() {
        let slope = |wind: f32| {
            let w = Waves::new(&Weather { wind, dir: V3::X, fetch: 0.6, swell: 0.0 }, 5);
            // Patches of 4 m all over the lake: some lie calm in any wind.
            let x: Vec<V3> = patch(48_000.0, 5).into_iter().flat_map(|c| patch(400.0, 20).into_iter().map(move |p| p + c)).collect();
            let s = w.at(&x, &vec![4.0; x.len()], 3.0, 0.02);
            (s.n.iter().map(|n| (n.x * n.x + n.z * n.z) / (n.y * n.y)).sum::<f32>() / x.len() as f32).sqrt()
        };
        let [none, air, breeze] = [0.0, 0.7, 3.0].map(slope);
        assert!(none < 0.01 && (0.01..0.04).contains(&air) && breeze > 0.08, "{none} {air} {breeze}");
    }

    #[test]
    fn light_airs_leave_calm_lanes_and_a_breeze_does_not() {
        let share = |wind: f32| {
            let x = patch(60_000.0, 90);
            let gust = sea(wind).at(&x, &vec![600.0; x.len()], 3.0, 0.02).gust;
            let mean = gust.iter().sum::<f32>() / gust.len() as f32;
            assert!((0.8..1.25).contains(&mean), "{mean} of the wind");
            gust.iter().filter(|g| **g < 0.35).count() as f32 / gust.len() as f32
        };
        let (airs, breeze) = (share(1.0), share(8.0));
        assert!(airs > 0.12 && breeze < 0.05, "{airs} {breeze} of the water lie calm");
    }

    /// Slopes of the shortest waves and of those about a metre, an octave each.
    #[test]
    fn ripples_come_with_the_wind() {
        let share = |wind: f32| {
            let w = sea(wind);
            let of = |from: f32| {
                let octave = w.waves.iter().filter(|w| w.length > from && w.length < 2.0 * from);
                octave.map(|w| (w.a * TAU / w.length).powi(2)).sum::<f32>()
            };
            (of(5.5) / of(80.0)).sqrt()
        };
        let [air, breeze, fresh] = [2.5, 4.0, 8.0].map(share);
        assert!(air < 0.2 && breeze > 1.5 * air && breeze < 0.6 && fresh > 0.7, "{air} {breeze} {fresh}");
    }

    #[test]
    fn old_waves_are_as_long_as_the_water_lets_them_grow() {
        // The longest of them, metres, on a lake and on the sea.
        let longest = |fetch: f32| {
            let w = Waves::new(&Weather { wind: 0.5, dir: V3::X, fetch, swell: 0.3 }, 5);
            w.waves[0].length * 0.01
        };
        let (lake, sea) = (longest(0.6), longest(300.0));
        assert!((1.5..4.0).contains(&lake) && (80.0..130.0).contains(&sea), "{lake} {sea}");
    }

    #[test]
    fn heights_and_slopes_follow_the_wind() {
        // At 8 m/s the growth law stops at 1.36 m from trough to crest.
        let w = sea(8.0);
        assert!((4.0 * w.swing() / 136.3 - 1.0).abs() < 0.04, "{}", 4.0 * w.swing());
        let x = patch(30_000.0, 160);
        let s = w.at(&x, &vec![30.0; x.len()], 3.0, 0.02);
        let mean = |f: &dyn Fn(usize) -> f32| (0..x.len()).map(f).sum::<f32>() / x.len() as f32;
        let var = mean(&|i| s.p[i].y.powi(2));
        assert!((var.sqrt() / w.swing() - 1.0).abs() < 0.12, "{}", var.sqrt());
        // Sharp crests and wide troughs.
        assert!(mean(&|i| s.p[i].y.powi(3)) > 0.0 || mean(&|i| (s.p[i].x - x[i].x) * s.n[i].x) < 0.0);
        // What the geometry shows down to 60 cm and some five octaves of
        // shorter waves add up to the measured slopes.
        let shown = mean(&|i| 1.0 / s.n[i].y.powi(2) - 1.0);
        let all = shown + 5.0 * w.slope_per_octave().0;
        assert!((all / (0.003 + 0.00512 * 8.0) - 1.0).abs() < 0.35, "{shown} {all}");
    }

    #[test]
    fn normals_and_motion_agree_with_positions() {
        let w = sea(6.0);
        let (e, dt) = (0.5, 1e-3);
        for c in patch(5000.0, 6) {
            let x = [c, c + V3::X * e, c + V3::Z * e];
            let s = w.at(&x, &[8.0; 3], 1.7, dt);
            let n = (s.p[2] - s.p[0]).cross(s.p[1] - s.p[0]).norm();
            assert!(n.dot(s.n[0]) > 0.9995, "{n:?} {:?}", s.n[0]);
            let next = w.at(&x, &[8.0; 3], 1.7 + dt, dt);
            assert!((s.p[0] + s.motion[0] - next.p[0]).len() < 2e-2);
        }
    }

    #[test]
    fn foam_is_as_rare_as_the_wind_says() {
        let cover = |wind: f32| {
            let x = patch(20_000.0, 200);
            let s = sea(wind).at(&x, &vec![40.0; x.len()], 9.0, 0.02);
            s.foam.iter().filter(|f| **f > 0.3).count() as f32 / x.len() as f32
        };
        let (calm, fresh, gale) = (cover(3.0), cover(9.0), cover(16.0));
        assert_eq!(calm, 0.0);
        assert!(fresh > 0.001 && fresh < 0.05 && gale > fresh && gale < 0.3, "{fresh} {gale}");
    }
}
