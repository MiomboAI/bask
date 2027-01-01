//! Gravity-capillary ripples and seamless sub-mesh wave handoff for open water.
//!
//! Large waves are displaced on the water mesh (`waves.rs`) down to twice the
//! local triangle spacing. This module supplies everything shorter — from
//! sub-mesh gravity waves down to millimetre capillary ripples — using the
//! Elfouhaily (1997) / Hwang (2005) curvature spectrum calibrated to Cox & Munk
//! (1954) mean-square slopes, true gravity-capillary dispersion with surface
//! tension, hydrodynamic windward/lee and cat's-paw patchiness, organic wave
//! groups, and exact complementary variance handoff from mesh geometry to
//! analytic normals and sub-pixel roughness.

use crate::waves::{Waves, Weather};
use em_base::hash::Rng;
use em_base::power::power;
use em_base::{Fx8, V3x8};
use std::f32::consts::{PI, TAU};

const G: f32 = 9.81;
/// Surface tension over water density, m^3/s^2.
const SKIN: f32 = 7.2e-5;
/// Wavenumber (rad/m) and minimum phase speed (m/s) of capillary waves.
const KM: f32 = 369.1;
const CM: f32 = 0.2305;
/// Wind speed (m/s) below which wind waves calm down toward a mirror.
const RUFFLES: f32 = 2.0;
/// Logarithmic wavelength bands (cm), longest to shortest, and wavelets per band.
const BANDS: usize = 12;
const PER_BAND: usize = 8;
const LONGEST_CM: f32 = 400.0;
const SHORTEST_CM: f32 = 0.30;
/// Local cat's-paw gust patches (cm) advected with the wind.
const CATSPAW_LEN: [f32; 4] = [190.0, 380.0, 740.0, 1450.0];

/// Gravity-capillary angular frequency (rad/s) for wavenumber `k` (rad/m).
#[inline]
pub fn dispersion(k_m: f32) -> f32 {
    (G * k_m + SKIN * k_m * k_m * k_m).sqrt()
}

/// Phase speed (m/s) for wavenumber `k` (rad/m).
#[inline]
pub fn phase_speed(k_m: f32) -> f32 {
    dispersion(k_m) / k_m.max(1e-6)
}

/// Cox & Munk (1954) clean-sea total mean-square slope at wind `u10` (m/s),
/// smoothly calmed below `RUFFLES` so lakes and pools stay mirrors in dead air.
pub fn cox_munk_mss(u10: f32) -> f32 {
    let u = u10.max(0.0);
    let calm = (u / RUFFLES).min(1.0);
    (0.003 + 0.005_12 * u) * calm * calm
}

/// One directional gravity-capillary wavelet in cm / rad units.
#[derive(Copy, Clone)]
struct Wavelet {
    kx: f32,
    kz: f32,
    k_cm: f32,
    ux: f32,
    uz: f32,
    /// Slope amplitude `k * a` when 100% supplied by this field.
    slope: f32,
    /// Slope variance `0.5 * slope^2` contributed when full.
    var: f32,
    /// Wavelength, cm.
    length: f32,
    /// Angular frequency, rad/s (true gravity-capillary dispersion).
    w: f32,
    phase: f32,
    /// Share of this band's target slope variance already present in the mesh at `gap -> 0`.
    mesh_share: f32,
    /// How strongly windward/lee and cat's-paw patches modulate this wavelet (0 for long, 1 for short).
    patch: f32,
    /// How strongly forward wave crests steepen this capillary band.
    crest_boost: f32,
}

/// One local cat's-paw gust wave.
#[derive(Copy, Clone)]
struct Gust {
    kx: f32,
    kz: f32,
    w: f32,
    phase: f32,
    amp: f32,
}

/// Local surface hit geometry for evaluating `Ripples::eval8`.
#[derive(Copy, Clone)]
pub struct RippleAt {
    /// Object-space hit position and mesh shading normal.
    pub p: V3x8,
    pub n: V3x8,
    /// Surface foam share (`uv[0]`) and large-scale wind gust (`uv[1]`).
    pub uv: [Fx8; 2],
    /// Local mesh triangle spacing, cm.
    pub gap: Fx8,
    /// Half-pixel footprint across the view and gently foreshortened along view, cm.
    pub foot: [Fx8; 2],
    /// Unit horizontal view direction `(vx, vz)`.
    pub view: [Fx8; 2],
}

/// Resolved ripple gradient, analytic curvature `[hxx, hxz, hzz]`, and
/// unresolved sub-pixel slope variance split across and along the view.
#[derive(Copy, Clone)]
pub struct RippleOut {
    pub grad: V3x8,
    pub curv: [Fx8; 3],
    pub lost_perp: Fx8,
    pub lost_par: Fx8,
}

