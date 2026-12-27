//! Clear air: Rayleigh scattering, aerosol and ozone in a spherical
//! atmosphere (Hillaire 2020), solved once for one position of the sun.
//!
//! Two tables answer every question about a view ray from the ground: the
//! light the sky sends along it, and what the air in front of a distant
//! object adds and takes away. Both come from the same march, so a mountain
//! fades into exactly the sky behind it.
//!
//! Aerosol throws most of its light close around the sun, far closer than the
//! tables can tell apart. So what it scatters is kept by itself, and which way
//! it goes is worked out for every ray: the glow around the sun is round.

use em_base::{par, v3, V3};
use std::f32::consts::{FRAC_PI_2, PI};

/// Kilometres. Positions are doubles: a metre of eye height matters against
/// the radius of the earth.
const GROUND: f64 = 6360.0;
const TOP: f64 = 6460.0;
/// Height of the eye above the ground.
const EYE: f64 = 0.002;

/// Scattering and absorption per kilometre at 680, 550 and 440 nm. Ozone
/// absorbs most around 600 nm, still inside the red channel; without that the
/// blue hour would be violet.
const RAYLEIGH: V3 = v3(5.802e-3, 13.558e-3, 33.1e-3);
const OZONE: V3 = v3(2.3e-3, 1.881e-3, 0.085e-3);
/// Aerosol extinction of a clear day (optical depth 0.1 at 550 nm in a layer
/// of 1.2 km scale height, falling with wavelength to the power 1.3), and the
/// part of it that is scattering.
const AEROSOL: V3 = v3(0.0633, 0.0833, 0.1113);
const AEROSOL_WHITE: f32 = 0.93;

/// Solar spectrum times the eye's response: linear Rec.709 light for a solved
/// value of 1, for the direct beam (lux) and for scattered light (Bruneton).
const BEAM: V3 = v3(144_816.0, 129_432.0, 127_137.0);
const GLOW: V3 = v3(169_483.0, 131_923.0, 124_904.0);

/// Azimuths from the sun to the anti-sun, elevations, and distances.
const AZ: usize = 64;
const EL: usize = 128;
const STEPS: usize = 40;
/// Every `KEEP`-th step of the march is kept as a distance slice.
const KEEP: usize = 2;
const SLICES: usize = STEPS / KEEP;
/// Kilometres up to which the slices reach; further steps only feed the sky.
const REACH: f32 = 160.0;

pub struct Air {
    sun: V3,
    /// Horizontal direction of the sun.
    ahead: (f32, f32),
    /// Sunlight above the atmosphere and at the ground, lux.
    beam: V3,
    pub direct: V3,
    /// Horizontal illuminance of the sky dome, lux.
    pub dome: V3,
    sky: Vec<Gathered>,
    /// Light gathered and light let through, up to each slice.
    gain: Vec<Gathered>,
    pass: Vec<V3>,
    trans: Table,
}

/// Share of what does not come from aerosol that the sun sends straight, rather
/// than by way of other air.
const DIRECT: f32 = 0.5;

/// Light gathered on the way through air: what comes to the eye, but for that
/// of the sun that aerosol has scattered once; and how much of that there is,
/// whichever way it goes.
#[derive(Copy, Clone)]
struct Gathered {
    even: V3,
    motes: V3,
}

impl Gathered {
    const NONE: Gathered = Gathered { even: V3::ZERO, motes: V3::ZERO };

    fn mix(self, o: Gathered, t: f32) -> Gathered {
        Gathered { even: self.even.mix(o.even, t), motes: self.motes.mix(o.motes, t) }
    }

    fn add(self, o: Gathered, k: f32) -> Gathered {
        Gathered { even: self.even + o.even * k, motes: self.motes + o.motes * k }
    }

    /// As seen at the cosine `c` to the sun.
    fn seen(self, c: f32) -> V3 {
        self.even + self.motes * phase_aerosol(c)
    }
}

/// Local optical properties: scattering by molecules, by aerosol, extinction.
struct Matter {
    rayleigh: V3,
    aerosol: V3,
    extinct: V3,
}

struct Medium {
    haze: f32,
    ground: V3,
}

impl Medium {
    fn at(&self, alt: f32) -> Matter {
        let a = AEROSOL * ((-alt / 1.2).exp() * self.haze);
        let rayleigh = RAYLEIGH * (-alt / 8.0).exp();
        let ozone = OZONE * (1.0 - (alt - 25.0).abs() / 15.0).max(0.0);
        Matter { rayleigh, aerosol: a * AEROSOL_WHITE, extinct: rayleigh + a + ozone }
    }

