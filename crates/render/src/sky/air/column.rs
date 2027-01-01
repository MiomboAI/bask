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
use super::ring::{cell, Place, AROUND};
use em_base::{par, Fx8, LANES};
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::OnceLock;

/// Harmonics in each direction. Those of haze beyond them are light that goes on
/// nearly straight.
const MODES: usize = 16;
/// Directions upwards, and as many downwards: Gauss's points between horizon and
/// zenith, and their weights.
const HALF: usize = 8;
const MU: [f32; HALF] = [0.019_855_07, 0.101_666_76, 0.237_233_8, 0.408_282_68, 0.591_717_3, 0.762_766_2, 0.898_333_25, 0.980_144_94];
const WEIGHT: [f32; HALF] = [0.050_614_27, 0.111_190_52, 0.156_853_32, 0.181_341_9, 0.181_341_9, 0.156_853_32, 0.111_190_52, 0.050_614_27];

/// Heights, closer the lower.
const LEVELS: usize = 33;
/// Directions in which the solved light is kept: elevations from the nadir to
/// the zenith, azimuths from the sun to the anti-sun.
const EL: usize = 25;
const AZ: usize = 13;
/// Columns, and how much higher and lower than for the eye the sun stands in the
/// outermost of them, radians.
const COLUMNS: usize = 9;
const ROUGH_COLUMNS: usize = 3;
const APART: f32 = 0.14;

/// Rounds of scattering at most, and the change at which it is enough.
const ROUNDS: usize = 60;
const STILL: f32 = 5e-4;
const ROUGH_MODES: usize = 6;
const ROUGH_ROUNDS: usize = 24;
const ROUGH_STILL: f32 = 5e-3;
/// What nobody would see of a harmonic, against the first of all.
const LITTLE: f32 = 1e-5;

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

    /// What is seen at its near end of light at the far one and of what both send.
    #[inline(always)]
    fn on(&self, light: Light, near: Light, far: Light) -> Light {
        light.mul_add(self.through, near.mul_add(self.near, far * self.far))
    }
}

/// Azimuths up to a right angle to the sun. Beyond it the harmonics repeat themselves,
/// those of odd order with the opposite sign.
const QUARTER: usize = AZ / 2 + 1;

/// The harmonics of one order.
struct Order {
    /// Along the ways upwards. Downwards every other one has the opposite sign.
    along: [[Fx8; HALF]; MODES],
    /// The same, weighted for a sum over all ways.
    sums: [[Fx8; HALF]; MODES],
    /// Along the directions in which light is kept.
    kept: [[f32; EL]; MODES],
    /// How they turn with the azimuth.
    turns: [f32; QUARTER],
}

impl Order {
    fn new(m: usize) -> Order {
        let along = MU.map(|mu| harmonics(m, mu));
        let kept: [_; EL] = std::array::from_fn(|e| harmonics(m, (PI * e as f32 / (EL - 1) as f32 - FRAC_PI_2).sin()));
        Order {
            along: std::array::from_fn(|l| std::array::from_fn(|i| Fx8::splat(along[i][l]))),
            sums: std::array::from_fn(|l| std::array::from_fn(|i| Fx8::splat(along[i][l] * WEIGHT[i]))),
            kept: std::array::from_fn(|l| std::array::from_fn(|e| kept[e][l])),
            turns: std::array::from_fn(|a| (m as f32 * PI * a as f32 / (AZ - 1) as f32).cos()),
        }
    }

    /// What goes along the ways upwards if there is so `much` of every other harmonic
    /// from the `l`-th up.
    #[inline(always)]
    fn along(&self, l: usize, much: impl Fn(usize) -> Light) -> [Light; HALF] {
        let mut out = [Fx8::zero(); HALF];
        for l in (l..MODES).step_by(2) {
            let (much, along) = (much(l), &self.along[l]);
            for i in 0..HALF {
                out[i] = much.mul_add(along[i], out[i]);
            }
        }
        out
    }
}

/// Harmonics for every order, built once since they depend only on the quadrature.
fn orders() -> &'static [Order] {
    static ORDERS: OnceLock<Vec<Order>> = OnceLock::new();
    ORDERS.get_or_init(|| (0..MODES).map(Order::new).collect())
}

