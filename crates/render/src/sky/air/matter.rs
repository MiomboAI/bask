//! What clear air consists of: molecules, aerosol and ozone, how much of each
//! there is at which height, which way they throw light, and what all of them
//! leave of the sun's.
//!
//! Air is not grey, and its colours are not those of three lamps: a low sun
//! turns orange because blue goes first, then green, and at last all but the
//! far end of red. So light is followed at eight wavelengths, and becomes a
//! colour only where it leaves the air.

use em_base::{par, v3, Fx8, V3};
use std::f32::consts::PI;

/// Kilometres. Positions are doubles: a metre of eye height matters against
/// the radius of the earth.
pub const GROUND: f64 = 6360.0;
pub const TOP: f64 = 6460.0;

/// A quantity at 425, 460, 500, 540, 575, 605, 640 and 690 nm.
pub type Light = Fx8;

/// Sunlight above the air seen through the eye's response, as linear Rec.709:
/// lux in each channel for a value of 1 at each wavelength. Fitted so that
/// sunlight after up to forty masses of air and haze keeps the colour that
/// steps of one nanometre give it, within .2 percent.
const SEEN: [[f32; 8]; 3] = [
    [7895.1, -2768.0, -33865.1, -21941.5, 48509.5, 88545.1, 54588.7, 3759.8],
    [-7128.1, -2495.6, 36371.8, 67650.3, 37992.8, 2980.2, -5534.1, -340.6],
    [46335.7, 77797.7, 19449.5, -7273.3, -7010.4, -2302.1, -110.7, -51.3],
];

/// Reflectances that look red, green and blue, and white together.
const PAINTS: [[f32; 8]; 3] = [
    [0.0363, 0.0363, -0.0476, -0.1315, 0.3527, 0.8369, 0.8369, 0.8369],
    [0.0143, 0.0143, 0.6161, 1.2180, 0.6615, 0.1050, 0.1050, 0.1050],
    [0.9494, 0.9494, 0.4315, -0.0865, -0.0142, 0.0581, 0.0581, 0.0581],
];

/// Optical depth of the whole atmosphere, straight up: molecules after Bodhaine
/// (1999), 300 Dobson units of ozone, which take most of the yellow, and the
/// aerosol of a clear day, falling with wavelength to the power 1.3.
const MOLECULES: [f32; 8] = [0.28004, 0.20195, 0.14335, 0.10462, 0.08097, 0.06583, 0.05238, 0.03861];
const OZONE: [f32; 8] = [0.00056, 0.00296, 0.01193, 0.02492, 0.03656, 0.03758, 0.02146, 0.0076];
const AEROSOL: [f32; 8] = [0.13982, 0.12615, 0.11319, 0.10241, 0.09439, 0.08835, 0.08212, 0.07447];

/// Heights over which molecules and aerosol thin out to 1/e, and the middle and
/// the half width of the layer of ozone.
const HIGH: f32 = 8.0;
const LOW: f32 = 1.2;
const LAYER: [f32; 2] = [25.0, 15.0];

/// Part of what aerosol takes from the light that it scatters.
const WHITE: f32 = 0.93;
/// Cornette-Shanks lobes: the bulk of the aerosol, and the few large grains that
/// make the glow close to the sun. Fitted to Mie's theory for what photometers
/// find over most land: volumes spread around radii of .16 and 2.7 micrometres,
/// the small ones with two thirds of the optical depth. Within 5 percent of it up
/// to two degrees from the sun, and 20 almost everywhere else.
const LOBES: [(f32, f32); 2] = [(0.868, 0.589), (0.132, 0.960)];

pub fn phase_molecules(c: f32) -> f32 {
    3.0 / (16.0 * PI) * (1.0 + c * c)
}

pub fn phase_aerosol(c: f32) -> f32 {
    let lobe = |(share, g): (f32, f32)| {
        let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
        share * k * (1.0 + c * c) / (1.0 + g * g - 2.0 * g * c).powf(1.5)
    };
    LOBES.map(lobe).iter().sum()
}

/// Mean of the Legendre polynomial of order `l` over the light that molecules
/// scatter.
pub fn moment_molecules(l: usize) -> f32 {
    [1.0, 0.0, 0.1].get(l).copied().unwrap_or(0.0)
}

