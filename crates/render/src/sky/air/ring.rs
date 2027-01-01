//! Lines of sight that rise equally steeply, from the sun's side around to the
//! other: a ring of them. How high they get, how much air they meet and how much
//! light comes through it is the same for all, so it is worked out once. Only the
//! sun stands differently for each.

use super::column::{self, Columns};
use super::matter::{colours, exit, Light, Medium, Sunlight, GROUND};
use em_base::{Fx8, V3x8, LANES, V3};
use std::f32::consts::PI;

/// Height of the eye above the ground, km.
const EYE: f64 = 0.002;
/// Azimuths from the sun to the anti-sun.
pub const AROUND: usize = 64;
/// Steps up to `REACH`, and as many beyond it.
pub const STEPS: usize = 40;
const ROUGH_STEPS: usize = 16;
/// Kilometres up to which the light before things is known; further steps only feed
/// the sky.
pub const REACH: f64 = 160.0;

/// A number and a light for every azimuth.
pub type Round = [Fx8; AROUND / LANES];
type Lights = [Light; AROUND];

/// Between which two of `n` places in a row each `x` lies: the number of the first,
/// and how far on it is.
#[inline(always)]
pub fn cell(x: Fx8, n: usize) -> ([u32; LANES], Fx8) {
    let i = x.clamp(0.0, (n - 2) as f32).floor();
    (i.to_int().to_array().map(|i| i as u32), x - i)
}

/// All that is the same for every line of sight of a day.
pub struct Day {
    air: Medium,
    sunlight: Sunlight,
    columns: Columns,
    /// Sine and cosine of the sun's elevation.
    sun: [f64; 2],
    /// Cosines of the azimuths.
    around: Round,
    /// Integration steps used along sky rings.
    steps: usize,
}

impl Day {
    /// `sun` is the sine of its elevation.
    pub fn new(sun: f32, haze: f32, ground: V3) -> Day {
        Day::build(sun, haze, ground, false)
    }

    /// A coarser solution for a sketch.
    pub fn rough(sun: f32, haze: f32, ground: V3) -> Day {
        Day::build(sun, haze, ground, true)
    }

    fn build(sun: f32, haze: f32, ground: V3, roughly: bool) -> Day {
        let air = Medium::new(haze, ground, column::straight());
        let el = sun.clamp(-1.0, 1.0).asin();
        let sunlight = if roughly { Sunlight::rough(&air, el) } else { Sunlight::new(&air, el) };
        let columns = if roughly { Columns::rough(&air, &sunlight, el) } else { Columns::new(&air, &sunlight, el) };
        let turn = |i: usize| (i as f32 / (AROUND - 1) as f32 * PI).cos();
        let around = std::array::from_fn(|k| Fx8::from_array(std::array::from_fn(|l| turn(k * LANES + l))));
        let high = sun as f64;
        Day {
            air,
            sunlight,
            columns,
            sun: [high, (1.0 - high * high).max(0.0).sqrt()],
            around,
            steps: if roughly { ROUGH_STEPS } else { STEPS },
        }
    }
}

/// Light gathered on the way through air: how much of the sun's own there is that
/// molecules and that aerosol have scattered, whichever way it goes, and what
/// comes to the eye after more turns than one; and what gets through up to there.
pub struct Gains {
    by: [Lights; 3],
    pub left: Light,
}

/// A place on the way of every line of sight in a ring.
pub struct Place {
    /// Kilometres above the ground.
    pub alt: f32,
    /// Cosine of the angle between the line of sight and the zenith there.
    pub up: f32,
    /// Sine of the sun's elevation there, and by how many radians it stands higher
    /// than for the eye.
    pub sun: Round,
    pub rise: Round,
    /// Cosine of the azimuth between the line of sight and the sun.
    pub turn: Round,
}

impl Gains {
    fn none() -> Gains {
        Gains { by: [[Fx8::zero(); AROUND]; 3], left: Fx8::one() }
    }

    /// The three of them as colours at eight azimuths, from the `a`-th on.
    #[inline(always)]
    pub fn colours(&self, a: usize) -> [V3x8; 3] {
        self.by.each_ref().map(|by| colours(by[a..].first_chunk().expect("eight at a time")))
    }
}

pub struct Ring<'a> {
    day: &'a Day,
    /// Sine and cosine of the elevation.
    way: [f64; 2],
    /// How far it is to the ground, or else to the end of the air.
    len: f64,
    hit: bool,
}

