//! Clear air: light scattered by molecules and aerosol and swallowed by ozone in
//! a spherical atmosphere, solved once for one position of the sun.
//!
//! Two tables answer every question about a view ray from the ground: the
//! light the sky sends along it, and what the air in front of a distant
//! object adds and takes away. Both come from the same march, so a mountain
//! fades into exactly the sky behind it. All rays that rise equally steeply
//! are followed together, as a [`ring`].
//!
//! Aerosol throws most of its light close around the sun, far closer than the
//! tables can tell apart. So what is scattered for the first time is kept by
//! itself, and which way it goes is worked out for every ray: the glow around
//! the sun is round. All light scattered more than once comes from [`column`].

mod before;
mod column;
mod matter;
mod ring;

use before::Before;
use em_base::simd::columns8;
use em_base::{par, v3, Fx8, Ix8, V3x8, LANES, V3};
use matter::{colour, phase_aerosol, phase_aerosol1, phase_molecules, phase_molecules1, raw_colour, Light, Medium};
use ring::{cell, Day, Gains, Ring, AROUND as AZ};
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::{Arc, OnceLock};

/// Elevations.
const EL: usize = 128;
const ROUGH_EL: usize = 32;
/// Heights tabulated across the solar or lunar disc.
const DISC_ROWS: usize = 33;
/// Quadratic solar limb darkening at the eight wavelengths (425..690 nm), after
/// Neckel & Labs (1994): `I(mu) / I(1) = a0 + a1 * mu + a2 * mu^2`.
const LIMB_A0: [f32; 8] = [0.154, 0.198, 0.244, 0.285, 0.318, 0.344, 0.371, 0.405];
const LIMB_A1: [f32; 8] = [0.916, 0.955, 0.962, 0.946, 0.923, 0.899, 0.870, 0.828];
const LIMB_A2: [f32; 8] = [-0.070, -0.153, -0.206, -0.231, -0.241, -0.243, -0.241, -0.233];

/// Spectral radiance profile over the solar or lunar disc: differential
/// atmospheric extinction by elevation combined with wavelength-dependent solar
/// limb darkening, projected into linear Rec.709 coefficients
/// `c0 + c1 * mu + c2 * mu^2` along `DISC_ROWS` heights spanning the disc.
#[derive(Clone)]
pub struct SunDisc {
    y_lo: f32,
    inv_span: f32,
    rows: [[V3; 3]; DISC_ROWS],
}

impl SunDisc {
    /// Tabulate disc radiance around elevation sine `sun_y` for angular radius
    /// `angle`, with solar limb darkening when `solar_limb` is true, scaled by
    /// `scale` (for example `(1 - deck) / solid_angle`).
    fn new(clear: &Medium, sun_y: f32, power: V3, angle: f32, solar_limb: bool, scale: f32) -> SunDisc {
        let [n0, n1, n2]: [Light; 3] = if solar_limb {
            let norm = |k: usize| LIMB_A0[k] + (2.0 / 3.0) * LIMB_A1[k] + 0.5 * LIMB_A2[k];
            [LIMB_A0, LIMB_A1, LIMB_A2].map(|a| Fx8::from_array(std::array::from_fn(|k| a[k] / norm(k))))
        } else {
            [Fx8::one(), Fx8::zero(), Fx8::zero()]
        };
        let y_lo = (sun_y - 1.3 * angle).max(0.0);
        let y_hi = (sun_y + 1.3 * angle).min(1.0);
        if y_hi <= 0.0 {
            return SunDisc { y_lo: 0.0, inv_span: 0.0, rows: [[V3::ZERO; 3]; DISC_ROWS] };
        }
        let inv_span = (DISC_ROWS - 1) as f32 / (y_hi - y_lo).max(1e-6);
        let k_scale = power * scale;
        let rows = std::array::from_fn(|k| {
            let y = y_lo + (y_hi - y_lo) * (k as f32 / (DISC_ROWS - 1) as f32);
            let t = clear.transmitted(0.0, y.max(1e-7));
            [raw_colour(t * n0) * k_scale, raw_colour(t * n1) * k_scale, raw_colour(t * n2) * k_scale]
        });
        SunDisc { y_lo, inv_span, rows }
    }

    /// Radiance on the disc at elevation sine `y` and limb cosine
    /// `mu = sqrt(1 - r^2)` in `[0, 1]`. Zero below the horizon.
    #[inline(always)]
    pub fn radiance(&self, y: Fx8, mu: Fx8) -> V3x8 {
        let above = y.gt(Fx8::zero());
        let pos = ((y - self.y_lo) * self.inv_span).clamp(0.0, (DISC_ROWS - 2) as f32);
        let idx = pos.floor();
        let frac = pos - idx;
        let i = idx.to_int().to_array();
        let coeff = |m: usize| {
            let lo = V3x8::from_lanes(|l| self.rows[i[l] as usize][m]);
            let hi = V3x8::from_lanes(|l| self.rows[i[l] as usize + 1][m]);
            V3x8::mix(lo, hi, frac)
        };
        let (c0, c1, c2) = (coeff(0), coeff(1), coeff(2));
        let rgb = (c0 + (c1 + c2 * mu) * mu).max(V3x8::zero());
        V3x8::select(above, rgb, V3x8::zero())
    }