    fn transmittance(&self, r: f64, mu: f64) -> V3 {
        let (len, hit) = exit(r, mu);
        if hit {
            return V3::ZERO;
        }
        let n = 60;
        let dt = len / n as f64;
        let mut tau = V3::ZERO;
        for i in 0..n {
            let t = (i as f64 + 0.5) * dt;
            tau += self.at(altitude(r, mu, t)).extinct * dt as f32;
        }
        tau.map(|t| (-t).exp())
    }
}

/// Distance along a ray to the ground or, failing that, to the end of the air.
fn exit(r: f64, mu: f64) -> (f64, bool) {
    let b = r * mu;
    let g = b * b - r * r + GROUND * GROUND;
    if mu < 0.0 && g > 0.0 {
        return ((-b - g.sqrt()).max(0.0), true);
    }
    (-b + (b * b - r * r + TOP * TOP).max(0.0).sqrt(), false)
}

fn altitude(r: f64, mu: f64, t: f64) -> f32 {
    ((r * r + t * t + 2.0 * r * mu * t).sqrt() - GROUND) as f32
}

/// Bilinear table over altitude and the cosine of the sun's zenith angle,
/// with resolution spent near the ground and the horizon.
struct Table {
    n: usize,
    v: Vec<V3>,
}

impl Table {
    fn build(n: usize, f: impl Fn(f64, f64) -> V3 + Sync) -> Table {
        let v = par::map(n * n, |i| {
            let (a, m) = ((i / n) as f64 / (n - 1) as f64, (i % n) as f64 / (n - 1) as f64 * 2.0 - 1.0);
            f(GROUND + 1e-4 + a * a * (TOP - GROUND - 0.01), m * m.abs())
        });
        Table { n, v }
    }
    fn get(&self, alt: f32, mu: f32) -> V3 {
        let k = (self.n - 1) as f32;
        let a = (alt / (TOP - GROUND) as f32).clamp(0.0, 1.0).sqrt() * k;
        let m = (mu.abs().sqrt().copysign(mu) + 1.0) * 0.5 * k;
        let (i, j) = ((a as usize).min(self.n - 2), (m as usize).min(self.n - 2));
        let (fa, fm) = (a - i as f32, m - j as f32);
        let g = |i: usize, j: usize| self.v[i * self.n + j];
        g(i, j).mix(g(i, j + 1), fm).mix(g(i + 1, j).mix(g(i + 1, j + 1), fm), fa)
    }
}

fn phase_rayleigh(c: f32) -> f32 {
    3.0 / (16.0 * PI) * (1.0 + c * c)
}