impl RippleOut {
    /// Total unresolved sub-pixel slope variance (`E[sx^2 + sz^2]`).
    #[inline(always)]
    pub fn lost(&self) -> Fx8 {
        self.lost_perp + self.lost_par
    }
}

/// Complete sub-mesh gravity-capillary ripple field for one body of water.
#[derive(Clone)]
pub struct Ripples {
    /// Sorted longest to shortest.
    wavelets: Vec<Wavelet>,
    /// Cumulative slope variance of wavelets `i..` (for O(1) sub-pixel tail lookup).
    tail_var: Vec<f32>,
    /// Unresolved viscous tail shorter than `SHORTEST_CM`.
    sub_var: f32,
    /// Local cat's-paw wind patches.
    gusts: [Gust; 4],
    /// Strength of local cat's-paw modulation (stronger in light/moderate wind).
    catspaw: f32,
    /// Horizontal unit wind direction.
    wx: f32,
    wz: f32,
    /// Reciprocal of wave height standard deviation (1/cm) for crest/trough detection.
    inv_swing: f32,
    /// Windward/lee modulation normaliser so RMS(hydro) stays close to 1 at all winds.
    hydro_norm: f32,
    /// Wind speed, m/s (for diagnostics and tests).
    wind: f32,
}

/// Elfouhaily (1997) / Hwang (2005) omnidirectional curvature spectrum `B(k)`
/// and directional spreading factor `Delta(k)` at wavenumber `k` (rad/m).
fn spectrum(k: f32, u10: f32, fetch_km: f32) -> (f32, f32) {
    let u = u10.max(0.3);
    let x_eff = (fetch_km.max(0.05) * 1000.0).min(1737.0 * u * u);
    let x_hat = G * x_eff / (u * u);
    let omega_c = (0.84 * (x_hat / 2.2e4).powf(0.4).tanh().powf(-0.75)).clamp(0.84, 5.0);
    let kp = G * (omega_c / u).powi(2);
    let cp = phase_speed(kp);
    let c = phase_speed(k);
    // Wu (1982) drag coefficient for friction velocity u*.
    let cd = (0.8 + 0.065 * u) * 1e-3;
    let ustar = cd.sqrt() * u;

    // Long-wave equilibrium curvature spectrum B_l(k) with viscous rolloff at mm scales.
    let alpha_p = 6e-3 * omega_c.sqrt();
    let sigma = 0.08 * (1.0 + 4.0 * omega_c.powi(-3));
    let gamma = if omega_c <= 1.0 { 1.7 } else { 1.7 + 6.0 * omega_c.log10() };
    let r = ((k / kp).sqrt() - 1.0) / sigma;
    let jp = gamma.powf((-0.5 * r * r).exp());
    let l_pm = (-1.25 * (kp / k).powi(2)).exp();
    let fp = l_pm * jp * (-(omega_c / 10f32.sqrt()) * ((k / kp).sqrt() - 1.0)).exp();
    let visc = (-(k / 1800.0).powi(2)).exp();
    let b_l = 0.5 * alpha_p * (cp / c) * fp * visc;

    // Elfouhaily (1997) short-wave gravity-capillary curvature spectrum B_h(k):
    // keeps capillary energy faithful to real wind physics instead of overfilling
    // sub-centimetre ripples into cloth-like aliasing.
    let mut alpha_m = if ustar < CM {
        1e-2 * (1.0 + 0.65 * (ustar / CM).max(1e-3).ln()).max(0.0)
    } else {
        1e-2 * (1.0 + 3.0 * (ustar / CM).ln())
    };
    if ustar < CM {
        let onset = ((ustar - 0.045) / 0.055).clamp(0.0, 1.0);
        alpha_m = alpha_m.max(1e-2 * 0.16 * onset);
    }
    let fm = (-0.25 * (k / KM - 1.0).powi(2)).exp();
    let b_h = 0.5 * alpha_m * (CM / c) * fm * l_pm * visc;

    // Elfouhaily directional spreading Delta(k): narrows at swell scales and
    // broadens smoothly across short gravity-capillary ripples so facets crisscross
    // organically at oblique angles rather than aligning into a regular grid.
    let a0 = 2f32.ln() * 0.22;
    let am = 0.12 * ustar / CM;
    let delta = (a0 + 3.8 * (c / cp).powf(2.5) + am * (CM / c).powf(2.0)).tanh();
    ((b_l + b_h).max(0.0), delta.clamp(0.0, 0.80))
}

