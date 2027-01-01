//! What clear air consists of: molecules, aerosol and ozone, how much of each
//! there is at which height, which way they throw light, and what all of them
//! leave of the sun's.
//!
//! Air is not grey, and its colours are not those of three lamps: a low sun
//! turns orange because blue goes first, then green, and at last all but the
//! far end of red. So light is followed at eight wavelengths, and becomes a
//! colour only where it leaves the air.

use super::ring::{cell, Place};
use em_base::simd::columns8;
use em_base::{par, v3, Fx8, V3x8, LANES, V3};
use std::f32::consts::{FRAC_PI_2, PI};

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

/// Steps on a way through the air.
const PARTS: usize = 40;
const ROUGH_PARTS: usize = 16;

/// Part of what aerosol takes from the light that it scatters.
const WHITE: f32 = 0.93;
/// Cornette-Shanks lobes: the bulk of the aerosol, and the few large grains that
/// make the glow close to the sun. Fitted to Mie's theory for what photometers
/// find over most land: volumes spread around radii of .16 and 2.7 micrometres,
/// the small ones with two thirds of the optical depth. Within 5 percent of it up
/// to two degrees from the sun, and 20 almost everywhere else.
const LOBES: [(f32, f32); 2] = [(0.868, 0.589), (0.132, 0.960)];

/// Which way light goes on, at the cosine `c` to the way it came: the share of each
/// unit of solid angle.
pub fn phase_molecules(c: Fx8) -> Fx8 {
    c.mul_add(c, Fx8::one()) * (3.0 / (16.0 * PI))
}

#[inline(always)]
pub fn phase_molecules1(c: f32) -> f32 {
    (c * c + 1.0) * (3.0 / (16.0 * PI))
}

pub fn phase_aerosol(c: Fx8) -> Fx8 {
    let lobe = |(share, g): (f32, f32)| {
        let k = share * 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
        let far = c.mul_add(Fx8::splat(-2.0 * g), Fx8::splat(1.0 + g * g));
        Fx8::splat(k) / (far * far.sqrt())
    };
    let [bulk, large] = LOBES.map(lobe);
    (bulk + large) * c.mul_add(c, Fx8::one())
}

#[inline(always)]
pub fn phase_aerosol1(c: f32) -> f32 {
    let lobe = |(share, g): (f32, f32)| {
        let k = share * 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
        let far = 1.0 + g * g - 2.0 * g * c;
        k / (far * far.sqrt())
    };
    (lobe(LOBES[0]) + lobe(LOBES[1])) * (c * c + 1.0)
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
        let far = if l >= 2 { down * em_base::power(g, l as i32 - 2) } else { 0.0 };
        share * 1.5 / (2.0 + g * g) * (em_base::power(g, l as i32) * (2.0 - up - down) + up * em_base::power(g, l as i32 + 2) + far)
    };
    LOBES.map(lobe).iter().sum()
}

/// Unclamped linear Rec.709 colour of spectral `light`; linear in `light`, so
/// spectral terms may be combined before clamping to non-negative RGB.
pub fn raw_colour(light: Light) -> V3 {
    let [r, g, b] = SEEN.map(|s| (light * Fx8::from_array(s)).sum());
    v3(r, g, b)
}

/// The colour of light, lux or nits.
pub fn colour(light: Light) -> V3 {
    raw_colour(light).max(V3::ZERO)
}