/// Cornette-Shanks lobes: the bulk of the aerosol, and the few large grains
/// that make the glow close to the sun.
fn phase_aerosol(c: f32) -> f32 {
    let lobe = |g: f32| {
        let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
        k * (1.0 + c * c) / (1.0 + g * g - 2.0 * g * c).powf(1.5)
    };
    0.88 * lobe(0.72) + 0.12 * lobe(0.94)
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
    pub fn new(sun: V3, power: V3, haze: f32, ground: V3) -> Air {
        let air = Medium { haze: haze.max(0.0), ground };
        let trans = Table::build(96, |r, mu| air.transmittance(r, mu));
        // Light scattered twice or more is taken as even in all directions;
        // the infinite series sums to 1 / (1 - f).
        let multi = Table::build(24, |r, mu| scattered_again(&air, &trans, r, mu));
        let rays = par::map(AZ * EL, |i| {
            let az = i as f32 % AZ as f32 / (AZ - 1) as f32 * PI;
            march(&air, &trans, &multi, sun.y, az, elevation((i / AZ) as f32 / (EL - 1) as f32))
        });
        let h = (sun.x * sun.x + sun.z * sun.z).sqrt().max(1e-6);
        let mut out = Air {
            sun,
            ahead: (sun.x / h, sun.z / h),
            beam: BEAM * power,
            direct: trans.get(0.0, sun.y) * BEAM * power,
            dome: V3::ZERO,
            sky: rays.iter().map(|r| r.sky).collect(),
            gain: rays.iter().flat_map(|r| r.gain).collect(),
            pass: rays.iter().flat_map(|r| r.pass).collect(),
            trans,
        };
        // The model keeps too much light in deep twilight: 13 lx where 3.4
        // are measured with the sun 6 degrees down.
        let dim = 10f32.powf(0.1 * sun.y.asin().to_degrees().min(0.0));
        out.sky.iter_mut().chain(&mut out.gain).for_each(|g| *g = Gathered { even: g.even * power * dim, motes: g.motes * power * dim });
        let n = 512;
        out.dome = (0..n)
            .map(|k| spiral(k, 2 * n))
            .fold(V3::ZERO, |s, d| s + out.sky(d) * (d.y * 2.0 * PI / n as f32));
        out
    }

    /// Four table cells around a direction and their weights. Along the
    /// azimuth the tables are mirrored at the sun's meridian.
    fn cells(&self, d: V3) -> [(usize, f32); 4] {
        let az = (d.x * self.ahead.0 + d.z * self.ahead.1).atan2(d.x * self.ahead.1 - d.z * self.ahead.0);
        let az = (FRAC_PI_2 - az).abs();
        let az = if az > PI { 2.0 * PI - az } else { az };
        let el = d.y.clamp(-1.0, 1.0).asin() / FRAC_PI_2;
        let (x, y) = (az / PI * (AZ - 1) as f32, (el.abs().sqrt().copysign(el) + 1.0) * 0.5 * (EL - 1) as f32);
        let (i, j) = ((x as usize).min(AZ - 2), (y as usize).min(EL - 2));
        let (fx, fy) = (x - i as f32, y - j as f32);
        let c = j * AZ + i;
        [(c, (1.0 - fx) * (1.0 - fy)), (c + 1, fx * (1.0 - fy)), (c + AZ, (1.0 - fx) * fy), (c + AZ + 1, fx * fy)]
    }

    /// Radiance of the clear sky in direction `d`, without the sun's disc.
    pub fn sky(&self, d: V3) -> V3 {
        self.cells(d).iter().fold(Gathered::NONE, |s, &(c, w)| s.add(self.sky[c], w)).seen(d.dot(self.sun))
    }

    /// What the air between the eye and a point `km` away along `d` adds, and
    /// the share of the light from there that it lets through.
    pub fn between(&self, d: V3, km: f32) -> (V3, V3) {
        let (gain, pass) = self.gathered(d, km);
        (gain.seen(d.dot(self.sun)), pass)
    }

    /// The same where only the first `lit` km lie in the sun and the rest in
    /// the shadow of what stands there.
    pub fn shaded(&self, d: V3, km: f32, lit: f32) -> (V3, V3) {
        let ((all, pass), (near, _)) = (self.gathered(d, km), self.gathered(d, lit));
        let gain = Gathered { even: all.even.mix(near.even, DIRECT), motes: near.motes };
        (gain.seen(d.dot(self.sun)), pass)
    }

    fn gathered(&self, d: V3, km: f32) -> (Gathered, V3) {
        let s = (km / REACH).clamp(0.0, 1.0).sqrt() * SLICES as f32;
        let k = (s as usize).min(SLICES - 1);
        // Little air adds light in proportion to its length.
        let f = if k == 0 { s * s } else { s - k as f32 };
        let (mut gain, mut pass) = (Gathered::NONE, V3::ZERO);
        for (c, w) in self.cells(d) {
            let i = c * SLICES + k;
            let before = if k == 0 { (Gathered::NONE, V3::ONE) } else { (self.gain[i - 1], self.pass[i - 1]) };
            gain = gain.add(before.0.mix(self.gain[i], f), w);
            pass += before.1.mix(self.pass[i], f) * w;
        }
        (gain, pass)
    }

    /// Sunlight arriving at height `km` above the ground, lux.
    pub fn beam(&self, km: f32) -> V3 {
        self.trans.get(km, self.sun.y) * self.beam
    }
}

/// Elevation of table coordinate `t` in [0, 1], crowded at the horizon.
fn elevation(t: f32) -> f32 {
    let s = t * 2.0 - 1.0;
    s * s.abs() * FRAC_PI_2
}

struct Ray {
    sky: Gathered,
    gain: [Gathered; SLICES],
    pass: [V3; SLICES],
}