/// Sample an angle in `[-pi/2, pi/2]` from `(1 + delta * cos(2 * theta)) / pi`
/// using stratified quantiles `u` in `(0, 1)`.
fn sample_angle(u: f32, delta: f32) -> f32 {
    let target = (u - 0.5) * PI;
    let mut theta = target;
    for _ in 0..5 {
        let f = theta + 0.5 * delta * (2.0 * theta).sin() - target;
        let df = (1.0 + delta * (2.0 * theta).cos()).max(0.1);
        theta = (theta - f / df).clamp(-0.485 * PI, 0.485 * PI);
    }
    theta
}

impl std::fmt::Debug for Ripples {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ripples").field("wind", &self.wind).field("wavelets", &self.wavelets.len()).finish()
    }
}

impl Ripples {
    /// Build a gravity-capillary ripple field paired seamlessly with `waves`.
    #[inline(never)]
    pub fn new(at: &Weather, waves: &Waves, seed: u32) -> Ripples {
        let u = at.wind.max(0.0);
        let calm = (u / RUFFLES).min(1.0);
        let turn = at.dir.z.atan2(at.dir.x);
        let (wz, wx) = turn.sin_cos();
        let swing = waves.swing().max(0.5);
        let mut r = Rng::new(seed ^ 0x51a9_7e31);

        // Local cat's-paw wind patches advected at 80% of wind speed.
        let gust_speed = u.max(0.4) * 100.0 * 0.8;
        let gusts = std::array::from_fn(|i| {
            let len = CATSPAW_LEN[i];
            let k = TAU / len;
            let (sz, sx) = (turn + 0.85 * r.gauss()).sin_cos();
            Gust { kx: sx * k, kz: sz * k, w: k * gust_speed, phase: r.f() * TAU, amp: 0.26 }
        });

        let target_total = cox_munk_mss(u);
        let gerstner = 1.0 + 0.14 * (u / 10.0).min(1.5);
        let mesh_long = waves.mesh_slope_band(LONGEST_CM, f32::INFINITY) * gerstner;
        let mesh_all = waves.mesh_slope_band(0.0, f32::INFINITY) * gerstner;
        // Cat's-paws dominate light airs and fade out as wind ruffles the whole sea evenly.
        let catspaw = (1.0 - ((u - 2.0) / 3.5).clamp(0.0, 1.0) * 0.80) * calm;
        let hydro_norm = (1.0 + 0.05 + 0.30 * mesh_all.min(0.08) + 0.12 * catspaw * catspaw).sqrt().recip();
        let short_budget = (target_total - mesh_long).max(0.0);
        if short_budget <= 1e-7 {
            return Ripples {
                wavelets: vec![],
                tail_var: vec![0.0],
                sub_var: 0.0,
                gusts,
                catspaw: 0.0,
                wx,
                wz,
                inv_swing: 1.0 / swing,
                hydro_norm: 1.0,
                wind: u,
            };
        }

        // Integrate curvature spectrum over each band and the tiny viscous tail below SHORTEST_CM.
        let ratio = (SHORTEST_CM / LONGEST_CM).powf(1.0 / BANDS as f32);
        let mut band_spec = [0.0f32; BANDS];
        let mut band_delta = [0.0f32; BANDS];
        let mut spec_sum = 0.0f32;
        for b in 0..BANDS {
            let hi = LONGEST_CM * power(ratio, b as i32);
            let lo = hi * ratio;
            let (mut sum_b, mut sum_d) = (0.0f32, 0.0f32);
            const SUB: usize = 8;
            let dlnk = (hi / lo).ln() / SUB as f32;
            for s in 0..SUB {
                let lam_cm = hi * (lo / hi).powf((s as f32 + 0.5) / SUB as f32);
                let (bk, dk) = spectrum(TAU / (lam_cm * 0.01), u, at.fetch);
                let w = bk * dlnk;
                sum_b += w;
                sum_d += w * dk;
            }
            band_spec[b] = sum_b;
            band_delta[b] = if sum_b > 0.0 { sum_d / sum_b } else { 0.25 };
            spec_sum += sum_b;
        }
        let mut sub_spec = 0.0f32;
        let dlnk_sub = (SHORTEST_CM / 0.12).ln() / 6.0;
        for s in 0..6 {
            let lam_cm = SHORTEST_CM * (0.12 / SHORTEST_CM).powf((s as f32 + 0.5) / 6.0);
            sub_spec += spectrum(TAU / (lam_cm * 0.01), u, at.fetch).0 * dlnk_sub;
        }
        let mut mesh_band = [0.0f32; BANDS];
        for b in 0..BANDS {
            let hi = LONGEST_CM * power(ratio, b as i32);
            let lo = hi * ratio;
            mesh_band[b] = waves.mesh_slope_band(lo, hi) * gerstner;
        }
        let total_at = |s: f32| -> f32 {
            (0..BANDS).map(|b| (s * band_spec[b]).max(mesh_band[b])).sum::<f32>() + s * sub_spec
        };
        let (mut lo_s, mut hi_s) = (0.0f32, short_budget / (spec_sum + sub_spec).max(1e-9) * 2.0 + 1.0);
        for _ in 0..24 {
            let mid = 0.5 * (lo_s + hi_s);
            if total_at(mid) < short_budget {
                lo_s = mid;
            } else {
                hi_s = mid;
            }
        }
        // Floor calibration so fetch-limited wind seas whose mesh already fills
        // gravity-wave MSS still keep physical capillary ripples below 5 cm.
        let scale = (0.5 * (lo_s + hi_s)).max(0.65 * calm * calm);
        let sub_var = sub_spec * scale;

        let mut wavelets = Vec::with_capacity(BANDS * PER_BAND);
        for b in 0..BANDS {
            let hi = LONGEST_CM * power(ratio, b as i32);
            let lo = hi * ratio;
            let target_b = (band_spec[b] * scale).max(mesh_band[b]);
            if target_b <= 1e-8 {
                continue;
            }
            let mesh_share = (mesh_band[b] / target_b).clamp(0.0, 1.0);
            let mut weights = [0.0f32; PER_BAND];
            let mut w_sum = 0.0f32;
            for j in 0..PER_BAND {
                let w = 0.6 + 0.85 * (-(1.0 - r.f()).max(1e-4).ln()).sqrt().min(1.45);
                weights[j] = w * w;
                w_sum += weights[j];
            }
            for j in 0..PER_BAND {
                let u_lam = (j as f32 + 0.10 + 0.80 * r.f()) / PER_BAND as f32;
                let length = hi * (lo / hi).powf(u_lam);
                let k_cm = TAU / length;
                let k_m = k_cm * 100.0;
                // Golden-ratio azimuth sequence across bands prevents orthogonal
                // grid beating while giving broad natural crisscrossing directions.
                let idx_all = (b * PER_BAND + j) as f32;
                let u_ang = ((idx_all * 0.618_034 + 0.08 * (r.f() - 0.5)).rem_euclid(1.0)).clamp(0.01, 0.99);
                let way = turn + sample_angle(u_ang, band_delta[b]);
                let (uz, ux) = way.sin_cos();
                let var = target_b * (weights[j] / w_sum);
                let slope = (2.0 * var).sqrt();
                let patch = ((60.0 / length).ln() / (60.0 / 12.0f32).ln()).clamp(0.0, 1.0);
                // Capillary band (0.4..5 cm) steepens gently ahead of steep crests.
                let crest_boost = if length < 5.0 {
                    ((5.0 - length) / 3.5).clamp(0.0, 1.0) * 0.35
                } else {
                    0.0
                };
                wavelets.push(Wavelet {
                    kx: ux * k_cm,
                    kz: uz * k_cm,
                    k_cm,
                    ux,
                    uz,
                    slope,
                    var,
                    length,
                    w: dispersion(k_m),
                    phase: r.f() * TAU,
                    mesh_share,
                    patch,
                    crest_boost,
                });
            }
        }
        for i in 1..wavelets.len() {
            let mut j = i;
            while j > 0 && wavelets[j - 1].length < wavelets[j].length {
                wavelets.swap(j - 1, j);
                j -= 1;
            }
        }
        let mut tail_var = vec![0.0f32; wavelets.len() + 1];
        for i in (0..wavelets.len()).rev() {
            tail_var[i] = tail_var[i + 1] + wavelets[i].var;
        }
        Ripples { wavelets, tail_var, sub_var, gusts, catspaw, wx, wz, inv_swing: 1.0 / swing, hydro_norm, wind: u }
    }

