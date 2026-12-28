//! Clear air: light scattered by molecules and aerosol and swallowed by ozone in
//! a spherical atmosphere, solved once for one position of the sun.
//!
//! Two tables answer every question about a view ray from the ground: the
//! light the sky sends along it, and what the air in front of a distant
//! object adds and takes away. Both come from the same march, so a mountain
//! fades into exactly the sky behind it.
//!
//! Aerosol throws most of its light close around the sun, far closer than the
//! tables can tell apart. So what is scattered for the first time is kept by
//! itself, and which way it goes is worked out for every ray: the glow around
//! the sun is round. All light scattered more than once comes from [`column`].

mod column;
mod matter;

use column::Columns;
use em_base::{par, v3, Fx8, V3};
use matter::{colour, exit, phase_aerosol, phase_molecules, share, Light, Medium, Sunlight, GROUND};
use std::f32::consts::{FRAC_PI_2, PI};

/// Height of the eye above the ground, km.
const EYE: f64 = 0.002;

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
    /// Strength of the sun against the real one.
    power: V3,
    /// Sunlight at the ground, lux.
    pub direct: V3,
    /// Horizontal illuminance of the sky dome, lux.
    pub dome: V3,
    sky: Vec<Gathered>,
    /// Light gathered and light let through, up to each slice.
    gain: Vec<Gathered>,
    pass: Vec<V3>,
    /// All that is lost counts here, also what aerosol throws nearly straight on.
    clear: Medium,
}

/// Light gathered on the way through air: how much of the sun's own there is that
/// molecules and that aerosol have scattered, whichever way it goes, and what
/// comes to the eye after more turns than one.
#[derive(Copy, Clone)]
struct Gathered {
    molecules: V3,
    motes: V3,
    again: V3,
}

impl Gathered {
    const NONE: Gathered = Gathered { molecules: V3::ZERO, motes: V3::ZERO, again: V3::ZERO };

    fn mix(self, o: Gathered, t: f32) -> Gathered {
        Gathered { molecules: self.molecules.mix(o.molecules, t), motes: self.motes.mix(o.motes, t), again: self.again.mix(o.again, t) }
    }

    fn add(self, o: Gathered, k: f32) -> Gathered {
        Gathered { molecules: self.molecules + o.molecules * k, motes: self.motes + o.motes * k, again: self.again + o.again * k }
    }

    fn scaled(self, k: V3) -> Gathered {
        Gathered { molecules: self.molecules * k, motes: self.motes * k, again: self.again * k }
    }

    /// As seen at the cosine `c` to the sun.
    fn seen(self, c: f32) -> V3 {
        self.molecules * phase_molecules(c) + self.motes * phase_aerosol(c) + self.again
    }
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
        let air = Medium::new(haze, ground, column::straight());
        let clear = Medium::new(haze, ground, 0.0);
        let light = Sunlight::new(&air);
        let columns = Columns::new(&air, &light, sun.y.clamp(-1.0, 1.0).asin());
        let rays = par::map(AZ * EL, |i| {
            let az = i as f32 % AZ as f32 / (AZ - 1) as f32 * PI;
            march(&air, &light, &columns, sun.y, az, elevation((i / AZ) as f32 / (EL - 1) as f32))
        });
        let h = (sun.x * sun.x + sun.z * sun.z).sqrt().max(1e-6);
        let mut out = Air {
            sun,
            ahead: (sun.x / h, sun.z / h),
            power,
            direct: V3::ZERO,
            dome: V3::ZERO,
            sky: rays.iter().map(|r| r.sky.scaled(power)).collect(),
            gain: rays.iter().flat_map(|r| r.gain).map(|g| g.scaled(power)).collect(),
            pass: rays.iter().flat_map(|r| r.pass).collect(),
            clear,
        };
        out.direct = out.beam(0.0);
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
        (Gathered { again: all.again, ..near }.seen(d.dot(self.sun)), pass)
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
        colour(self.clear.sunlight(km, self.sun.y)) * self.power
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

/// Integrate the light along one view ray from the eye, `az` from the sun and
/// `el` above the horizon.
fn march(air: &Medium, sunlight: &Sunlight, columns: &Columns, sun_y: f32, az: f32, el: f32) -> Ray {
    let eye = GROUND + EYE;
    let mu = (el as f64).sin();
    let (len, hit) = exit(eye, mu);
    let sun_h = (1.0 - sun_y * sun_y).max(0.0).sqrt();
    let c = mu as f32 * sun_y + el.cos() * sun_h * az.cos();
    let mut out = Ray { sky: Gathered::NONE, gain: [Gathered::NONE; SLICES], pass: [V3::ONE; SLICES] };
    let seen = |sum: &[Light; 3]| {
        let [molecules, motes, again] = sum.map(colour);
        Gathered { molecules, motes, again }
    };
    // Height, and cosines of the zenith angles of the ray and of the sun. From a hill
    // or a tower one sees much further below the horizon than from here: where this ray
    // meets the ground the air goes on along it.
    let place = |s: f64| {
        let (from, mu, s) = if hit && s > len { (GROUND, 0.0, s - len) } else { (eye, mu, s) };
        let r = (from * from + s * s + 2.0 * from * mu * s).sqrt();
        let sun = ((from + s * mu) * sun_y as f64 + s * (1.0 - mu * mu).max(0.0).sqrt() * (sun_h * az.cos()) as f64) / r;
        (((r - GROUND) as f32).max(0.0), ((from * mu + s) / r) as f32, sun as f32)
    };
    // By molecules, by aerosol and again; and what gets through up to there.
    let step = |(sum, left): &mut ([Light; 3], Light), from: f64, to: f64| {
        let (alt, up, sun) = place(0.5 * (from + to));
        let across = ((1.0 - up * up) * (1.0 - sun * sun)).max(1e-12).sqrt();
        let turn = ((c - up * sun) / across).clamp(-1.0, 1.0).acos();
        let m = air.at(alt);
        let light = sunlight.at(alt, sun) / m.lost;
        let keep = (m.lost * -(to - from) as f32).exp();
        let met = *left * keep.inv();
        sum[0] += m.molecules * light * met;
        sum[1] += m.aerosol * light * met;
        sum[2] += columns.again(alt, up, turn, sun) * met;
        *left = *left * keep;
    };
    // Finer steps close to the eye, where the air is dense.
    let near = len.min(REACH as f64);
    let at = |i: usize| (i as f64 / STEPS as f64).powi(2) * REACH as f64;
    // Before a thing, and before the sky or the ground.
    let mut thing = ([Fx8::zero(); 3], Fx8::one());
    let mut sky = thing;
    for i in 0..STEPS {
        let (a, b) = (at(i).min(near), at(i + 1).min(near));
        if b > a {
            step(&mut sky, a, b);
        }
        if hit {
            step(&mut thing, at(i), at(i + 1));
        } else {
            thing = sky;
        }
        if (i + 1) % KEEP == 0 {
            (out.gain[i / KEEP], out.pass[i / KEEP]) = (seen(&thing.0), share(thing.1));
        }
    }
    for i in 0..STEPS {
        let at = |i: usize| near + (len - near) * (i as f64 / STEPS as f64).powi(2);
        if len > near {
            step(&mut sky, at(i), at(i + 1));
        }
    }
    let (mut sum, left) = sky;
    if hit {
        sum[2] += left * columns.ground(place(len).2);
    }
    out.sky = seen(&sum);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air(el: f32, haze: f32) -> Air {
        let e = el.to_radians();
        Air::new(v3(e.cos(), e.sin(), 0.0), V3::ONE, haze, V3::splat(0.3))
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
}