/// Integrate the light along one view ray from the eye.
fn march(air: &Medium, trans: &Table, multi: &Table, sun_y: f32, az: f32, el: f32) -> Ray {
    let eye = GROUND + EYE;
    let mu = (el as f64).sin();
    let (len, hit) = exit(eye, mu);
    let sun_h = (1.0 - sun_y * sun_y).max(0.0).sqrt();
    let c = mu as f32 * sun_y + el.cos() * sun_h * az.cos();
    let pr = phase_rayleigh(c);
    let mut out = Ray { sky: Gathered::NONE, gain: [Gathered::NONE; SLICES], pass: [V3::ONE; SLICES] };
    let (mut sum, mut t) = (Gathered::NONE, V3::ONE);
    let step = |sum: &mut Gathered, t: &mut V3, from: f64, to: f64| {
        let mid = 0.5 * (from + to);
        let r = (eye * eye + mid * mid + 2.0 * eye * mu * mid).sqrt();
        let alt = (r - GROUND) as f32;
        // Cosine of the sun's zenith angle at that point.
        let mu_s = ((eye + mid * mu) * sun_y as f64 + mid * (el as f64).cos() * (sun_h * az.cos()) as f64) / r;
        let m = air.at(alt.max(0.0));
        let sun = trans.get(alt, mu_s as f32);
        let even = m.rayleigh * pr * sun + (m.rayleigh + m.aerosol) * multi.get(alt, mu_s as f32);
        let keep = m.extinct.map(|e| (-e * (to - from) as f32).exp());
        let seen = *t * GLOW * (V3::ONE - keep) / m.extinct;
        *sum = Gathered { even: sum.even + even * seen, motes: sum.motes + m.aerosol * sun * seen };
        *t = *t * keep;
    };
    // Finer steps close to the eye, where the air is dense.
    let near = len.min(REACH as f64);
    let at = |i: usize| (i as f64 / STEPS as f64).powi(2) * REACH as f64;
    for i in 0..STEPS {
        let (a, b) = (at(i).min(near), at(i + 1).min(near));
        if b > a {
            step(&mut sum, &mut t, a, b);
        }
        if (i + 1) % KEEP == 0 {
            (out.gain[i / KEEP], out.pass[i / KEEP]) = (sum, t);
        }
    }
    for i in 0..STEPS {
        let at = |i: usize| near + (len - near) * (i as f64 / STEPS as f64).powi(2);
        if len > near {
            step(&mut sum, &mut t, at(i), at(i + 1));
        }
    }
    if hit {
        let lit = trans.get(0.0, sun_y) * (sun_y.max(0.0) / PI) + multi.get(0.0, sun_y);
        sum.even += t * GLOW * air.ground * lit;
    }
    out.sky = sum;
    out
}

fn scattered_again(air: &Medium, trans: &Table, r: f64, mu: f64) -> V3 {
    let (mut light, mut again) = (V3::ZERO, V3::ZERO);
    let (dirs, n) = (64, 20);
    let sun = ((1.0 - mu * mu).max(0.0).sqrt(), mu);
    for k in 0..dirs {
        let d = spiral(k, dirs);
        let (len, hit) = exit(r, d.y as f64);
        let dt = len / n as f64;
        let mut t = V3::ONE;
        let sun_at = |s: f64| {
            let (x, y, z) = (d.x as f64 * s, r + d.y as f64 * s, d.z as f64 * s);
            ((x * sun.0 + y * sun.1) / (x * x + y * y + z * z).sqrt()) as f32
        };
        for i in 0..n {
            let s = (i as f64 + 0.5) * dt;
            let alt = altitude(r, d.y as f64, s);
            let m = air.at(alt);
            let keep = m.extinct.map(|e| (-e * dt as f32).exp());
            let gain = t * (m.rayleigh + m.aerosol) * (V3::ONE - keep) / m.extinct;
            light += gain * trans.get(alt, sun_at(s)) * (1.0 / (4.0 * PI));
            again += gain;
            t = t * keep;
        }
        if hit {
            let mu = sun_at(len);
            light += t * trans.get(0.0, mu) * air.ground * (mu.max(0.0) / PI);
        }
    }
    let k = 1.0 / dirs as f32;
    light * k / (V3::ONE - (again * k).min(V3::splat(0.99)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air(el: f32, haze: f32) -> Air {
        let e = el.to_radians();
        Air::new(v3(e.cos(), e.sin(), 0.0), V3::ONE, haze, V3::splat(0.3))
    }

    /// Reference values solved independently for an aerosol optical depth of
    /// 0.15 (sun and sky illuminance, zenith luminance).
    #[test]
    fn daylight_has_the_measured_level_and_colour() {
        for (el, sun, sky, zenith) in
            [(60.0, 98_500.0, 22_900.0, 6_070.0), (30.0, 79_700.0, 17_000.0, 2_050.0), (10.0, 32_600.0, 7_680.0, 948.0), (5.0, 10_200.0, 4_090.0, 579.0)]
        {
            let a = air(el, 1.5);
            let near = |x: f32, want: f32, tol: f32, what: &str| {
                assert!((x / want - 1.0).abs() < tol, "{what} at {el} degrees: {x} instead of {want}");
            };
            near(a.direct.luma(), sun, 0.12, "sun");
            near(a.dome.luma(), sky, 0.12, "sky");
            near(a.sky(V3::Y).luma(), zenith, 0.3, "zenith");
        }
        let low = air(5.0, 1.5).direct;
        assert!(low.x > 15.0 * low.z, "{low:?}");
        let blue = air(45.0, 1.0).sky(v3(-0.5, 0.8, 0.0).norm());
        assert!(blue.z > 2.0 * blue.x, "{blue:?}");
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
}