/// The same for eight.
pub fn colours(light: &[Light; LANES]) -> V3x8 {
    let by = columns8(light.map(Fx8::to_array).each_ref());
    let [r, g, b] = SEEN.map(|s| by.iter().zip(s).fold(Fx8::zero(), |sum, (l, s)| l.mul_add(Fx8::splat(s), sum)).max(Fx8::zero()));
    V3x8::new(r, g, b)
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
        let [molecules, ozone, aerosol] = thinned(Fx8::splat(alt));
        let (molecules, ozone, aerosol) = (self.molecules * molecules, self.ozone * ozone, self.aerosol * aerosol);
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
        (depth * -1.0).exp() * risen(Fx8::splat(mu - dip(alt)))
    }

    /// Share of light left along a single ray at height `alt` from elevation
    /// sine `mu`, zero below the horizon.
    pub fn transmitted(&self, alt: f32, mu: f32) -> Light {
        if mu <= dip(alt) {
            return Fx8::zero();
        }
        (self.way(GROUND + alt as f64, mu as f64) * -1.0).exp()
    }

    /// Optical depth of the way from outside to a place `r` from the middle of the
    /// earth, coming from the zenith angle with the cosine `mu`; from below the
    /// horizon as much as from the horizon.
    fn way(&self, r: f64, mu: f64) -> Light {
        self.way_in(r, mu, PARTS)
    }

    fn way_in(&self, r: f64, mu: f64, parts: usize) -> Light {
        let mu = mu.max(horizon(r) + 1e-9);
        let (high, end) = ((r - GROUND) * (r + GROUND), exit(r, mu).0);
        if mu >= 0.0 {
            return self.stretch(high, 2.0 * r * mu, end, parts);
        }
        // Outwards both ways from where the ray comes closest to the ground:
        // there the air is densest.
        let deep = -r * mu;
        let low = high - deep * deep;
        self.stretch(low, 0.0, end - deep, parts) + self.stretch(low, 0.0, deep, parts)
    }

    /// Optical depth of `long` km of a way that begins where the square of the
    /// distance from the middle of the earth is by `high` more than on the ground,
    /// and grows by `slope` per kilometre at first. Heights that are worked out from
    /// that need no doubles: nothing large is taken from something else as large.
    fn stretch(&self, high: f64, slope: f64, long: f64, parts: usize) -> Light {
        let (high, slope, long) = (high.max(0.0) as f32, slope as f32, long as f32 / (parts * parts) as f32);
        let mut met = [Fx8::zero(); 3];
        for first in (0..parts).step_by(LANES) {
            // Finer steps where it begins: each ends at the square of its number.
            let i = Fx8::from_array(std::array::from_fn(|l| (first + l) as f32));
            let (t, wide) = ((i * (i + 1.0) + 0.5) * long, (i * 2.0 + 1.0) * long);
            let more = t * (t + slope) + high;
            let alt = more / ((more + (GROUND * GROUND) as f32).sqrt() + GROUND as f32);
            for (met, much) in met.iter_mut().zip(thinned(alt)) {
                *met += much * wide;
            }
        }
        let [molecules, ozone, aerosol] = met.map(Fx8::sum);
        self.molecules * molecules + self.ozone * ozone + self.aerosol * (aerosol * (1.0 - WHITE * self.straight))
    }
}