impl Ring<'_> {
    pub fn new(day: &Day, el: f32) -> Ring<'_> {
        let mu = (el as f64).sin();
        let (len, hit) = exit(GROUND + EYE, mu);
        Ring { day, way: [mu, (el as f64).cos()], len, hit }
    }

    /// Where the lines of sight are after `s` km. From a hill or a tower one sees much
    /// further below the horizon than from here: where they meet the ground the air
    /// goes on along it.
    fn place(&self, s: f64) -> Place {
        let (from, mu, s) = if self.hit && s > self.len { (GROUND, 0.0, s - self.len) } else { (GROUND + EYE, self.way[0], s) };
        let r = (from * from + s * s + 2.0 * from * mu * s).sqrt();
        let up = (from * mu + s) / r;
        let [high, flat] = self.day.sun;
        // Sine and cosine of the angle between the plumb lines here and there. It is
        // small, the sun stands nearly as for the eye, and it is the difference that
        // counts: so that is worked out without taking one large number from another.
        let (sin, cos) = (s * (1.0 - mu * mu).max(0.0).sqrt() / r, (from + s * mu) / r);
        let (sinks, turns) = ((-high * sin * sin / (1.0 + cos)) as f32, (flat * sin) as f32);
        let more = self.day.around.map(|c| c.mul_add(Fx8::splat(turns), Fx8::splat(sinks)));
        let (high, flat) = (high as f32, flat as f32);
        let sun = more.map(|more| more + high);
        let level: Round = std::array::from_fn(|k| (sun[k] + high).mul_add(-more[k], Fx8::splat(flat * flat)).max(Fx8::splat(1e-12)).sqrt());
        let rise = std::array::from_fn(|k| small_asin(more[k] * ((sun[k] + high) * high / (level[k] + flat) + flat)));
        // The angle to the sun stays as it is. What of it is not a matter of height is
        // one of azimuth.
        let (same, turns) = (self.way[0] as f32 * high, self.way[1] as f32 * flat);
        let steep = (1.0 - up * up).max(1e-12).sqrt().recip() as f32;
        let turn = std::array::from_fn(|k| (self.day.around[k].mul_add(Fx8::splat(turns), Fx8::splat(same)) - sun[k] * up as f32) * steep / level[k]);
        Place { alt: ((r - GROUND) as f32).max(0.0), up: up as f32, sun, rise, turn }
    }

    fn step(&self, sum: &mut Gains, from: f64, to: f64) {
        let at = self.place(0.5 * (from + to));
        let m = self.day.air.at(at.alt);
        let keep = (m.lost * -(to - from) as f32).exp();
        let met = sum.left * keep.inv();
        let (molecules, motes) = (m.molecules / m.lost * met, m.aerosol / m.lost * met);
        let [by_molecules, by_motes, again] = &mut sum.by;
        self.day.sunlight.around(&at, |i, light| {
            by_molecules[i] = light.mul_add(molecules, by_molecules[i]);
            by_motes[i] = light.mul_add(motes, by_motes[i]);
        });
        self.day.columns.around(&at, |i, light| again[i] = light.mul_add(met, again[i]));
        sum.left = sum.left * keep;
    }

    /// Go from the eye up to `end` km, in finer steps close to it, where the air is
    /// dense; after each step somebody looks at what there is so far.
    fn near(&self, end: f64, steps: usize, mut look: impl FnMut(usize, &Gains)) -> Gains {
        let mut sum = Gains::none();
        let at = |i: usize| (square(i, steps) * REACH).min(end);
        for i in 0..steps {
            if at(i + 1) > at(i) {
                self.step(&mut sum, at(i), at(i + 1));
            }
            look(i, &sum);
        }
        sum
    }

    /// Light from the sky, or else from the ground and the air before it.
    pub fn sky(&self) -> Gains {
        let steps = self.day.steps;
        let near = self.len.min(REACH);
        let mut sum = self.near(near, steps, |_, _| ());
        if self.len > near {
            let at = |i: usize| near + (self.len - near) * square(i, steps);
            (0..steps).for_each(|i| self.step(&mut sum, at(i), at(i + 1)));
        }
        if self.hit {
            let (left, again) = (sum.left, &mut sum.by[2]);
            self.day.columns.ground(&self.place(self.len), |i, light| again[i] = light.mul_add(left, again[i]));
        }
        sum
    }

    /// What the air before things adds and lets through, up to every step.
    pub fn things(&self, look: impl FnMut(usize, &Gains)) {
        self.near(if self.hit { REACH } else { self.len.min(REACH) }, STEPS, look);
    }
}