    /// Evaluate resolved gravity-capillary slopes `(dh/dx, 0, dh/dz)`,
    /// analytic curvature `[hxx, hxz, hzz]`, and anisotropic unresolved
    /// sub-pixel slope variance for eight surface hits at per-lane shutter `time`.
    #[inline(never)]
    pub fn eval8(&self, at: &RippleAt, time: Fx8) -> RippleOut {
        let zero = Fx8::zero();
        if self.wavelets.is_empty() {
            return RippleOut { grad: V3x8::zero(), curv: [zero; 3], lost_perp: zero, lost_par: zero };
        }
        let (p, n, uv, gap) = (at.p, at.n, at.uv, at.gap);
        let ([foot_perp, foot_par], [vx, vz]) = (at.foot, at.view);
        let one = Fx8::one();
        let (wx, wz) = (Fx8::splat(self.wx), Fx8::splat(self.wz));

        // 1. Hydrodynamic modulation: windward faces & crests steeper, lee troughs softer
        // yet retaining crisp multi-scale capillary texture across every dark slope.
        let crest = (p.y * self.inv_swing).clamp(-1.5, 1.5);
        let along_wind = n.x * wx + n.z * wz;
        let hydro = (one + crest * 0.24 - along_wind * 0.44).clamp(0.62, 1.44) * self.hydro_norm;
        // Steep forward faces of elevated crests boost short capillary ripples organically.
        let fwd_crest = ((along_wind - Fx8::splat(0.04)) * 4.5).saturate() * ((crest - Fx8::splat(0.05)) * 1.5).saturate();

        // 2. Local cat's-paw wind gusts combined with mesh-level gust field `uv[1]`.
        // In fresh winds (> 2.5 m/s) damp gust contrast gently so a single gust
        // band never carves a detached glitter island out of a uniform wind sea.
        let mut g_sum = zero;
        if self.catspaw > 0.01 {
            for g in &self.gusts {
                let ph = p.x.mul_add(Fx8::splat(g.kx), p.z.mul_add(Fx8::splat(g.kz), Fx8::splat(g.phase) - time * g.w));
                g_sum = ph.cos().mul_add(Fx8::splat(g.amp), g_sum);
            }
        }
        let gust_damp = 1.0 - ((self.wind - 2.5) / 2.5).clamp(0.0, 1.0) * 0.55;
        let uv_gust = (uv[1] - one).mul_add(Fx8::splat(gust_damp), one);
        let local_gust = g_sum.mul_add(Fx8::splat(self.catspaw), one).clamp(0.75, 1.30);
        let patch_mod = (uv_gust * local_gust * hydro).clamp(0.68, 1.50);
        let patch_mod2 = patch_mod * patch_mod;

        // Multi-scale organic domain warp so ripple crests curve gently over swells
        // instead of forming straight periodic rails.
        let w1 = (p.x * 0.021 + p.z * 0.015 - time * 1.4).sin();
        let w2 = (p.x * -0.014 + p.z * 0.025 - time * 1.2).cos();
        let w3 = (p.x * 0.067 - p.z * 0.051 - time * 2.2).sin();
        let w4 = (p.x * 0.055 + p.z * 0.063 - time * 2.0).cos();
        let (px_w, pz_w) = (p.x + w1 * 2.0 + w3 * 0.45, p.z + w2 * 2.0 + w4 * 0.45);
        let (px_l, pz_l) = (p.x + w1 * 12.0, p.z + w2 * 12.0);

        let inv_2gap = Fx8::splat(0.5) / gap.max(Fx8::splat(0.25));
        let min_foot = foot_perp.to_array().into_iter().fold(f32::INFINITY, f32::min);
        let max_gap = gap.to_array().into_iter().fold(0.0f32, f32::max);
        let inv_pi = Fx8::splat(1.0 / PI);
        let clear_water = (one - uv[0]).saturate();

        let (mut gx, mut gz) = (zero, zero);
        let (mut hxx, mut hxz, mut hzz) = (zero, zero, zero);
        let half_sub = Fx8::splat(0.5 * self.sub_var) * patch_mod2;
        let (mut lost_perp, mut lost_par) = (half_sub, half_sub);

        for (idx, wv) in self.wavelets.iter().enumerate() {
            // Skip wavelets strictly below every lane's Nyquist cutoff in O(1).
            if wv.length < 1.32 * min_foot {
                let half_tail = Fx8::splat(0.5 * self.tail_var[idx]) * patch_mod2;
                lost_perp = lost_perp + half_tail;
                lost_par = lost_par + half_tail;
                break;
            }
            let (need2, need) = if wv.mesh_share == 0.0 {
                (one, one)
            } else {
                if wv.mesh_share >= 0.999 && wv.length >= 4.0 * max_gap {
                    continue;
                }
                let w_mesh = inv_2gap.mul_sub(Fx8::splat(wv.length), one).saturate();
                let n2 = (one - w_mesh * w_mesh * wv.mesh_share).max(zero);
                if !n2.gt(Fx8::splat(1e-5)).any() {
                    continue;
                }
                (n2, n2.sqrt())
            };

            // Nyquist-clean anisotropic filter: ripples resolved across the pixel
            // stay crisp mirror normals while foreshortened sub-pixel waves roll
            // into directional roughness along the view rather than aliasing.
            let (ux, uz) = (Fx8::splat(wv.ux), Fx8::splat(wv.uz));
            let u_par = ux * vx + uz * vz;
            let u_perp = ux * (-vz) + uz * vx;
            let k_cm = Fx8::splat(wv.k_cm);
            let k_par = u_par * (k_cm * foot_par);
            let k_perp = u_perp * (k_cm * foot_perp);
            let phi = (k_par * k_par + k_perp * k_perp).sqrt() * inv_pi;
            let keep = (Fx8::splat(1.35) - phi * 0.90).saturate();

            let mut mod_amp = if wv.patch >= 0.999 {
                patch_mod
            } else if wv.patch <= 1e-4 {
                uv_gust
            } else {
                Fx8::splat(wv.patch).mix(uv_gust, patch_mod)
            };
            if wv.crest_boost > 0.0 {
                mod_amp = mod_amp * (one + fwd_crest * wv.crest_boost);
            }
            let var_here = need2 * Fx8::splat(wv.var) * (mod_amp * mod_amp);
            let lost_here = (one - keep * keep) * var_here;
            lost_perp = (u_perp * u_perp).mul_add(lost_here, lost_perp);
            lost_par = (u_par * u_par).mul_add(lost_here, lost_par);

            if keep.gt(Fx8::splat(1e-4)).any() {
                let (kx, kz) = (Fx8::splat(wv.kx), Fx8::splat(wv.kz));
                let (x, z) = if wv.patch > 0.25 { (px_w, pz_w) } else { (px_l, pz_l) };
                let ph = x.mul_add(kx, z.mul_add(kz, Fx8::splat(wv.phase) - time * wv.w));
                let (s, c) = ph.sin_cos();
                let amp = need * keep * mod_amp * Fx8::splat(-wv.slope);
                let d = s * amp;
                gx = d.mul_add(ux, gx);
                gz = d.mul_add(uz, gz);
                // Analytic curvature weighted by `keep` acts like sinc filtering
                // so resolved ripples give exact linear glint tilt without aliasing.
                let dc = c * amp * keep;
                hxx = dc.mul_add(Fx8::splat(wv.ux * wv.kx), hxx);
                hxz = dc.mul_add(Fx8::splat(wv.ux * wv.kz), hxz);
                hzz = dc.mul_add(Fx8::splat(wv.uz * wv.kz), hzz);
            }
        }

        let fade = clear_water;
        let fade2 = fade * fade;
        RippleOut {
            grad: V3x8::new(gx * fade, zero, gz * fade),
            curv: [hxx * fade, hxz * fade, hzz * fade],
            lost_perp: lost_perp * fade2,
            lost_par: lost_par * fade2,
        }
    }