/// The parts of a column that are the same wherever the sun stands.
struct Shaft {
    /// `legs[k][i]` lies between the heights `k` and `k + 1`.
    legs: Vec<[Leg; HALF]>,
    /// How much of a harmonic is scattered on at a height, against what is lost
    /// there.
    kept: Vec<[Light; MODES]>,
    /// At how many heights from the ground anything is scattered into the harmonics of
    /// an order. For all but the first three only haze does that, and it lies low.
    heights: [usize; MODES],
    ground: Light,
}

impl Shaft {
    fn new(air: &Medium) -> Shaft {
        let matter = (0..LEVELS).map(|k| air.at(height(k)));
        let legs = (1..LEVELS).map(|k| air.between(height(k - 1), height(k))).map(|d| MU.map(|mu| Leg::new(d * (1.0 / mu)))).collect();
        let molecules: [f32; MODES] = std::array::from_fn(moment_molecules);
        let motes: [f32; MODES] = std::array::from_fn(|l| moment_aerosol(l) - straight());
        let kept: Vec<[Light; MODES]> = matter.map(|m| std::array::from_fn(|l| (m.molecules * molecules[l] + m.aerosol * motes[l]) / m.lost)).collect();
        let last = |m: usize| kept.iter().rposition(|kept| kept[m..].iter().any(|kept| kept.most() > LITTLE));
        let heights = std::array::from_fn(|m| last(m).map_or(0, |k| k + 1));
        Shaft { legs, kept, heights, ground: air.ground }
    }

    /// All rounds of scattering of the harmonics of order `m` with the sun at the
    /// cosine `mu`: how much of each harmonic is sent on at every height in the end,
    /// against what is lost there, and what the ground sends up. Changes that are less
    /// than `little` at every height do not count.
    #[cfg(test)]
    fn solve(&self, sunlight: &[Light], mu: f32, m: usize, little: &[Light; LEVELS]) -> (Vec<[Light; MODES]>, Light) {
        self.solve_to(sunlight, mu, m, little, ROUNDS, STILL)
    }

    fn solve_to(&self, sunlight: &[Light], mu: f32, m: usize, little: &[Light; LEVELS], rounds: usize, still_at: f32) -> (Vec<[Light; MODES]>, Light) {
        let (order, heights) = (&orders()[m], self.heights[m]);
        let sun = harmonics(m, mu).map(|y| y * if m == 0 { 0.5 / PI } else { 1.0 / PI });
        let first: Vec<[Light; MODES]> = (0..heights).map(|k| std::array::from_fn(|l| sunlight[k] * self.kept[k][l] * sun[l])).collect();
        let mut there = vec![[Fx8::zero(); MODES]; heights];
        let mut up = Fx8::zero();
        // What is seen looking up at every height, and what is sent on to those who
        // look down there.
        let (mut above, mut below) = ([[Fx8::zero(); HALF]; LEVELS], [[Fx8::zero(); HALF]; LEVELS]);
        for _ in 0..rounds {
            // Looking up, from the top down.
            let (mut seen, mut last) = ([Fx8::zero(); HALF], [Fx8::zero(); HALF]);
            for k in (0..heights).rev() {
                let all = |l: usize| there[k][l].mul_add(self.kept[k][l], first[k][l]);
                let (same, other) = (order.along(m, all), order.along(m + 1, all));
                for i in 0..HALF {
                    let up = same[i] + other[i];
                    if let Some(legs) = self.legs.get(k) {
                        seen[i] = legs[i].on(seen[i], up, last[i]);
                    }
                    (above[k][i], below[k][i], last[i]) = (seen[i], same[i] - other[i], up);
                }
            }
            if m == 0 {
                let falls = (0..HALF).fold(Fx8::zero(), |s, i| s + above[0][i] * (2.0 * PI * WEIGHT[i] * MU[i]));
                up = self.ground * (falls + sunlight[0] * mu.max(0.0)) * (1.0 / PI);
            }
            // Looking down, from the ground up.
            let mut still = true;
            let mut seen = [up; HALF];
            let mut both = [[Fx8::zero(); HALF]; 2];
            for k in 0..heights {
                for i in 0..HALF {
                    if k > 0 {
                        seen[i] = self.legs[k - 1][i].on(seen[i], below[k][i], below[k - 1][i]);
                    }
                    (both[0][i], both[1][i]) = (above[k][i] + seen[i], above[k][i] - seen[i]);
                }
                for l in m..MODES {
                    let (sums, both) = (&order.sums[l], &both[(l - m) % 2]);
                    let half = |from: usize| (from + 1..from + HALF / 2).fold(both[from] * sums[from], |s, i| both[i].mul_add(sums[i], s));
                    let now = half(0) + half(HALF / 2);
                    if l == m {
                        still &= ((now - there[k][l]).abs().le(now.abs() * still_at + little[k])).all();
                    }
                    there[k][l] = now;
                }
            }
            if still {
                break;
            }
        }
        for (there, kept) in there.iter_mut().zip(&self.kept) {
            there.iter_mut().zip(kept).for_each(|(there, kept)| *there *= *kept);
        }
        (there, up)
    }
}