    /// Mean value over the disc centred at `sun_y` with angular radius `angle`
    /// and vertical flattening `flat`.
    fn disc_mean(&self, sun_y: f32, angle: f32, flat: f32) -> V3 {
        let horiz = (1.0 - sun_y * sun_y).max(0.0).sqrt();
        let (mut sum, mut wsum) = (V3::ZERO, 0.0f32);
        const SLICES: usize = 32;
        for k in 0..SLICES {
            let u = (k as f32 + 0.5) / (SLICES as f32 * 0.5) - 1.0;
            let half = (1.0 - u * u).max(0.0).sqrt();
            let w = half;
            wsum += w;
            let y = sun_y + u * angle * flat * horiz;
            if y <= 0.0 {
                continue;
            }
            let pos = ((y - self.y_lo) * self.inv_span).clamp(0.0, (DISC_ROWS - 2) as f32);
            let i = pos.floor() as usize;
            let frac = pos - i as f32;
            let mix = |m: usize| self.rows[i][m].mix(self.rows[i + 1][m], frac);
            let chord = (mix(0) + mix(1) * (PI * 0.25 * half) + mix(2) * ((2.0 / 3.0) * (1.0 - u * u))).max(V3::ZERO);
            sum += chord * w;
        }
        if wsum > 0.0 { sum / wsum } else { V3::ZERO }
    }
}

pub struct Air {
    sun: V3,
    /// Horizontal direction of the sun.
    ahead: (f32, f32),
    /// Strength of the sun against the real one, aerosol load and ground albedo.
    power: V3,
    haze: f32,
    ground: V3,
    /// Sunlight at the ground, lux.
    pub direct: V3,
    /// Horizontal illuminance of the sky dome, lux.
    pub dome: V3,
    /// Elevations in `sky` and `before`.
    el: usize,
    /// Sky table stored as nine flat channels (`AZ * el` each) for direct
    /// SIMD gathers in `sky8`.
    sky: Arc<[Vec<f32>; NUMBERS]>,
    /// The air before things, elevation by elevation. In most scenes few of them have
    /// anything far away, so each is worked out when somebody first looks there.
    before: Arc<Vec<OnceLock<Before>>>,
    day: Arc<Day>,
    /// All that is lost counts here, also what aerosol throws nearly straight on.
    clear: Arc<Medium>,
}

/// Light gathered on the way through air, three colours each: how much of the sun's
/// own there is that molecules and that aerosol have scattered, whichever way it
/// goes, and what comes to the eye after more turns than one.
#[derive(Copy, Clone)]
struct Gathered([f32; NUMBERS]);
const NUMBERS: usize = 9;

impl Gathered {
    const NONE: Gathered = Gathered([0.0; NUMBERS]);

    #[inline(always)]
    fn scale(self, k: f32) -> Gathered {
        Gathered(std::array::from_fn(|i| self.0[i] * k))
    }
    #[inline(always)]
    fn mix(self, o: Gathered, t: f32) -> Gathered {
        Gathered(std::array::from_fn(|i| self.0[i] + (o.0[i] - self.0[i]) * t))
    }

    /// Eight of them, given the three of each side by side.
    #[inline(always)]
    fn eight([molecules, motes, again]: [V3x8; 3]) -> [Gathered; LANES] {
        let (a, b, last) = (molecules, motes, again.z.to_array());
        let first = columns8([a.x, a.y, a.z, b.x, b.y, b.z, again.x, again.y].map(Fx8::to_array).each_ref());
        std::array::from_fn(|l| {
            let mut all = [last[l]; NUMBERS];
            all[..LANES].copy_from_slice(&first[l].to_array());
            Gathered(all)
        })
    }

    /// The three of one, and those of eight side by side.
    #[inline(always)]
    fn parts(self) -> [V3; 3] {
        let [ax, ay, az, bx, by, bz, x, y, z] = self.0;
        [v3(ax, ay, az), v3(bx, by, bz), v3(x, y, z)]
    }
    #[inline(always)]
    fn parts8(all: &[Gathered; LANES]) -> [V3x8; 3] {
        let [ax, ay, az, bx, by, bz, x, y] = columns8(all.each_ref().map(|g| g.0.first_chunk().expect("more than eight")));
        [V3x8::new(ax, ay, az), V3x8::new(bx, by, bz), V3x8::new(x, y, Fx8::from_array(all.map(|g| g.0[8])))]
    }
}

/// Scalar cell index and fractional part within `0..n-1`.
#[inline(always)]
fn cell1(x: f32, n: usize) -> (usize, f32) {
    let i = x.clamp(0.0, (n - 2) as f32).floor();
    (i as usize, x - i)
}

/// Directions spread evenly over the sphere.
fn spiral(k: usize, n: usize) -> V3 {
    let y = 1.0 - 2.0 * (k as f32 + 0.5) / n as f32;
    let (s, c) = (k as f32 * 2.399_963).sin_cos();
    let r = (1.0 - y * y).sqrt();
    v3(r * c, y, r * s)
}