    /// Wind speed (m/s) this ripple field was built for.
    pub fn wind(&self) -> f32 {
        self.wind
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, V3};

    fn make(wind: f32, fetch: f32) -> (Waves, Ripples) {
        let at = Weather { wind, dir: V3::X, fetch, swell: 0.0 };
        let w = Waves::new(&at, 11);
        let r = Ripples::new(&at, &w, 11);
        (w, r)
    }

    #[test]
    fn capillary_dispersion_matches_physical_phase_speeds() {
        let speed_cm = |lam_cm: f32| phase_speed(TAU / (lam_cm * 0.01)) * 100.0;
        let (s1, s17, s3, s5) = (speed_cm(1.0), speed_cm(1.7), speed_cm(3.0), speed_cm(5.0));
        assert!((23.0..26.0).contains(&s1), "1 cm: {s1}");
        assert!((22.8..23.5).contains(&s17), "1.7 cm: {s17}");
        assert!((24.0..26.5).contains(&s3), "3 cm: {s3}");
        assert!((28.0..31.0).contains(&s5), "5 cm: {s5}");
    }

    #[test]
    fn total_mean_square_slope_matches_cox_and_munk_at_2_5_10_ms() {
        for wind in [2.0f32, 5.0, 10.0] {
            let (w, r) = make(wind, 300.0);
            let want = 0.003 + 0.005_12 * wind;
            // Sample across 480 m so large 9..540 m wind-gust patches average to 1.
            let n = 32usize;
            let pts: Vec<V3> = (0..n * n).map(|i| v3((i % n) as f32 * 1_517.0, 0.0, (i / n) as f32 * 1_517.0)).collect();
            let gap = 20.0f32;
            let surf = w.at(&pts, &vec![gap; pts.len()], 2.0, 0.0);
            let (mut mss_x, mut mss_z, mut lost_sum) = (0.0f64, 0.0f64, 0.0f64);
            for c in (0..pts.len()).step_by(8) {
                let p = V3x8::from_lanes(|l| surf.p[c + l]);
                let nm = V3x8::from_lanes(|l| surf.n[c + l]);
                let uv = [Fx8::zero(), Fx8::from_array(std::array::from_fn(|l| surf.skin[c + l][1]))];
                let at = RippleAt { p, n: nm, uv, gap: Fx8::splat(gap), foot: [Fx8::splat(0.05); 2], view: [Fx8::zero(), Fx8::one()] };
                let out = r.eval8(&at, Fx8::splat(2.0));
                let (grad, lost) = (out.grad, out.lost());
                for l in 0..8 {
                    let nl = nm.lane(l);
                    let gl = grad.lane(l);
                    let sx = -nl.x / nl.y.max(0.1) + gl.x;
                    let sz = -nl.z / nl.y.max(0.1) + gl.z;
                    mss_x += (sx * sx) as f64;
                    mss_z += (sz * sz) as f64;
                    lost_sum += lost.lane(l) as f64;
                }
            }
            let total = (mss_x + mss_z + lost_sum) / pts.len() as f64;
            let ratio = total as f32 / want;
            assert!((0.78..1.25).contains(&ratio), "U10={wind}: got {total:.5}, Cox&Munk={want:.5}, ratio={ratio:.3}");
            let cu = mss_z / mss_x.max(1e-9);
            assert!(cu > 0.35 && cu < 1.35, "U10={wind}: cross/upwind={cu:.3}");
        }
    }