/// Heights next to the ground at which light is kept in all directions. Everywhere
/// else a line of sight from the ground rises, so nobody looks down there.
const LOW: usize = 2;
const LEVEL: usize = EL / 2;

/// Where the elevation `e` at the height `k` is found among all that are kept.
fn place(k: usize, e: usize) -> usize {
    if k < LOW { k * EL + e } else { LOW * EL + (k - LOW) * (EL - LEVEL) + e - LEVEL }
}

/// The four of them around a line of sight that has got `alt` km high and has the
/// cosine `up` to the zenith there, and the share of each.
fn near(alt: f32, up: f32) -> [(usize, f32); 4] {
    let z = (alt / (TOP - GROUND) as f32).clamp(0.0, 1.0).cbrt() * (LEVELS - 1) as f32;
    let k = (z as usize).min(LEVELS - 2);
    let e = (up.clamp(-1.0, 1.0).asin() / PI + 0.5) * (EL - 1) as f32;
    let i = (e as usize).clamp(if k + 1 < LOW { 0 } else { LEVEL }, EL - 2);
    let (f, g) = (z - k as f32, e - i as f32);
    [(place(k, i), (1.0 - f) * (1.0 - g)), (place(k, i + 1), (1.0 - f) * g), (place(k + 1, i), f * (1.0 - g)), (place(k + 1, i + 1), f * g)]
}

/// Light for every azimuth: first half the sum of what comes from either of two that
/// lie equally far from the sun and from the anti-sun, then half the difference. The
/// harmonics of even order only add to one, those of odd order to the other.
type Halves = [Light; AZ];

/// Light from azimuth to azimuth.
#[inline(always)]
fn whole(halves: &Halves) -> [Light; AZ] {
    let (even, odd) = halves.split_at(QUARTER);
    let half = |a: usize| odd.get(a).copied().unwrap_or(Fx8::zero());
    std::array::from_fn(|a| if a < QUARTER { even[a] + half(a) } else { even[AZ - 1 - a] - half(AZ - 1 - a) })
}

/// The light scattered again under one height of the sun.
struct Column {
    /// Against what is lost at the place, for a height and an elevation.
    again: Vec<Halves>,
    /// What the ground sends up.
    ground: Light,
}

impl Column {
    #[cfg(test)]
    fn new(shaft: &Shaft, sun: &Sunlight, mu: f32) -> Column {
        Column::build(shaft, sun, mu, MODES, ROUNDS, STILL)
    }

    fn build(shaft: &Shaft, sun: &Sunlight, mu: f32, modes: usize, rounds: usize, still_at: f32) -> Column {
        let sunlight: Vec<Light> = (0..LEVELS).map(|k| sun.at(height(k), mu)).collect();
        let (first, ground) = shaft.solve_to(&sunlight, mu, 0, &[Fx8::splat(1e-12); LEVELS], rounds, still_at);
        let little = std::array::from_fn(|k| first[k][0] * LITTLE + 1e-12);
        let sent: Vec<_> = std::iter::once(first).chain((1..modes).map(|m| shaft.solve_to(&sunlight, mu, m, &little, rounds, still_at).0)).collect();
        let mut again = Vec::with_capacity(place(LEVELS, LEVEL));
        let orders = orders();
        for k in 0..LEVELS {
            for e in if k < LOW { 0 } else { LEVEL }..EL {
                let mut light = [Fx8::zero(); AZ];
                for (m, (order, sent)) in orders.iter().zip(&sent).enumerate() {
                    let Some(sent) = sent.get(k) else { continue };
                    let sent = (m..MODES).fold(Fx8::zero(), |s, l| sent[l].mul_add(Fx8::splat(order.kept[l][e]), s));
                    let half = if m % 2 == 0 { 0..QUARTER } else { QUARTER..AZ };
                    for (sum, turn) in light[half].iter_mut().zip(&order.turns) {
                        *sum = sent.mul_add(Fx8::splat(*turn), *sum);
                    }
                }
                again.push(light);
            }
        }
        Column { again, ground }
    }