impl Air {
    /// `sun` is the unit vector towards the light and `power` its strength
    /// relative to the real sun, `haze` the aerosol load relative to a clear
    /// day, `ground` the albedo of the land.
    #[cfg(test)]
    pub fn new(sun: V3, power: V3, haze: f32, ground: V3) -> Air {
        Self::from_previous(sun, power, haze, ground, None)
    }

    /// Solve the clear air, reusing azimuth-invariant tables from `prev` when
    /// only the sun's horizontal direction changed.
    pub fn from_previous(sun: V3, power: V3, haze: f32, ground: V3, prev: Option<&Air>) -> Air {
        Self::build(sun, power, haze, ground, prev, false)
    }

    /// A coarser sky table for a quick sketch, solved on one thread.
    pub fn rough(sun: V3, power: V3, haze: f32, ground: V3) -> Air {
        Self::build(sun, power, haze, ground, None, true)
    }

    fn build(sun: V3, power: V3, haze: f32, ground: V3, prev: Option<&Air>, roughly: bool) -> Air {
        let el = if roughly { ROUGH_EL } else { EL };
        let h = (sun.x * sun.x + sun.z * sun.z).sqrt().max(1e-6);
        let ahead = (sun.x / h, sun.z / h);
        if let Some(p) = prev {
            if p.el == el
                && p.sun.y.to_bits() == sun.y.to_bits()
                && p.power == power
                && p.haze.to_bits() == haze.to_bits()
                && p.ground == ground
            {
                let mut out = Air {
                    sun,
                    ahead,
                    power,
                    haze,
                    ground,
                    direct: p.direct,
                    dome: V3::ZERO,
                    el,
                    sky: p.sky.clone(),
                    before: p.before.clone(),
                    day: p.day.clone(),
                    clear: p.clear.clone(),
                };
                // Recompute the discrete spiral sum at the new azimuth so
                // `dome` stays bit-identical to solving `Air` from scratch.
                let n = if roughly { 128 } else { 512 };
                for k in (0..n).step_by(LANES) {
                    let d = V3x8::from_lanes(|l| spiral(k + l, 2 * n));
                    let light = out.sky8(d) * (d.y * (2.0 * PI / n as f32));
                    out.dome += v3(light.x.sum(), light.y.sum(), light.z.sum());
                }
                return out;
            }
        }
        let day = Arc::new(if roughly { Day::rough(sun.y, haze, ground) } else { Day::new(sun.y, haze, ground) });
        let mut flat = vec![Gathered::NONE; AZ * el];
        let fill = |j: usize, row: &mut [Gathered]| {
            let light = Ring::new(&day, elevation(j, el)).sky();
            row.chunks_exact_mut(LANES).zip(all_around(&light, power)).for_each(|(to, light)| to.copy_from_slice(&light));
        };
        if roughly {
            flat.chunks_mut(AZ).enumerate().for_each(|(j, row)| fill(j, row));
        } else {
            par::chunks_mut(&mut flat, AZ, fill);
        }
        let sky = Arc::new(std::array::from_fn(|c| flat.iter().map(|g| g.0[c]).collect()));
        let mut out = Air {
            sun,
            ahead,
            power,
            haze,
            ground,
            direct: V3::ZERO,
            dome: V3::ZERO,
            el,
            sky,
            before: Arc::new((0..el).map(|_| OnceLock::new()).collect()),
            day,
            clear: Arc::new(Medium::new(haze, ground, 0.0)),
        };
        out.direct = out.beam(0.0);
        // Near the horizon atmospheric extinction curves steeply across the
        // disc, so integrate the disc profile for direct illuminance.
        if sun.y < 0.1 {
            let angle = crate::env::SUN_ANGLE;
            let flat = 1.0 - 1.0 / (sun.y.max(0.0) * (sun.y.max(0.0) * 2364.0 + 146.0) + 5.65);
            out.direct = SunDisc::new(&out.clear, sun.y, power, angle, true, 1.0).disc_mean(sun.y, angle, flat);
        }
        let n = if roughly { 128 } else { 512 };
        for k in (0..n).step_by(LANES) {
            let d = V3x8::from_lanes(|l| spiral(k + l, 2 * n));
            let light = out.sky8(d) * (d.y * (2.0 * PI / n as f32));
            out.dome += v3(light.x.sum(), light.y.sum(), light.z.sum());
        }
        out
    }

    /// Between which azimuths and which elevations of the tables eight directions
    /// lie: the number of the first, and how far on they are. Along the azimuth the
    /// tables are mirrored at the sun's meridian.
    #[inline(always)]
    fn cells(&self, d: V3x8) -> [([u32; LANES], Fx8); 2] {
        let (ahead, side) = (d.x * self.ahead.0 + d.z * self.ahead.1, d.x * self.ahead.1 - d.z * self.ahead.0);
        let az = side.abs().atan2(ahead) * (1.0 / PI);
        let el = d.y.asin() * (1.0 / FRAC_PI_2);
        [cell(az * (AZ - 1) as f32, AZ), cell((el.abs().sqrt().copysign(el) + 1.0) * (0.5 * (self.el - 1) as f32), self.el)]
    }