/// The same for aerosol. A lobe is one of Henyey and Greenstein, whose moments
/// are the powers of `g`, times 1 + c².
pub fn moment_aerosol(l: usize) -> f32 {
    let x = l as f32;
    let up = (x + 1.0) * (x + 2.0) / ((2.0 * x + 1.0) * (2.0 * x + 3.0));
    let down = x * (x - 1.0) / ((2.0 * x + 1.0) * (2.0 * x - 1.0));
    let lobe = |(share, g): (f32, f32)| {
        let far = if l >= 2 { down * g.powi(l as i32 - 2) } else { 0.0 };
        share * 1.5 / (2.0 + g * g) * (g.powi(l as i32) * (2.0 - up - down) + up * g.powi(l as i32 + 2) + far)
    };
    LOBES.map(lobe).iter().sum()
}

/// The colour of light, lux or nits.
pub fn colour(light: Light) -> V3 {
    let [r, g, b] = SEEN.map(|s| (light * Fx8::from_array(s)).sum().max(0.0));
    v3(r, g, b)
}

/// The share that is left of each channel of white light.
pub fn share(left: Light) -> V3 {
    colour(left) / colour(Fx8::one())
}

/// What is around a place, per kilometre: scattering by molecules, by aerosol,
/// and what is lost altogether.
pub struct Matter {
    pub molecules: Light,
    pub aerosol: Light,
    pub lost: Light,
}

/// The air of one day.
pub struct Medium {
    molecules: Light,
    ozone: Light,
    aerosol: Light,
    /// Part of the light scattered by aerosol that goes on so nearly straight
    /// that it counts as not lost.
    straight: f32,
    /// Reflectance of the land.
    pub ground: Light,
}

impl Medium {
    /// `haze` is the load of aerosol against a clear day.
    pub fn new(haze: f32, ground: V3, straight: f32) -> Medium {
        let [r, g, b] = PAINTS.map(Fx8::from_array);
        Medium {
            molecules: Fx8::from_array(MOLECULES) * (1.0 / HIGH),
            ozone: Fx8::from_array(OZONE) * (1.0 / LAYER[1]),
            aerosol: Fx8::from_array(AEROSOL) * (haze.max(0.0) / LOW),
            straight,
            ground: (r * ground.x + g * ground.y + b * ground.z).saturate(),
        }
    }

    pub fn at(&self, alt: f32) -> Matter {
        let molecules = self.molecules * (-alt / HIGH).exp();
        let aerosol = self.aerosol * (-alt / LOW).exp();
        let ozone = self.ozone * (1.0 - (alt - LAYER[0]).abs() / LAYER[1]).max(0.0);
        Matter { molecules, aerosol: aerosol * WHITE, lost: molecules + ozone + aerosol * (1.0 - WHITE * self.straight) }
    }

    /// Optical depth between two heights, straight up.
    pub fn between(&self, low: f32, high: f32) -> Light {
        let thinning = |h: f32| h * ((-low / h).exp() - (-high / h).exp());
        let below = |alt: f32| {
            let x = ((alt - LAYER[0]) / LAYER[1]).clamp(-1.0, 1.0);
            LAYER[1] * (x - 0.5 * x * x.abs())
        };
        self.molecules * thinning(HIGH) + self.aerosol * ((1.0 - WHITE * self.straight) * thinning(LOW)) + self.ozone * (below(high) - below(low))
    }

    /// What is left of the sun's light at the height `alt` with the sun at the
    /// cosine `mu` of the zenith angle.
    pub fn sunlight(&self, alt: f32, mu: f32) -> Light {
        let depth = self.way(GROUND + alt as f64, mu as f64);
        (depth * -1.0).exp() * risen(alt, mu)
    }

    /// Optical depth of the way from outside to a place `r` from the middle of the
    /// earth, coming from the zenith angle with the cosine `mu`; from below the
    /// horizon as much as from the horizon.
    fn way(&self, r: f64, mu: f64) -> Light {
        // Outwards both ways from where the ray comes closest to the ground:
        // there the air is densest.
        let mu = mu.max(horizon(r) + 1e-9);
        let (deep, end) = ((-r * mu).max(0.0), exit(r, mu).0);
        let n = 40;
        let part = |long: f64| {
            let at = |i: usize| (i as f64 / n as f64).powi(2) * long.abs();
            (0..n).fold(Fx8::zero(), |s, i| {
                let t = deep + 0.5 * (at(i) + at(i + 1)) * long.signum();
                s + self.at(altitude(r, mu, t).max(0.0)).lost * (at(i + 1) - at(i)) as f32
            })
        };
        if deep > 0.0 {
            part(end - deep) + part(-deep)
        } else {
            part(end)
        }
    }
}