    /// Light from azimuth to azimuth, mixed from four places.
    #[inline(always)]
    fn at(&self, near: &[(usize, f32); 4]) -> [Light; AZ] {
        let near = near.map(|(at, share)| (&self.again[at], Fx8::splat(share)));
        whole(&std::array::from_fn(|a| near.iter().fold(Fx8::zero(), |sum, (light, share)| light[a].mul_add(*share, sum))))
    }
}

/// Everything scattered again that a line of sight may meet.
pub struct Columns {
    each: Vec<Column>,
}

impl Columns {
    pub fn new(air: &Medium, sunlight: &Sunlight, sun: f32) -> Columns {
        let shaft = Shaft::new(air);
        let each = par::map(COLUMNS, |i| {
            let x = i as f32 / (COLUMNS - 1) as f32 * 2.0 - 1.0;
            Column::build(&shaft, sunlight, (sun + APART * x * x.abs()).sin(), MODES, ROUNDS, STILL)
        });
        Columns { each }
    }

    /// Fewer columns and harmonics for a quick sketch, solved on one thread.
    /// Near or below the horizon brightness changes steeply with elevation, so
    /// the full column spacing is kept there.
    pub fn rough(air: &Medium, sunlight: &Sunlight, sun: f32) -> Columns {
        let shaft = Shaft::new(air);
        let count = if sun < 0.2 { COLUMNS } else { ROUGH_COLUMNS };
        let each = (0..count)
            .map(|i| {
                let x = i as f32 / (count - 1) as f32 * 2.0 - 1.0;
                Column::build(&shaft, sunlight, (sun + APART * x * x.abs()).sin(), ROUGH_MODES, ROUGH_ROUNDS, ROUGH_STILL)
            })
            .collect();
        Columns { each }
    }

    /// Between which two columns the sun stands if it is higher by `rise` than for the
    /// eye: the number of the first, and how far on it is.
    #[inline(always)]
    fn between(&self, rise: Fx8) -> ([u32; LANES], Fx8) {
        let n = self.each.len();
        let off = (rise * (1.0 / APART)).clamp(-1.0, 1.0);
        cell((off.abs().sqrt().copysign(off) + 1.0) * (0.5 * (n - 1) as f32), n)
    }

    /// What is sent on towards the eye at some place, against what is lost there, for
    /// every azimuth.
    #[inline(always)]
    pub fn around(&self, at: &Place, mut to: impl FnMut(usize, Light)) {
        let near = near(at.alt, at.up);
        // The sun sinks on the way around, from between two columns to between the
        // lower one and the next.
        let (mut here, mut lower, mut cells) = (usize::MAX, [Fx8::zero(); AZ], [[Fx8::zero(); 4]; AZ - 1]);
        for i in 0..AROUND / LANES {
            let (c, fc) = self.between(at.rise[i]);
            let (a, fa) = cell(angle(at.turn[i]) * ((AZ - 1) as f32 / PI), AZ);
            let (fc, fa) = (fc.to_array(), fa.to_array());
            for l in 0..LANES {
                let c = c[l] as usize;
                if c != here {
                    let upper = if c + 1 == here { lower } else { self.each[c + 1].at(&near) };
                    (here, lower) = (c, self.each[c].at(&near));
                    cells = std::array::from_fn(|a| {
                        let [along, above] = [lower[a + 1] - lower[a], upper[a] - lower[a]];
                        [lower[a], along, above, upper[a + 1] - upper[a] - along]
                    });
                }
                let [light, along, above, both] = &cells[a[l] as usize];
                let (fc, fa) = (Fx8::splat(fc[l]), Fx8::splat(fa[l]));
                to(i * LANES + l, both.mul_add(fa, *above).mul_add(fc, along.mul_add(fa, *light)));
            }
        }
    }

