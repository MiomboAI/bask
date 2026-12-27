//! Light on its second way through the air and every one after: what molecules,
//! haze and the ground send on of light that has been scattered before.
//!
//! It is solved for a column of the atmosphere as if the sun stood equally high
//! everywhere. At each of a number of heights the light is known along sixteen
//! directions and split into harmonics around the vertical; scattering only
//! weakens every harmonic by a factor of its own, so any phase function can be
//! used, however much haze there is. Light goes from height to height and is
//! scattered again until nothing changes any more.
//!
//! Along a line of sight the sun does not stand equally high, for the earth is
//! round. So several columns are solved, for the heights it has on the way.

use super::matter::{moment_aerosol, moment_molecules, Light, Medium, Sunlight, GROUND, TOP};
use em_base::{par, Fx8};
use std::f32::consts::{FRAC_PI_2, PI};

/// Harmonics in each direction. Those of haze beyond them are light that goes on
/// nearly straight.
const MODES: usize = 16;
/// Directions upwards, and as many downwards: Gauss's points between horizon and
/// zenith, and their weights.
const HALF: usize = 8;
const MU: [f32; HALF] = [0.019_855_07, 0.101_666_76, 0.237_233_8, 0.408_282_68, 0.591_717_3, 0.762_766_2, 0.898_333_25, 0.980_144_94];
const WEIGHT: [f32; HALF] = [0.050_614_27, 0.111_190_52, 0.156_853_32, 0.181_341_9, 0.181_341_9, 0.156_853_32, 0.111_190_52, 0.050_614_27];
const WAYS: usize = 2 * HALF;

/// Heights, closer the lower.
const LEVELS: usize = 33;
/// Directions in which the solved light is kept: elevations from the nadir to
/// the zenith, azimuths from the sun to the anti-sun.
const EL: usize = 25;
const AZ: usize = 13;
/// Columns, and how much higher and lower than for the eye the sun stands in the
/// outermost of them, radians.
const COLUMNS: usize = 9;
const APART: f32 = 0.14;

/// Rounds of scattering at most, and the change at which it is enough.
const ROUNDS: usize = 60;
const STILL: f32 = 5e-4;

/// Share of the light scattered by aerosol that the harmonics cannot tell from
/// light that goes on straight.
pub fn straight() -> f32 {
    moment_aerosol(MODES)
}

fn height(k: usize) -> f32 {
    (TOP - GROUND) as f32 * (k as f32 / (LEVELS - 1) as f32).powi(3)
}

/// The harmonics of order `m`, from the `m`-th up, at the cosine `mu` of the
/// zenith angle: associated Legendre functions, the squares of which sum to 1.
fn harmonics(m: usize, mu: f32) -> [f32; MODES] {
    let mut out = [0.0; MODES];
    let sin = (1.0 - mu * mu).max(0.0).sqrt();
    out[m] = (1..=m).fold(0.5f32.sqrt(), |p, i| p * sin * ((2 * i + 1) as f32 / (2 * i) as f32).sqrt());
    if m + 1 < MODES {
        out[m + 1] = ((2 * m + 3) as f32).sqrt() * mu * out[m];
    }
    for l in m + 2..MODES {
        let (l2, m2) = ((l * l) as f32, (m * m) as f32);
        let b = (l - 1) as f32 * (l - 1) as f32;
        out[l] = ((4.0 * l2 - 1.0) / (l2 - m2)).sqrt() * (mu * out[l - 1] - ((b - m2) / (4.0 * b - 1.0)).sqrt() * out[l - 2]);
    }
    out
}

/// What light does between two heights along one direction: how much gets
/// through, and how much comes to the end from what the near and the far end
/// send out, if that changes evenly in between.
#[derive(Copy, Clone)]
struct Leg {
    through: Light,
    near: Light,
    far: Light,
}

impl Leg {
    fn new(depth: Light) -> Leg {
        let through = (depth * -1.0).exp();
        let thin = depth.lt(Fx8::splat(0.02));
        // The mean of what is left on the way.
        let mean = thin.select(Fx8::one() - depth * 0.5 + depth * depth * (1.0 / 6.0), through.inv() / depth.max(Fx8::splat(1e-6)));
        let near = thin.select(depth * 0.5 - depth * depth * (1.0 / 6.0), mean.inv());
        Leg { through, near, far: (mean - through).max(Fx8::zero()) }
    }
}