/// Cosine of the zenith angle at which the ground ends, seen from `r` or from the
/// height `alt`.
fn horizon(r: f64) -> f64 {
    -(1.0 - (GROUND / r).powi(2)).max(0.0).sqrt()
}
fn dip(alt: f32) -> f32 {
    horizon(GROUND + alt.max(0.0) as f64) as f32
}

/// Distance along a ray to the ground or, failing that, to the end of the air.
pub fn exit(r: f64, mu: f64) -> (f64, bool) {
    let b = r * mu;
    let g = b * b - r * r + GROUND * GROUND;
    if mu < 0.0 && g > 0.0 {
        return ((-b - g.sqrt()).max(0.0), true);
    }
    (-b + (b * b - r * r + TOP * TOP).max(0.0).sqrt(), false)
}

pub fn altitude(r: f64, mu: f64, t: f64) -> f32 {
    ((r * r + t * t + 2.0 * r * mu * t).sqrt() - GROUND) as f32
}

/// How much of the sun's light arrives where: optical depths over the height and
/// the cosine of the sun's zenith angle, closest where the air is densest and
/// where the sun touches the horizon.
pub struct Sunlight {
    depth: Vec<Light>,
}

const HEIGHTS: usize = 64;
const ANGLES: usize = 96;
/// Half the width of the sun, radians.
const DISC: f32 = 0.00465;

impl Sunlight {
    pub fn new(air: &Medium) -> Sunlight {
        let depth = par::map(HEIGHTS * ANGLES, |i| {
            let (a, t) = ((i / ANGLES) as f64 / (HEIGHTS - 1) as f64, (i % ANGLES) as f64 / (ANGLES - 1) as f64);
            let r = GROUND + a * a * (TOP - GROUND - 0.01);
            let low = horizon(r);
            air.way(r, low + (1.0 - low) * t * t)
        });
        Sunlight { depth }
    }

    pub fn at(&self, alt: f32, mu: f32) -> Light {
        let risen = risen(alt, mu);
        if risen <= 0.0 {
            return Fx8::zero();
        }
        let low = dip(alt);
        let a = (alt / (TOP - GROUND) as f32).clamp(0.0, 1.0).sqrt() * (HEIGHTS - 1) as f32;
        let m = ((mu - low) / (1.0 - low)).clamp(0.0, 1.0).sqrt() * (ANGLES - 1) as f32;
        let (i, j) = ((a as usize).min(HEIGHTS - 2), (m as usize).min(ANGLES - 2));
        let (fa, fm) = (Fx8::splat(a - i as f32), Fx8::splat(m - j as f32));
        let g = |i: usize, j: usize| self.depth[i * ANGLES + j];
        let depth = fa.mix(fm.mix(g(i, j), g(i, j + 1)), fm.mix(g(i + 1, j), g(i + 1, j + 1)));
        (depth * -1.0).exp() * risen
    }
}

/// The part of the sun's disc that stands above the horizon.
fn risen(alt: f32, mu: f32) -> f32 {
    let x = ((mu - dip(alt)) / DISC).clamp(-1.0, 1.0);
    0.5 + 0.25 * x * (3.0 - x * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_those_of_the_lobes() {
        let n = 20_000;
        for l in [0, 1, 2, 5, 16] {
            let mean: f64 = (0..n)
                .map(|k| {
                    let a = (k as f64 + 0.5) / n as f64 * std::f64::consts::PI;
                    let (mut p, mut before) = (1.0, 0.0);
                    for i in 0..l {
                        (p, before) = (((2 * i + 1) as f64 * a.cos() * p - i as f64 * before) / (i + 1) as f64, p);
                    }
                    p * phase_aerosol(a.cos() as f32) as f64 * a.sin() * 2.0 * std::f64::consts::PI.powi(2) / n as f64
                })
                .sum();
            assert!((mean - moment_aerosol(l) as f64).abs() < 1e-3, "{l}: {mean} {}", moment_aerosol(l));
        }
    }

    #[test]
    fn paint_keeps_its_colour() {
        for c in [V3::splat(0.18), v3(0.05, 0.09, 0.03), v3(0.3, 0.2, 0.1)] {
            let seen = share(Medium::new(1.0, c, 0.0).ground);
            assert!((seen - c).len() < 2e-3, "{seen:?} {c:?}");
        }
    }
}