    /// Light from the ground at some place, for every azimuth.
    pub fn ground(&self, at: &Place, mut to: impl FnMut(usize, Light)) {
        for i in 0..AROUND / LANES {
            let (c, f) = self.between(at.rise[i]);
            let f = f.to_array();
            for l in 0..LANES {
                let [one, next] = [0, 1].map(|k| self.each[c[l] as usize + k].ground);
                to(i * LANES + l, Fx8::splat(f[l]).mix(one, next));
            }
        }
    }
}

/// The angle of a cosine, right to a twenty thousandth.
#[inline(always)]
fn angle(cos: Fx8) -> Fx8 {
    let x = cos.abs().min(Fx8::one());
    let less = x.mul_add(Fx8::splat(-0.018_729_3), Fx8::splat(0.074_261)).mul_add(x, Fx8::splat(-0.212_114_4)).mul_add(x, Fx8::splat(1.570_728_8));
    let a = less * x.inv().sqrt();
    cos.lt(Fx8::zero()).select(Fx8::splat(PI) - a, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::V3;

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

    /// Light that has come to rest stays as it is when it is scattered once more: by
    /// plain sums over all directions, and at all heights.
    #[test]
    fn nothing_changes_any_more() {
        let (air, mu) = (Medium::new(3.0, V3::splat(0.4), straight()), 0.3f32);
        let (shaft, sun) = (Shaft::new(&air), Sunlight::new(&air, mu.asin()));
        let sunlight: Vec<Light> = (0..LEVELS).map(|k| sun.at(height(k), mu)).collect();
        let ways: [(f32, f32); 2 * HALF] = std::array::from_fn(|j| (if j < HALF { MU[j] } else { -MU[j - HALF] }, WEIGHT[j % HALF]));
        for m in [0, 1, 6] {
            let (sent, up) = shaft.solve(&sunlight, mu, m, &[Fx8::splat(1e-12); LEVELS]);
            let sent = |k: usize, l: usize| sent.get(k).map_or(Fx8::zero(), |sent| sent[l]);
            let (first, along) = (harmonics(m, mu), ways.map(|(mu, _)| harmonics(m, mu)));
            let share = if m == 0 { 0.5 / PI } else { 1.0 / PI };
            let goes = |k: usize, j: usize| (m..MODES).fold(Fx8::zero(), |s, l| s + (sent(k, l) + sunlight[k] * shaft.kept[k][l] * (first[l] * share)) * along[j][l]);
            let mut seen = [[Fx8::zero(); 2 * HALF]; LEVELS];
            for i in 0..HALF {
                for k in (0..LEVELS - 1).rev() {
                    seen[k][i] = shaft.legs[k][i].on(seen[k + 1][i], goes(k, i), goes(k + 1, i));
                }
                let j = HALF + i;
                seen[0][j] = up;
                for k in 1..LEVELS {
                    seen[k][j] = shaft.legs[k - 1][i].on(seen[k - 1][j], goes(k, j), goes(k - 1, j));
                }
            }
            for (k, l) in (0..LEVELS).flat_map(|k| (m..MODES).map(move |l| (k, l))) {
                let again = (0..2 * HALF).fold(Fx8::zero(), |s, j| s + seen[k][j] * (ways[j].1 * along[j][l])) * shaft.kept[k][l];
                assert!((again - sent(k, l)).abs().le(sent(k, m).abs() * 2e-3 + 1e-5).all(), "{m} {k} {l}: {again:?} {:?}", sent(k, l));
            }
        }
    }

    /// What is kept for a direction is the sum of all harmonics there, and nobody sees
    /// that some are left out where there is little of them.
    #[test]
    fn little_is_left_out() {
        let (air, mu) = (Medium::new(3.0, V3::splat(0.4), straight()), 0.1f32);
        let (shaft, sun) = (Shaft::new(&air), Sunlight::new(&air, mu.asin()));
        let column = Column::new(&shaft, &sun, mu);
        let all = Shaft { heights: [LEVELS; MODES], ..shaft };
        let sunlight: Vec<Light> = (0..LEVELS).map(|k| sun.at(height(k), mu)).collect();
        let sent: Vec<_> = (0..MODES).map(|m| all.solve(&sunlight, mu, m, &[Fx8::splat(1e-12); LEVELS]).0).collect();
        for (k, e) in [(0, 3), (0, 12), (1, 20), (9, 14), (31, 24)] {
            let up = (PI * e as f32 / (EL - 1) as f32 - FRAC_PI_2).sin();
            for (a, got) in whole(&column.again[place(k, e)]).into_iter().enumerate() {
                let turn = |m: usize| (m as f32 * PI * a as f32 / (AZ - 1) as f32).cos();
                let order = |m: usize| harmonics(m, up).iter().zip(&sent[m][k]).fold(Fx8::zero(), |sum, (along, sent)| sum + *sent * *along);
                let want = (0..MODES).fold(Fx8::zero(), |sum, m| sum + order(m) * turn(m));
                assert!((got - want).abs().le(want * 1e-4).all(), "{k} {e} {a}: {got:?} {want:?}");
            }
        }
    }

    /// Where the sun stands as high as in one of the columns, up to the outermost, there
    /// is the light of that hour.
    #[test]
    fn far_away_it_is_another_hour() {
        let air = Medium::new(1.0, V3::splat(0.3), straight());
        let seen = |sun: f32, rise: f32| {
            let (round, mut light) = (|x: f32| [Fx8::splat(x); AROUND / LANES], Fx8::zero());
            let place = Place { alt: 3.0, up: 0.1, sun: round(0.0), rise: round(rise), turn: round(0.5) };
            Columns::new(&air, &Sunlight::new(&air, sun), sun).around(&place, |_, there| light = there);
            light
        };
        for rise in [-0.14, 0.07875] {
            let (got, want) = (seen(0.0, rise), seen(rise, 0.0));
            assert!((got - want).abs().le(want * 1e-4).all(), "{rise}: {got:?} {want:?}");
        }
    }

    /// Around a ring one finds what lies between the nearest heights, elevations,
    /// azimuths and columns, one after the other.
    #[test]
    fn a_ring_meets_the_light_of_every_column() {
        let air = Medium::new(2.0, V3::splat(0.3), straight());
        let columns = Columns::new(&air, &Sunlight::new(&air, 0.1), 0.1);
        let mix = |x: f32, n: usize, at: &dyn Fn(usize) -> Light| {
            let i = (x as usize).min(n - 2);
            Fx8::splat(x - i as f32).mix(at(i), at(i + 1))
        };
        // The sun sinks evenly, or by so much at a time that it leaves out a column.
        for (alt, up, few) in [(0.001, -0.3, 1), (0.3, 0.002, 9), (8.0, 0.9, 1), (99.0, 0.17, 9)] {
            let (rise, turn) = (|i: usize| 0.16 - 0.32 * (i / few * few) as f32 / 63.0, |i: usize| (i as f32 / 63.0 * PI).cos());
            let round = |f: &dyn Fn(usize) -> f32| std::array::from_fn(|k| Fx8::from_array(std::array::from_fn(|l| f(k * LANES + l))));
            let mut got = [Fx8::zero(); AROUND];
            columns.around(&Place { alt, up, sun: round(&|_| 0.0), rise: round(&rise), turn: round(&turn) }, |i, light| got[i] = light);
            let z = (alt / 100.0f32).cbrt() * (LEVELS - 1) as f32;
            let e = (up.asin() / PI + 0.5) * (EL - 1) as f32;
            for (i, got) in got.into_iter().enumerate() {
                let off = (rise(i) / APART).clamp(-1.0, 1.0);
                let c = (off.abs().sqrt().copysign(off) + 1.0) * 0.5 * (COLUMNS - 1) as f32;
                let a = i as f32 / 63.0 * (AZ - 1) as f32;
                let want = mix(c, COLUMNS, &|c| mix(z, LEVELS, &|k| mix(e, EL, &|e| mix(a, AZ, &|a| whole(&columns.each[c].again[place(k, e)])[a]))));
                assert!((got - want).abs().le(want.abs() * 2e-4 + 1e-6).all(), "{alt} km, {i}: {got:?} {want:?}");
            }
        }
    }
}