    #[test]
    fn handoff_across_spacing_and_footprint_has_no_seam() {
        let (w, r) = make(3.0, 1.5);
        let n = 24usize;
        let pts: Vec<V3> = (0..n * n).map(|i| v3((i % n) as f32 * 2_017.0, 0.0, (i / n) as f32 * 2_017.0)).collect();
        let measure = |gap: f32, foot: f32| -> f32 {
            let surf = w.at(&pts, &vec![gap; pts.len()], 1.5, 0.0);
            let mut sum = 0.0f64;
            for c in (0..pts.len()).step_by(8) {
                let p = V3x8::from_lanes(|l| surf.p[c + l]);
                let nm = V3x8::from_lanes(|l| surf.n[c + l]);
                let uv = [Fx8::zero(), Fx8::from_array(std::array::from_fn(|l| surf.skin[c + l][1]))];
                let at = RippleAt { p, n: nm, uv, gap: Fx8::splat(gap), foot: [Fx8::splat(foot); 2], view: [Fx8::zero(), Fx8::one()] };
                let out = r.eval8(&at, Fx8::splat(1.5));
                let (grad, lost) = (out.grad, out.lost());
                for l in 0..8 {
                    let nl = nm.lane(l);
                    let gl = grad.lane(l);
                    let sx = -nl.x / nl.y.max(0.1) + gl.x;
                    let sz = -nl.z / nl.y.max(0.1) + gl.z;
                    sum += (sx * sx + sz * sz + lost.lane(l)) as f64;
                }
            }
            (sum / pts.len() as f64) as f32
        };
        let vals: Vec<f32> = [(2.0, 0.1), (4.0, 0.5), (8.0, 1.0), (16.0, 2.0), (32.0, 5.0), (64.0, 15.0), (128.0, 40.0)]
            .into_iter()
            .map(|(g, f)| measure(g, f))
            .collect();
        let mean = vals.iter().sum::<f32>() / vals.len() as f32;
        for (i, &v) in vals.iter().enumerate() {
            assert!((v / mean - 1.0).abs() < 0.18, "seam jump at step {i}: {v:.5} vs mean {mean:.5} ({vals:?})");
        }
    }