/// The parts of a column that are the same wherever the sun stands.
struct Shaft {
    /// `legs[k][i]` lies between the heights `k` and `k + 1`.
    legs: Vec<[Leg; HALF]>,
    /// How much of a harmonic is scattered on at a height, against what is lost
    /// there.
    kept: Vec<[Light; MODES]>,
    ground: Light,
}

impl Shaft {
    fn new(air: &Medium) -> Shaft {
        let matter = (0..LEVELS).map(|k| air.at(height(k)));
        let legs = (1..LEVELS).map(|k| air.between(height(k - 1), height(k))).map(|d| MU.map(|mu| Leg::new(d * (1.0 / mu)))).collect();
        let kept = matter
            .map(|m| std::array::from_fn(|l| (m.molecules * moment_molecules(l) + m.aerosol * (moment_aerosol(l) - straight())) / m.lost))
            .collect();
        Shaft { legs, kept, ground: air.ground }
    }

    /// All rounds of scattering of the harmonics of order `m` with the sun at the
    /// cosine `mu`: how much of each harmonic there is at every height in the end,
    /// and what the ground sends up.
    fn solve(&self, sunlight: &[Light], mu: f32, m: usize) -> (Vec<[Light; MODES]>, Light) {
        let along: [[f32; MODES]; WAYS] = std::array::from_fn(|j| harmonics(m, if j < HALF { MU[j] } else { -MU[j - HALF] }));
        let sun = harmonics(m, mu).map(|y| y * if m == 0 { 0.5 / PI } else { 1.0 / PI });
        let mut there = vec![[Fx8::zero(); MODES]; LEVELS];
        let mut up = Fx8::zero();
        for _ in 0..ROUNDS {
            let sent: Vec<[Light; WAYS]> = (0..LEVELS)
                .map(|k| {
                    let all: [Light; MODES] = std::array::from_fn(|l| (there[k][l] + sunlight[k] * sun[l]) * self.kept[k][l]);
                    along.map(|y| (m..MODES).fold(Fx8::zero(), |s, l| all[l].mul_add(Fx8::splat(y[l]), s)))
                })
                .collect();
            let mut seen = vec![[Fx8::zero(); WAYS]; LEVELS];
            for i in 0..HALF {
                // Looking up, from the top down.
                for k in (0..LEVELS - 1).rev() {
                    let g = &self.legs[k][i];
                    seen[k][i] = seen[k + 1][i] * g.through + sent[k][i] * g.near + sent[k + 1][i] * g.far;
                }
            }
            if m == 0 {
                let falls = (0..HALF).fold(Fx8::zero(), |s, i| s + seen[0][i] * (2.0 * PI * WEIGHT[i] * MU[i]));
                up = self.ground * (falls + sunlight[0] * mu.max(0.0)) * (1.0 / PI);
            }
            for i in 0..HALF {
                let j = HALF + i;
                seen[0][j] = up;
                for k in 1..LEVELS {
                    let g = &self.legs[k - 1][i];
                    seen[k][j] = seen[k - 1][j] * g.through + sent[k][j] * g.near + sent[k - 1][j] * g.far;
                }
            }
            let mut still = true;
            for (there, seen) in there.iter_mut().zip(&seen) {
                for l in m..MODES {
                    let now = (0..WAYS).fold(Fx8::zero(), |s, j| seen[j].mul_add(Fx8::splat(WEIGHT[j % HALF] * along[j][l]), s));
                    if l == m {
                        still &= ((now - there[l]).abs().le(now.abs() * STILL + 1e-12)).all();
                    }
                    there[l] = now;
                }
            }
            if still {
                break;
            }
        }
        (there, up)
    }
}

/// The light scattered again under one height of the sun.
struct Column {
    /// Against what is lost at the place, for a height, an elevation and an
    /// azimuth.
    again: Vec<Light>,
    /// What the ground sends up.
    ground: Light,
}