/// How much of the molecules, the ozone and the aerosol there is at a height,
/// against the places where they are densest.
fn thinned(alt: Fx8) -> [Fx8; 3] {
    let layer = Fx8::one() - (alt - LAYER[0]).abs() * (1.0 / LAYER[1]);
    [(alt * (-1.0 / HIGH)).exp(), layer.max(Fx8::zero()), (alt * (-1.0 / LOW)).exp()]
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

/// How much of the sun's light arrives where: optical depths over the height and
/// the cosine of the sun's zenith angle, closest where the air is densest and
/// where the sun touches the horizon.
pub struct Sunlight {
    depth: Vec<Light>,
    heights: usize,
    angles: usize,
}

const HEIGHTS: usize = 64;
const ANGLES: usize = 96;
const ROUGH_HEIGHTS: usize = 32;
const ROUGH_ANGLES: usize = 48;
/// Half the width of the sun, radians.
const DISC: f32 = 0.00465;

/// How much higher or lower than for the eye the sun may stand along a line of sight,
/// radians: as far as the earth curves to where one that rises by nothing leaves the
/// air, and a little more, for the sun is no point and the table no finer than it is.
const AWAY: f32 = 0.19;

impl Sunlight {
    /// `sun` is its elevation for the eye. Angles at which it never stands stay empty.
    pub fn new(air: &Medium, sun: f32) -> Sunlight {
        Sunlight::build(air, sun, HEIGHTS, ANGLES, PARTS, true)
    }

    /// A smaller table with fewer integration steps, built on one thread for a sketch.
    /// Near or below the horizon the full angular spacing is kept so twilight stays true.
    pub fn rough(air: &Medium, sun: f32) -> Sunlight {
        let angles = if sun < 0.2 { ANGLES } else { ROUGH_ANGLES };
        Sunlight::build(air, sun, ROUGH_HEIGHTS, angles, ROUGH_PARTS, false)
    }

    fn build(air: &Medium, sun: f32, heights: usize, angles: usize, parts: usize, parallel: bool) -> Sunlight {
        let [least, most] = [sun - AWAY, sun + AWAY].map(|el| el.clamp(-FRAC_PI_2, FRAC_PI_2).sin() as f64);
        let mut depth = vec![Fx8::splat(f32::NAN); heights * angles];
        let fill = |i: usize, row: &mut [Light]| {
            let a = i as f64 / (heights - 1) as f64;
            let r = GROUND + a * a * (TOP - GROUND - 0.01);
            let low = horizon(r);
            let mu = |j: usize| low + (1.0 - low) * (j as f64 / (angles - 1) as f64).powi(2);
            let asked = |j: usize| mu(j + 1) >= least && mu(j.saturating_sub(1)) <= most;
            row.iter_mut().enumerate().filter(|(j, _)| asked(*j)).for_each(|(j, depth)| *depth = air.way_in(r, mu(j), parts));
        };
        if parallel {
            par::chunks_mut(&mut depth, angles, fill);
        } else {
            depth.chunks_mut(angles).enumerate().for_each(|(i, row)| fill(i, row));
        }
        Sunlight { depth, heights, angles }
    }

    /// What is left of it at the height `alt` with the sun at the cosine `mu` of the
    /// zenith angle.
    pub fn at(&self, alt: f32, mu: f32) -> Light {
        let low = dip(alt);
        let above = Fx8::splat(mu - low);
        let risen = risen(above);
        if risen.lane(0) <= 0.0 {
            return Fx8::zero();
        }
        let (depth, (j, f)) = (self.over(alt), angle(above, low, self.angles));
        (f.mix(depth(j[0]), depth(j[0] + 1)) * -1.0).exp() * risen
    }

    /// The same for every azimuth of a ring.
    #[inline(always)]
    pub fn around(&self, at: &Place, mut to: impl FnMut(usize, Light)) {
        let (low, depth) = (dip(at.alt), self.over(at.alt));
        // The sun sinks on the way around, from one angle of the table to the next.
        let (mut here, mut fall) = (u32::MAX, Fall::new(Fx8::zero(), Fx8::zero()));
        for (k, sun) in at.sun.iter().enumerate() {
            let above = *sun - low;
            let (risen, (j, f)) = (risen(above).to_array(), angle(above, low, self.angles));
            let f = (f * 2.0 - 1.0).to_array();
            for l in 0..LANES {
                if risen[l] <= 0.0 {
                    continue;
                }
                if j[l] != here {
                    here = j[l];
                    fall = Fall::new(depth(here), depth(here + 1));
                }
                to(k * LANES + l, fall.at(f[l]) * risen[l]);
            }
        }
    }

    /// The depths at the height `alt`, angle by angle.
    #[inline(always)]
    fn over(&self, alt: f32) -> impl Fn(u32) -> Light + '_ {
        let (i, f) = cell(Fx8::splat((alt / (TOP - GROUND) as f32).clamp(0.0, 1.0).sqrt() * (self.heights - 1) as f32), self.heights);
        let (i, angles) = (i[0] as usize * self.angles, self.angles);
        move |j| f.mix(self.depth[i + j as usize], self.depth[i + angles + j as usize])
    }
}

/// Between which angles of the table the sun stands where the horizon lies at `low`
/// and the sun `above` it.
#[inline(always)]
fn angle(above: Fx8, low: f32, angles: usize) -> ([u32; LANES], Fx8) {
    cell((above * (1.0 / (1.0 - low))).max(Fx8::zero()).sqrt() * (angles - 1) as f32, angles)
}

/// What is left of light between two depths, half way between which `at` is zero: as
/// a power of e, or where they lie close together as a cubic that comes within a
/// twenty thousandth of it.
struct Fall {
    middle: Light,
    half: Light,
    /// None where the depths lie too far apart.
    cubic: Option<[Light; 4]>,
}

impl Fall {
    fn new(from: Light, to: Light) -> Fall {
        let (middle, half) = ((from + to) * -0.5, (from - to) * 0.5);
        let cubic = (half.abs().most() < 0.3).then(|| {
            let (e, h2) = (middle.exp(), half * half);
            // The fourth power, too, as well as a square can stand for it.
            let fourth = h2 * h2 * (1.0 / 24.0);
            [Fx8::one() - fourth * 0.125, half, h2 * 0.5 + fourth, half * h2 * (1.0 / 6.0)].map(|c| c * e)
        });
        Fall { middle, half, cubic }
    }

    #[inline(always)]
    fn at(&self, x: f32) -> Light {
        let x = Fx8::splat(x);
        match &self.cubic {
            Some([a, b, c, d]) => d.mul_add(x, *c).mul_add(x, *b).mul_add(x, *a),
            None => self.half.mul_add(x, self.middle).exp(),
        }
    }
}