/// The angle of a sine that is small, a fifth at most.
#[inline(always)]
fn small_asin(x: Fx8) -> Fx8 {
    let x2 = x * x;
    x.mul_add(x2 * x2.mul_add(Fx8::splat(3.0 / 40.0), Fx8::splat(1.0 / 6.0)), x)
}

/// Share of the way after so many steps.
fn square(i: usize, steps: usize) -> f64 {
    (i as f64 / steps as f64).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    /// The steps lead to the end of the air: there is as much light left as of a star's
    /// that comes in from there.
    #[test]
    fn the_way_ends_where_the_air_does() {
        let day = Day::new(0.3, 1.0, V3::ZERO);
        for el in [0.01f32, 0.1, 1.2] {
            let left = [Ring::new(&day, el).sky().left, day.air.sunlight(EYE as f32, el.sin())];
            let [got, want] = left.map(|left| left.to_array().map(f32::ln));
            assert!(got.iter().zip(want).all(|(got, want)| (got / want - 1.0).abs() < 0.01), "{el}: {got:?} {want:?}");
        }
    }

    /// At dusk the land ahead, towards the sun, has more light than the land behind, even
    /// a few kilometres away.
    #[test]
    fn dusk_comes_later_to_the_land_ahead() {
        let day = Day::new(-0.1, 1.0, V3::splat(0.3));
        let ring = Ring::new(&day, -0.0009);
        let (all, air) = (ring.sky(), ring.near(ring.len, STEPS, |_, _| ()));
        let [ahead, behind] = [0, AROUND - 1].map(|a| all.by[2][a] - air.by[2][a]);
        assert!(ahead.gt(behind * 1.02).all() && behind.gt(Fx8::zero()).all(), "{ahead:?} {behind:?}");
    }

    /// What a place is like, against points and directions in space: also with the sun
    /// right overhead, for the eye or for the place.
    #[test]
    fn the_sun_stands_where_space_puts_it() {
        let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
        let far = 600.0;
        let overhead = FRAC_PI_2 - (far / (GROUND + EYE)).atan();
        for (high, el) in [(-0.14, 0.0), (0.02, 0.01), (0.2, -0.0004), (0.7, 0.3), (overhead, 0.0), (FRAC_PI_2, 1.2)] {
            let day = Day::new(high.sin() as f32, 1.0, V3::ZERO);
            let (ring, sun) = (Ring::new(&day, el), [day.sun[1], day.sun[0], 0.0]);
            for s in [0.001, 0.5, 4.0, 90.0, far].into_iter().filter(|s| *s < ring.len) {
                let place = ring.place(s);
                for a in 0..AROUND {
                    let (sin, cos) = (a as f64 / (AROUND - 1) as f64 * PI).sin_cos();
                    let way = [ring.way[1] * cos, ring.way[0], ring.way[1] * sin];
                    let at = [way[0] * s, way[1] * s + GROUND + EYE, way[2] * s];
                    let r = dot(at, at).sqrt();
                    let plumb = at.map(|x| x / r);
                    let (up, there) = (dot(way, plumb), dot(sun, plumb));
                    let turn = (dot(way, sun) - up * there) / ((1.0 - up * up) * (1.0 - there * there)).sqrt();
                    let of = |round: &Round| round[a / LANES].lane(a % LANES) as f64;
                    let near = |name: &str, got: f64, want: f64, off: f64| assert!((got - want).abs() < off, "{name}, sun {high}, up {el}, {s} km, {a}: {got} {want}");
                    near("height", place.alt as f64, r - GROUND, 1e-5 * (1.0 + s));
                    near("up", place.up as f64, up, 1e-6);
                    near("sun", of(&place.sun), there, 1e-6);
                    near("rise", of(&place.rise), there.min(1.0).asin() - day.sun[0].asin(), 1e-3 * s / GROUND + 1e-7);
                    // A sun overhead stands in no direction.
                    if there < 0.999 {
                        near("turn", of(&place.turn), turn, 1e-3);
                    }
                }
            }
        }
    }
}