    #[inline(always)]
    fn cells_i(&self, d: V3x8) -> [(Ix8, Fx8); 2] {
        let (ahead, side) = (d.x * self.ahead.0 + d.z * self.ahead.1, d.x * self.ahead.1 - d.z * self.ahead.0);
        let az = side.abs().atan2(ahead) * (1.0 / PI);
        let el = d.y.asin() * (1.0 / FRAC_PI_2);
        let one = |x: Fx8, n: usize| {
            let i = x.clamp(0.0, (n - 2) as f32).floor();
            (i.to_int(), x - i)
        };
        [one(az * (AZ - 1) as f32, AZ), one((el.abs().sqrt().copysign(el) + 1.0) * (0.5 * (self.el - 1) as f32), self.el)]
    }

    #[inline(always)]
    fn cells1(&self, d: V3) -> [(usize, f32); 2] {
        let (ahead, side) = (d.x * self.ahead.0 + d.z * self.ahead.1, d.x * self.ahead.1 - d.z * self.ahead.0);
        let az = side.abs().atan2(ahead) * (1.0 / PI);
        let el = d.y.clamp(-1.0, 1.0).asin() * (1.0 / FRAC_PI_2);
        [cell1(az * (AZ - 1) as f32, AZ), cell1((el.abs().sqrt().copysign(el) + 1.0) * (0.5 * (self.el - 1) as f32), self.el)]
    }

    #[inline(always)]
    fn elev1(&self, dy: f32) -> (usize, f32) {
        let el = dy.clamp(-1.0, 1.0).asin() * (1.0 / FRAC_PI_2);
        cell1((el.abs().sqrt().copysign(el) + 1.0) * (0.5 * (self.el - 1) as f32), self.el)
    }

    #[inline(always)]
    fn before_at(&self, y: usize) -> &Before {
        self.before[y].get_or_init(|| Before::new(&Ring::new(&self.day, elevation(y, self.el)), self.power))
    }

    /// Radiance of the clear sky in direction `d`, without the sun's disc.
    #[inline(always)]
    pub fn sky(&self, d: V3) -> V3 {
        let [(x, fx), (y, fy)] = self.cells1(d);
        let c = y * AZ + x;
        let (w00, w10, w01, w11) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy);
        let ch = |k: usize| {
            let t = &self.sky[k];
            t[c] * w00 + t[c + 1] * w10 + t[c + AZ] * w01 + t[c + AZ + 1] * w11
        };
        self.seen1([v3(ch(0), ch(1), ch(2)), v3(ch(3), ch(4), ch(5)), v3(ch(6), ch(7), ch(8))], d)
    }

    /// The same for eight.
    pub fn sky8(&self, d: V3x8) -> V3x8 {
        let [(x, fx), (y, fy)] = self.cells_i(d);
        let row = Ix8::splat(AZ as i32);
        let one = Ix8::splat(1);
        let i00 = y * row + x;
        let i10 = i00 + one;
        let i01 = i00 + row;
        let i11 = i01 + one;
        let (w00, w10, w01, w11) = (fx.inv() * fy.inv(), fx * fy.inv(), fx.inv() * fy, fx * fy);
        let ch = |k: usize| {
            let t = &self.sky[k];
            Fx8::gather(t, i00).mul_add(
                w00,
                Fx8::gather(t, i10).mul_add(w10, Fx8::gather(t, i01).mul_add(w01, Fx8::gather(t, i11) * w11)),
            )
        };
        self.seen([V3x8::new(ch(0), ch(1), ch(2)), V3x8::new(ch(3), ch(4), ch(5)), V3x8::new(ch(6), ch(7), ch(8))], d)
    }

    /// What the air between the eye and a point `km` away along `d` adds, and
    /// the share of the light from there that it lets through.
    pub fn between(&self, d: V3, km: f32) -> (V3, V3) {
        let [(x, fx), (y, fy)] = self.cells1(d);
        let (below, above) = (self.before_at(y).at(x, fx, km), self.before_at(y + 1).at(x, fx, km));
        (self.seen1(below.0.mix(above.0, fy).parts(), d), below.1.mix(above.1, fy))
    }

    /// Share of light let through by `km` of air along `d`, independent of
    /// azimuth.
    pub fn pass(&self, d: V3, km: f32) -> V3 {
        let (y, fy) = self.elev1(d.y);
        self.before_at(y).pass_at(km).mix(self.before_at(y + 1).pass_at(km), fy)
    }

    /// The same where only the first `lit` km lie in the sun and the rest in
    /// the shadow of what stands there.
    #[cfg(test)]
    pub fn shaded(&self, d: V3, km: f32, lit: f32) -> (V3, V3) {
        let [(x, fx), (y, fy)] = self.cells1(d);
        let (below, above) = (self.before_at(y).shaded_at(x, fx, km, lit), self.before_at(y + 1).shaded_at(x, fx, km, lit));
        (self.seen1(below.0.mix(above.0, fy).parts(), d), below.1.mix(above.1, fy))
    }

    /// Eight-wide `shaded` for active lanes where `share > 0`, computing cell
    /// indices and scattering phase functions once across the packet.
    pub fn shaded8(&self, d: V3x8, km: Fx8, lit: Fx8, share: Fx8) -> (V3x8, V3x8) {
        let [(x, fx), (y, fy)] = self.cells(d);
        let (fx, fy, km, lit, s) = (fx.to_array(), fy.to_array(), km.to_array(), lit.to_array(), share.to_array());
        let mut gathered = [Gathered::NONE; LANES];
        let mut thru = [V3::ONE; LANES];
        for l in 0..LANES {
            if s[l] <= 0.0 {
                continue;
            }
            let yi = y[l] as usize;
            let xi = x[l] as usize;
            let (below, above) = (self.before_at(yi).shaded_at(xi, fx[l], km[l], lit[l]), self.before_at(yi + 1).shaded_at(xi, fx[l], km[l], lit[l]));
            gathered[l] = below.0.mix(above.0, fy[l]);
            thru[l] = below.1.mix(above.1, fy[l]);
        }
        (self.seen(Gathered::parts8(&gathered), d), V3x8::from_lanes(|l| thru[l]))
    }

    /// What has been gathered by molecules, by aerosol and after more turns, seen in the
    /// directions `d`.
    #[inline(always)]
    fn seen(&self, [molecules, motes, again]: [V3x8; 3], d: V3x8) -> V3x8 {
        let c = d.dot(V3x8::splat(self.sun));
        molecules * phase_molecules(c) + motes * phase_aerosol(c) + again
    }

    #[inline(always)]
    fn seen1(&self, [molecules, motes, again]: [V3; 3], d: V3) -> V3 {
        let c = d.dot(self.sun);
        molecules * phase_molecules1(c) + motes * phase_aerosol1(c) + again
    }

    /// Sunlight arriving at height `km` above the ground, lux.
    pub fn beam(&self, km: f32) -> V3 {
        colour(self.clear.sunlight(km, self.sun.y)) * self.power
    }

    /// Radiance profile over the solar or lunar disc of angular radius `angle`,
    /// scaled by `scale`.
    pub fn sun_disc(&self, angle: f32, solar_limb: bool, scale: f32) -> SunDisc {
        SunDisc::new(&self.clear, self.sun.y, self.power, angle, solar_limb, scale)
    }
}