impl Column {
    fn new(shaft: &Shaft, sun: &Sunlight, mu: f32) -> Column {
        let sunlight: Vec<Light> = (0..LEVELS).map(|k| sun.at(height(k), mu)).collect();
        let mut again = vec![Fx8::zero(); LEVELS * EL * AZ];
        let mut ground = Fx8::zero();
        for m in 0..MODES {
            let (there, up) = shaft.solve(&sunlight, mu, m);
            ground += up;
            for e in 0..EL {
                let y = harmonics(m, (PI * e as f32 / (EL - 1) as f32 - FRAC_PI_2).sin());
                for (k, there) in there.iter().enumerate() {
                    let sent = (m..MODES).fold(Fx8::zero(), |s, l| s + there[l] * shaft.kept[k][l] * y[l]);
                    for a in 0..AZ {
                        again[(k * EL + e) * AZ + a] += sent * (m as f32 * PI * a as f32 / (AZ - 1) as f32).cos();
                    }
                }
            }
        }
        Column { again, ground }
    }

    /// The four directions around a place on the table.
    fn at(&self, k: usize, e: f32, a: f32) -> Light {
        let (i, j) = ((e as usize).min(EL - 2), (a as usize).min(AZ - 2));
        let (fe, fa) = (Fx8::splat(e - i as f32), Fx8::splat(a - j as f32));
        let g = |i: usize, j: usize| self.again[(k * EL + i) * AZ + j];
        fe.mix(fa.mix(g(i, j), g(i, j + 1)), fa.mix(g(i + 1, j), g(i + 1, j + 1)))
    }
}

/// Everything scattered again that a line of sight may meet.
pub struct Columns {
    /// Elevation of the sun for the eye.
    sun: f32,
    each: Vec<Column>,
}

impl Columns {
    pub fn new(air: &Medium, sunlight: &Sunlight, sun: f32) -> Columns {
        let shaft = Shaft::new(air);
        let each = par::map(COLUMNS, |i| {
            let x = i as f32 / (COLUMNS - 1) as f32 * 2.0 - 1.0;
            Column::new(&shaft, sunlight, (sun + APART * x * x.abs()).sin())
        });
        Columns { sun, each }
    }

    /// The two columns between which the sun stands at the cosine `mu`.
    fn between(&self, mu: f32) -> [(&Column, f32); 2] {
        let off = ((mu.clamp(-1.0, 1.0).asin() - self.sun) / APART).clamp(-1.0, 1.0);
        let x = (off.abs().sqrt().copysign(off) + 1.0) * 0.5 * (COLUMNS - 1) as f32;
        let i = (x as usize).min(COLUMNS - 2);
        [(&self.each[i], 1.0 - (x - i as f32)), (&self.each[i + 1], x - i as f32)]
    }

    /// What is sent on towards the eye at the height `alt`, against what is lost
    /// there, seen at the cosine `mu` to the zenith and `az` from the sun, which
    /// stands at `sun`.
    pub fn again(&self, alt: f32, mu: f32, az: f32, sun: f32) -> Light {
        let z = (alt / (TOP - GROUND) as f32).clamp(0.0, 1.0).cbrt() * (LEVELS - 1) as f32;
        let k = (z as usize).min(LEVELS - 2);
        let e = (mu.clamp(-1.0, 1.0).asin() / PI + 0.5) * (EL - 1) as f32;
        let a = az / PI * (AZ - 1) as f32;
        let f = z - k as f32;
        self.between(sun).iter().fold(Fx8::zero(), |s, &(c, w)| s + (c.at(k, e, a) * (1.0 - f) + c.at(k + 1, e, a) * f) * w)
    }

    /// Light from the ground where the sun stands at the cosine `sun`.
    pub fn ground(&self, sun: f32) -> Light {
        self.between(sun).iter().fold(Fx8::zero(), |s, &(c, w)| s + c.ground * w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harmonics_stand_apart() {
        for m in [0, 1, 5] {
            for (a, b) in [(m, m), (m + 1, m + 1), (m, m + 2), (m + 3, m + 1)] {
                let sum: f32 = (0..HALF)
                    .flat_map(|i| [(MU[i], WEIGHT[i]), (-MU[i], WEIGHT[i])])
                    .map(|(mu, w)| w * harmonics(m, mu)[a] * harmonics(m, mu)[b])
                    .sum();
                assert!((sum - (a == b) as u32 as f32).abs() < 1e-3, "{m} {a} {b}: {sum}");
            }
        }
    }
}