    #[test]
    fn calm_lakes_stay_calm() {
        for (wind, max_rms) in [(0.0f32, 0.008f32), (0.7, 0.045)] {
            let (w, r) = make(wind, 0.6);
            let pts: Vec<V3> = (0..256).map(|i| v3((i % 16) as f32 * 3_017.0, 0.0, (i / 16) as f32 * 3_017.0)).collect();
            let surf = w.at(&pts, &vec![4.0; pts.len()], 1.0, 0.0);
            let mut sum = 0.0f64;
            for c in (0..pts.len()).step_by(8) {
                let p = V3x8::from_lanes(|l| surf.p[c + l]);
                let nm = V3x8::from_lanes(|l| surf.n[c + l]);
                let uv = [Fx8::zero(), Fx8::from_array(std::array::from_fn(|l| surf.skin[c + l][1]))];
                let at = RippleAt { p, n: nm, uv, gap: Fx8::splat(4.0), foot: [Fx8::splat(0.3); 2], view: [Fx8::zero(), Fx8::one()] };
                let out = r.eval8(&at, Fx8::splat(1.0));
                let (grad, lost) = (out.grad, out.lost());
                for l in 0..8 {
                    let nl = nm.lane(l);
                    let gl = grad.lane(l);
                    let sx = -nl.x / nl.y.max(0.1) + gl.x;
                    let sz = -nl.z / nl.y.max(0.1) + gl.z;
                    sum += (sx * sx + sz * sz + lost.lane(l)) as f64;
                }
            }
            let rms = (sum / pts.len() as f64).sqrt() as f32;
            assert!(rms < max_rms, "wind={wind}: rms={rms:.4} exceeds {max_rms}");
        }
    }