/// The `j`-th elevation of a table of `el` rows, crowded at the horizon.
fn elevation(j: usize, el: usize) -> f32 {
    let s = j as f32 / (el - 1) as f32 * 2.0 - 1.0;
    s * s.abs() * FRAC_PI_2
}

/// What a ring has gathered with the sun as strong as `power`, by eight azimuths.
fn all_around(sum: &Gains, power: V3) -> impl Iterator<Item = [Gathered; LANES]> + '_ {
    (0..AZ).step_by(LANES).map(move |a| Gathered::eight(sum.colours(a).map(|light| light * V3x8::splat(power))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air(el: f32, haze: f32) -> Air {
        let e = el.to_radians();
        Air::new(v3(e.cos(), e.sin(), 0.0), V3::ONE, haze, V3::splat(0.3))
    }

    #[test]
    fn eight_are_put_side_by_side_and_taken_apart_again() {
        let all: [Gathered; LANES] = std::array::from_fn(|l| Gathered(std::array::from_fn(|i| (10 * l + i) as f32)));
        let side_by_side = Gathered::parts8(&all);
        assert_eq!(Gathered::eight(side_by_side).map(|g| g.0), all.map(|g| g.0));
        assert_eq!(side_by_side.map(|part| part.lane(3)), all[3].parts());
        assert_eq!(all[3].parts(), [v3(30.0, 31.0, 32.0), v3(33.0, 34.0, 35.0), v3(36.0, 37.0, 38.0)]);
    }

    /// Who looks along a line of sight that has been followed sees what it gathered.
    #[test]
    fn every_ring_is_found_where_it_lies() {
        let (a, x) = (air(20.0, 1.0), 17);
        for j in [30, 62, 66, 100] {
            let (e, turn) = (elevation(j, a.el), x as f32 / (AZ - 1) as f32 * PI);
            let (d, ring) = (v3(e.cos() * turn.cos(), e.sin(), e.cos() * turn.sin()), Ring::new(&a.day, e));
            let near = |got: V3, want: Gathered| {
                let want = a.seen(want.parts().map(V3x8::splat), V3x8::splat(d)).lane(0);
                assert!((got - want).len() < 1e-3 * want.len(), "{j}: {got:?} {want:?}");
            };
            near(a.sky(d), all_around(&ring.sky(), V3::ONE).flatten().nth(x).expect("as many as azimuths"));
            let ((gain, pass), (want, through)) = (a.between(d, 8.0), Before::new(&ring, V3::ONE).at(x, 0.0, 8.0));
            near(gain, want);
            assert!((pass - through).len() < 1e-4, "{j}: {pass:?} {through:?}");
        }
    }

    /// What the sun adds on the part of the way that it reaches is the same whether the
    /// way ends there or goes on in the shadow.
    #[test]
    fn the_sun_adds_nothing_in_the_shadow() {
        let (a, d) = (air(30.0, 1.0), v3(0.9, 0.1, 0.3).norm());
        let sunlit = |km: f32, lit: f32| a.shaded(d, km, lit).0 - a.shaded(d, km, 0.0).0;
        let (short, long) = (sunlit(6.0, 6.0), sunlit(20.0, 6.0));
        assert!((short - long).len() < 1e-3 * long.len() && long.luma() > 0.0, "{short:?} {long:?}");
        assert_eq!(a.shaded(d, 20.0, 20.0), a.between(d, 20.0));
        assert_eq!(a.shaded(d, 20.0, 6.0).1, a.between(d, 20.0).1);
    }

    /// Wherever the sun goes the sky goes with it, the same to its left and to its right.
    #[test]
    fn the_sky_turns_with_the_sun() {
        let way = |up: f32, around: f32| v3(up.cos() * around.cos(), up.sin(), up.cos() * around.sin());
        let [ahead, aside] = [0.0, 2.2].map(|turn| Air::new(way(0.35, turn), V3::ONE, 1.0, V3::splat(0.3)));
        for (up, around) in [(0.1, 0.4), (0.5, 1.6), (-0.3, 2.9)] {
            let seen = |air: &Air, around: f32| [air.sky(way(up, around)), air.between(way(up, around), 9.0).0];
            let want = seen(&ahead, around);
            for got in [2.2 + around, 2.2 - around].map(|around| seen(&aside, around)) {
                assert!((0..2).all(|k| (got[k] - want[k]).len() < 1e-4 * want[k].len()), "{up} {around}: {got:?} {want:?}");
            }
        }
    }

    /// By the moon everything is darker by as much as the moon itself.
    #[test]
    fn a_weaker_light_dims_everything() {
        let (to, moon) = (v3(0.6, 0.35, -0.7).norm(), v3(2e-6, 3e-6, 4e-6));
        let [day, night] = [V3::ONE, moon].map(|power| {
            let (a, d) = (Air::new(to, power, 1.0, V3::splat(0.3)), v3(0.9, 0.1, 0.3).norm());
            [a.direct, a.dome, a.sky(d), a.between(d, 9.0).0]
        });
        for (day, night) in day.into_iter().zip(night) {
            assert!((night - day * moon).len() < 1e-3 * night.len(), "{night:?} {day:?}");
        }
    }

    /// Below the horizon lies land, as bright as sun and sky make it.
    #[test]
    fn the_land_is_lit() {
        let (a, high) = (air(40.0, 1.0), 40f32.to_radians().sin());
        let (seen, want) = (a.sky(v3(0.1, -1.0, 0.1).norm()), (a.direct * high + a.dome) * (0.3 / PI));
        assert!((seen - want).len() < 0.02 * want.len(), "{seen:?} {want:?}");
    }

    /// The air before things waits for somebody to look, and does not depend on who
    /// looked where before.
    #[test]
    fn air_before_things_is_worked_out_on_demand() {
        let (a, b) = (air(20.0, 1.0), air(20.0, 1.0));
        let known = |a: &Air| a.before.iter().filter(|b| b.get().is_some()).count();
        let looks = [(v3(1.0, 0.1, 0.2).norm(), 3.0), (v3(-0.3, -0.2, 1.0).norm(), 40.0), (v3(0.1, 0.6, -1.0).norm(), 0.5)];
        assert_eq!(known(&a), 0);
        let mut there = looks.map(|(d, km)| a.between(d, km));
        // Every look lies between two elevations.
        assert_eq!(known(&a), 2 * looks.len());
        there.reverse();
        let back = [2, 1, 0].map(|k: usize| b.between(looks[k].0, looks[k].1));
        assert_eq!(there, back);
    }

    /// Levels that another model gives for an aerosol optical depth of 0.15 (sun
    /// and sky illuminance, zenith luminance).
    #[test]
    fn daylight_has_the_known_level() {
        for (el, sun, sky, zenith) in
            [(60.0, 98_500.0, 22_900.0, 6_070.0), (30.0, 79_700.0, 17_000.0, 2_050.0), (10.0, 32_600.0, 7_680.0, 948.0), (5.0, 10_200.0, 4_090.0, 579.0)]
        {
            let a = air(el, 1.5);
            let near = |x: f32, want: f32, what: &str| {
                assert!((x / want - 1.0).abs() < 0.2, "{what} at {el} degrees: {x} instead of {want}");
            };
            near(a.direct.luma(), sun, "sun");
            near(a.dome.luma(), sky, "sky");
            near(a.sky(V3::Y).luma(), zenith, "zenith");
        }
    }

    /// The light of the sky as random walks give it, some hundred thousand for
    /// every value: through the same round and coloured air, scattered as often as
    /// it takes. For a load of haze and a height of the sun, at an azimuth from the
    /// sun and an elevation; over land that reflects 18 percent. Within three
    /// degrees of a low sun ours is too bright, by a fifth at most.
    #[test]
    fn the_sky_is_that_of_an_exact_solution() {
        let known = [
            (1.0, 1.1, 0.0, 2.0, v3(53619.0, 11946.0, 0.0)),
            (1.0, 1.1, 0.0, 4.0, v3(23290.0, 7249.0, 724.0)),
            (1.0, 1.1, 90.0, 1.0, v3(523.0, 398.0, 422.0)),
            (1.0, 1.1, 30.0, 30.0, v3(738.0, 739.0, 954.0)),
            (1.0, 6.0, 0.0, 1.0, v3(72201.0, 37159.0, 10619.0)),
            (1.0, 6.0, 30.0, 4.0, v3(13419.0, 9232.0, 4779.0)),
            (1.0, 6.0, 180.0, 2.0, v3(3071.0, 2553.0, 2043.0)),
            (1.0, 24.0, 0.0, 1.0, v3(45778.0, 36625.0, 27051.0)),
            (1.0, 24.0, 180.0, 1.0, v3(5955.0, 5955.0, 6668.0)),
            (1.0, 24.0, 90.0, 60.0, v3(1002.0, 1587.0, 3096.0)),
            (1.0, 62.0, 0.0, 1.0, v3(12842.0, 12265.0, 12850.0)),
            (1.0, 62.0, 90.0, 8.0, v3(5217.0, 6799.0, 10039.0)),
            (1.0, 62.0, 180.0, 30.0, v3(1770.0, 2788.0, 5437.0)),
            (4.0, 1.1, 0.0, 2.0, v3(772.0, 409.0, 375.0)),
            (4.0, 1.1, 0.0, 4.0, v3(1667.0, 620.0, 382.0)),
            (4.0, 1.1, 90.0, 1.0, v3(230.0, 236.0, 305.0)),
            (4.0, 1.1, 30.0, 30.0, v3(712.0, 637.0, 796.0)),
            (4.0, 6.0, 0.0, 1.0, v3(12537.0, 5046.0, 1555.0)),
            (4.0, 6.0, 30.0, 4.0, v3(6229.0, 3320.0, 1644.0)),
            (4.0, 6.0, 180.0, 2.0, v3(1100.0, 974.0, 1086.0)),
            (4.0, 24.0, 0.0, 1.0, v3(39202.0, 28670.0, 18748.0)),
            (4.0, 24.0, 180.0, 1.0, v3(4484.0, 4135.0, 4165.0)),
            (4.0, 24.0, 90.0, 60.0, v3(2210.0, 2899.0, 4239.0)),
            (4.0, 62.0, 0.0, 1.0, v3(14742.0, 13372.0, 13434.0)),
            (4.0, 62.0, 90.0, 8.0, v3(8157.0, 8364.0, 9914.0)),
            (4.0, 62.0, 180.0, 30.0, v3(3569.0, 4517.0, 7117.0)),
        ];
        for (haze, el, off, up, want) in known {
            let sun = v3(f32::to_radians(el).cos(), f32::to_radians(el).sin(), 0.0);
            let ((s, c), (y, h)) = (f32::to_radians(off).sin_cos(), f32::to_radians(up).sin_cos());
            let way = v3(h * c, y, h * s);
            let seen = Air::new(sun, V3::ONE, haze, V3::splat(0.18)).sky(way);
            let worst = (seen - want).to_array().map(f32::abs).into_iter().fold(0.0, f32::max) / want.max_comp();
            let most = if way.dot(sun) > 3f32.to_radians().cos() { 0.2 } else { 0.1 };
            assert!(worst < most, "haze {haze}, sun {el}, {off} from it and {up} up: {seen:?} instead of {want:?}");
        }
    }

    #[test]
    fn distant_things_fade_into_the_sky_behind_them() {
        let a = air(20.0, 1.0);
        let d = v3(-0.6, 0.004, 0.8).norm();
        let (gain, pass) = a.between(d, 159.0);
        assert!((gain.luma() / a.sky(d).luma() - 1.0).abs() < 0.1, "{gain:?} {:?}", a.sky(d));
        assert!(pass.luma() < 0.05);
        let (gain, pass) = a.between(d, 0.01);
        assert!(gain.luma() < 0.01 * a.sky(d).luma() && pass.luma() > 0.99);
    }

    /// From a hill a town lies below the horizon, and there is as much air before it as
    /// before a tower that stands just as far away and reaches above it.
    #[test]
    fn the_air_goes_on_below_the_horizon() {
        let a = air(20.0, 1.0);
        for km in [1.0, 5.0, 20.0] {
            let [(gain, pass), (below, less)] = [0.002, -0.02].map(|y| a.between(v3(-0.6, y, 0.8).norm(), km));
            assert!((less.luma() / pass.luma() - 1.0).abs() < 0.04, "{km} km: {less:?} not {pass:?}");
            assert!((below.luma() / gain.luma() - 1.0).abs() < 0.12, "{km} km: {below:?} not {gain:?}");
        }
    }

    #[test]
    fn the_glow_around_the_sun_is_round() {
        // Wherever it stands between the directions of the tables.
        for turn in [0.0, 0.7, 1.4, 2.1f32] {
            let (e, a) = (35f32.to_radians(), turn.to_radians());
            let sun = v3(e.cos() * a.cos(), e.sin(), e.cos() * a.sin());
            let air = Air::new(sun, V3::ONE, 1.5, V3::splat(0.3));
            let side = v3(-a.sin(), 0.0, a.cos());
            let up = side.cross(sun);
            for off in [1.0, 2.5, 5.0f32] {
                // The mean of opposite places leaves out that the sky is
                // brighter further down.
                let pair = |k: usize| {
                    let (s, c) = (k as f32 / 4.0 * PI).sin_cos();
                    let to = (side * c + up * s) * off.to_radians().tan();
                    air.sky((sun + to).norm()).luma() + air.sky((sun - to).norm()).luma()
                };
                let around: Vec<f32> = (0..4).map(pair).collect();
                let (least, most) = around.iter().fold((f32::MAX, 0.0f32), |(l, m), &v| (l.min(v), m.max(v)));
                assert!(most < 1.05 * least, "{least} to {most} at {off} degrees");
            }
        }
    }

    #[test]
    fn twilight_dims_as_measured() {
        let e = air(-6.0, 1.5).dome.luma();
        assert!((1.0..8.0).contains(&e), "{e} lx with the sun 6 degrees down");
    }

    /// Vectorised `sky8`, azimuth-independent `pass`, and eight-wide `shaded8`
    /// match the scalar `sky`, `between` and `shaded` queries.
    #[test]
    fn vector_and_pass_lookups_match_scalar_air() {
        let a = air(14.0, 1.8);
        let dirs: [V3; LANES] = std::array::from_fn(|l| v3(-0.7 + 0.2 * l as f32, 0.03 + 0.1 * l as f32, -0.8 + 0.15 * l as f32).norm());
        let d8 = V3x8::from_lanes(|l| dirs[l]);
        let s8 = a.sky8(d8);
        for l in 0..LANES {
            let s1 = a.sky(dirs[l]);
            assert!((s8.lane(l) - s1).len() <= 1e-4 * s1.len() + 1e-4, "sky lane {l}: {:?} vs {s1:?}", s8.lane(l));
        }
        let km = Fx8::from_array([0.4, 2.5, 8.0, 18.0, 40.0, 90.0, 12.0, 5.0]);
        let lit = Fx8::from_array([0.4, 1.1, 0.0, 18.0, 12.5, 30.0, 4.0, 5.0]);
        let share = Fx8::from_array([1.0, 0.5, 0.0, 0.8, 0.3, 1.0, 0.0, 0.6]);
        let (g8, p8) = a.shaded8(d8, km, lit, share);
        for l in 0..LANES {
            let p1 = a.pass(dirs[l], km.lane(l));
            let b1 = a.between(dirs[l], km.lane(l)).1;
            assert!((p1 - b1).len() < 1e-6, "pass lane {l}: {p1:?} vs {b1:?}");
            if share.lane(l) > 0.0 {
                let (g1, t1) = a.shaded(dirs[l], km.lane(l), lit.lane(l));
                assert!((g8.lane(l) - g1).len() <= 1e-4 * g1.len() + 1e-4, "shaded gain {l}: {:?} vs {g1:?}", g8.lane(l));
                assert!((p8.lane(l) - t1).len() < 1e-6, "shaded thru {l}: {:?} vs {t1:?}", p8.lane(l));
            } else {
                assert_eq!(g8.lane(l), V3::ZERO);
                assert_eq!(p8.lane(l), V3::ONE);
            }
        }
    }

    /// The rough sky used for sketches stays close to the full one across day and twilight
    /// while keeping a much smaller elevation table.
    #[test]
    fn rough_air_matches_full_air() {
        for (el, haze) in [(-4.0f32, 1.2), (6.0, 1.5), (24.0, 1.0), (60.0, 2.5)] {
            let e = el.to_radians();
            let sun = v3(e.cos(), e.sin(), 0.0);
            let full = Air::new(sun, V3::ONE, haze, V3::splat(0.3));
            let rough = Air::rough(sun, V3::ONE, haze, V3::splat(0.3));
            assert!(rough.el < full.el / 2);
            assert_eq!(rough.direct, full.direct);
            assert!((rough.dome - full.dome).len() < 0.05 * full.dome.len(), "el {el}: {:?} vs {:?}", rough.dome, full.dome);
            for d in [V3::Y, v3(0.8, 0.2, 0.5).norm(), v3(-0.7, 0.15, 0.7).norm(), v3(0.3, -0.4, 0.8).norm()] {
                let (got, want) = (rough.sky(d), full.sky(d));
                assert!((got - want).len() < 0.06 * want.len().max(1e-3), "el {el} {d:?}: {got:?} vs {want:?}");
            }
        }
    }
}