/// The part of the sun's disc that has risen when its middle is `above` the horizon.
#[inline(always)]
fn risen(above: Fx8) -> Fx8 {
    let x = (above * (1.0 / DISC)).clamp(-1.0, 1.0);
    x.mul_add((x * x).mul_sub(Fx8::splat(-0.25), Fx8::splat(-0.75)), Fx8::splat(0.5))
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
                    p * phase_aerosol(Fx8::splat(a.cos() as f32)).lane(0) as f64 * a.sin() * 2.0 * std::f64::consts::PI.powi(2) / n as f64
                })
                .sum();
            assert!((mean - moment_aerosol(l) as f64).abs() < 1e-3, "{l}: {mean} {}", moment_aerosol(l));
        }
    }

    /// Heights along a way come out right without doubles: against the same steps, each
    /// height taken from where the step is in space.
    #[test]
    fn depths_need_no_doubles() {
        let air = Medium::new(2.0, V3::ZERO, 0.0);
        for (alt, mu) in [(0.0, 1.0), (0.0, 0.0), (0.002, -0.0005), (0.5, 0.02), (10.0, 0.3), (30.0, -0.08), (90.0, -0.15)] {
            let r = GROUND + alt;
            let (deep, end) = ((-r * mu).max(0.0), exit(r, mu).0);
            let part = |long: f64| {
                let at = |i: usize| (i as f64 / PARTS as f64).powi(2) * long;
                (0..PARTS).fold(Fx8::zero(), |s, i| {
                    let t = deep + 0.5 * (at(i) + at(i + 1));
                    let alt = (r * r + t * t + 2.0 * r * mu * t).sqrt() - GROUND;
                    s + air.at(alt.max(0.0) as f32).lost * (at(i + 1) - at(i)).abs() as f32
                })
            };
            let (got, want) = (air.way(r, mu), part(end - deep) + part(-deep));
            assert!((got / want - 1.0).abs().lt(Fx8::splat(3e-5)).all(), "{alt} km, {mu}: {got:?} {want:?}");
        }
    }

    /// Half the sun has risen when its middle is at the horizon.
    #[test]
    fn the_sun_rises_little_by_little() {
        let share = |x: f32| risen(Fx8::splat(x * DISC)).lane(0);
        assert_eq!([-2.0, -1.0, 0.0, 1.0, 2.0].map(share), [0.0, 0.0, 0.5, 1.0, 1.0]);
        assert!((0.1..0.2).contains(&share(-0.5)) && (share(-0.5) + share(0.5) - 1.0).abs() < 1e-6);
    }

    /// Sunlight is worked out only for angles at which the sun may stand. At the end of
    /// the line of sight that gets furthest, towards the sun and away from it, there is
    /// all that a table made for that place knows, and be it of the sun's rim only.
    #[test]
    fn no_sunlight_is_missing() {
        let air = Medium::new(1.0, V3::ZERO, 0.0);
        let (far, end) = ((GROUND / TOP).acos() as f32, (TOP - GROUND) as f32);
        for sun in (-420..-200).map(|k| k as f32 * 0.05).chain([-5.0, 0.0, 20.0, 85.0]).map(f32::to_radians) {
            let light = Sunlight::new(&air, sun);
            for there in [sun - far, sun + far] {
                let (got, want) = (light.at(end, there.sin()), Sunlight::new(&air, there).at(end, there.sin()));
                assert_eq!(got.to_array(), want.to_array(), "{sun} {there}");
            }
        }
    }

    /// On the way around a ring one finds the light that single questions find, to a
    /// twenty thousandth, and none where the sun is down.
    #[test]
    fn a_ring_meets_the_light_of_every_place() {
        let day = Medium::new(4.0, V3::ZERO, 0.5);
        let light = Sunlight::new(&day, 0.0);
        for alt in [0.0, 0.7, 12.0, 60.0] {
            let sun = |i: usize| 0.15 - 0.3 * i as f32 / 63.0;
            let round = |f: &dyn Fn(usize) -> f32| std::array::from_fn(|k| Fx8::from_array(std::array::from_fn(|l| f(k * LANES + l))));
            let mut got = [Fx8::zero(); 64];
            light.around(&Place { alt, up: 0.0, sun: round(&sun), rise: round(&|_| 0.0), turn: round(&|_| 0.0) }, |i, light| got[i] = light);
            for (i, got) in got.into_iter().enumerate() {
                let want = light.at(alt, sun(i));
                assert!((got - want).abs().le(want * 5e-5).all(), "{alt} km, {}: {got:?} {want:?}", sun(i));
            }
            assert!(got[0].gt(Fx8::zero()).all() && got[63].le(Fx8::zero()).all());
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