    #[test]
    fn windward_faces_are_steeper_than_sheltered_troughs() {
        let (_, r) = make(4.0, 5.0);
        let pts = V3x8::from_lanes(|l| v3(l as f32 * 3.7, 0.0, l as f32 * 2.9));
        let uv = [Fx8::zero(), Fx8::one()];
        let gw = r.eval8(
            &RippleAt {
                p: V3x8::new(pts.x, Fx8::splat(10.0), pts.z),
                n: V3x8::splat(v3(-0.25, 0.968, 0.0)),
                uv,
                gap: Fx8::splat(6.0),
                foot: [Fx8::splat(0.2); 2],
                view: [Fx8::zero(), Fx8::one()],
            },
            Fx8::splat(1.0),
        ).grad;
        let gl = r.eval8(
            &RippleAt {
                p: V3x8::new(pts.x, Fx8::splat(-10.0), pts.z),
                n: V3x8::splat(v3(0.25, 0.968, 0.0)),
                uv,
                gap: Fx8::splat(6.0),
                foot: [Fx8::splat(0.2); 2],
                view: [Fx8::zero(), Fx8::one()],
            },
            Fx8::splat(1.0),
        ).grad;
        let mag = |g: V3x8| (0..8).map(|l| g.lane(l).len2()).sum::<f32>();
        assert!(mag(gw) > 1.8 * mag(gl), "windward {} vs lee {}", mag(gw), mag(gl));
    }

    #[test]
    fn analytic_curvature_matches_finite_difference_on_resolved_ripples() {
        let (_, r) = make(4.0, 5.0);
        let base = V3x8::from_lanes(|l| v3(l as f32 * 13.7 + 5.0, 0.0, l as f32 * 9.3 + 2.0));
        let eval = |p: V3x8| {
            r.eval8(
                &RippleAt {
                    p,
                    n: V3x8::splat(V3::Y),
                    uv: [Fx8::zero(), Fx8::one()],
                    gap: Fx8::splat(8.0),
                    foot: [Fx8::splat(0.01); 2],
                    view: [Fx8::zero(), Fx8::one()],
                },
                Fx8::splat(1.0),
            )
        };
        let eps = 0.005f32;
        let mid = eval(base);
        let dxp = eval(V3x8::new(base.x + eps, base.y, base.z)).grad;
        let dxm = eval(V3x8::new(base.x - eps, base.y, base.z)).grad;
        let dzp = eval(V3x8::new(base.x, base.y, base.z + eps)).grad;
        let dzm = eval(V3x8::new(base.x, base.y, base.z - eps)).grad;
        let (mut err, mut ref_n) = (0.0f64, 0.0f64);
        for l in 0..8 {
            let fdx = (dxp.lane(l) - dxm.lane(l)) / (2.0 * eps);
            let fdz = (dzp.lane(l) - dzm.lane(l)) / (2.0 * eps);
            let (hxx, hxz, hzz) = (mid.curv[0].lane(l), mid.curv[1].lane(l), mid.curv[2].lane(l));
            err += ((hxx - fdx.x).powi(2) + (hxz - fdx.z).powi(2) + (hxz - fdz.x).powi(2) + (hzz - fdz.z).powi(2)) as f64;
            ref_n += (fdx.x.powi(2) + fdx.z.powi(2) + fdz.x.powi(2) + fdz.z.powi(2)) as f64;
        }
        let rel = (err / ref_n.max(1e-12)).sqrt();
        assert!(rel < 0.08, "analytic curvature relative error {rel:.4} exceeds 8%");
    }
}
