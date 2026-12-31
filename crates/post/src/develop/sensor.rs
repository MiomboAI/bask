//! What a sensor makes of the light that falls on it.
//!
//! It has three kinds of photosites, and none of them sees one colour only. How
//! much of the others each takes in is known, so that the colours can be told
//! apart again, unless there was more light than a photosite holds: then the
//! strongest colour stops growing first and the others catch up. A flame has
//! next to no blue and is white in a photograph, yellow where it is thinner and
//! orange at its hem.
//!
//! The balance of white is made with what the photosites have counted, before
//! the colours are told apart. How to do that was found out by the maker of the
//! camera for daylight and for the light of a lamp, and is taken from between
//! them. In daylight the colours are right. By candle light the blue ones have
//! mostly seen green and red, and that is made brighter with the rest: colours
//! come out paler than they are.

use super::grain::Grain;
use super::{burnt, lines};
use em_base::{v3, V3x8, V3};

/// How much of red, green and blue each of the three kinds sees, about as in
/// common cameras: fitted to the colours of a flame and of the red wax around it
/// in a photograph.
const OVERLAP: [V3; 3] = [v3(0.540, 0.380, 0.080), v3(0.030, 0.730, 0.240), v3(0.015, 0.280, 0.705)];
/// The light of a lamp of 2856 kelvin beside daylight, and how far a camera that
/// finds itself in such light goes by what holds for it: so far that the glow of
/// a candle and its red wax have the colours of a photograph.
const LAMP: V3 = v3(1.8401, 0.8276, 0.2343);
const TRUST: f32 = 0.5;
/// Light in which a photosite is full, mid grey being 0.18: three stops above it,
/// where the curve of a camera has just reached white.
pub const FULL: f32 = 1.45;

/// What each kind of a mixture takes of eight colours.
#[inline(always)]
fn mixed(m: &[V3; 3], c: V3x8) -> V3x8 {
    let [x, y, z] = m.map(|kind| (c * V3x8::splat(kind)).total());
    V3x8 { x, y, z }
}

/// What the photosites count of light in which white is white already, if that
/// was made of light of the colour `white`.
fn seen_by(white: V3) -> [V3; 3] {
    OVERLAP.map(|kind| kind * white / kind.dot(white))
}

/// What undoes a mixture.
fn undone([a, b, c]: [V3; 3]) -> [V3; 3] {
    let [x, y, z] = [b.cross(c), c.cross(a), a.cross(b)].map(|v| v / a.dot(b.cross(c)));
    [v3(x.x, y.x, z.x), v3(x.y, y.y, z.y), v3(x.z, y.z, z.z)]
}

/// A sensor, set to one white.
pub struct Sensor {
    /// What the photosites count of light in which white is white already.
    seen: [V3; 3],
    /// What tells the colours apart again.
    apart: [V3; 3],
    /// By how much each kind is made brighter for that, against the second.
    gain: V3,
}

impl Sensor {
    /// `balance` is what light was multiplied by to make white white.
    pub fn new(balance: V3) -> Sensor {
        let white = V3::ONE / balance;
        let [red, green, blue] = OVERLAP.map(|kind| kind.dot(white));
        let warm = |light: V3| (light.x / light.z).ln();
        let lamp = (warm(white) / warm(LAMP)).clamp(0.0, 1.0) * TRUST;
        let (day, dusk) = (undone(seen_by(V3::ONE)), undone(seen_by(LAMP)));
        Sensor { seen: seen_by(white), apart: std::array::from_fn(|i| day[i] * (1.0 - lamp) + dusk[i] * lamp), gain: v3(green / red, 1.0, green / blue) }
    }

    /// Colours as the sensor reads them.
    pub fn read(&self, c: V3x8) -> V3x8 {
        self.told(mixed(&self.seen, c).min(V3x8::splat(V3::splat(FULL))))
    }

    /// What the photosites count of the light of a whole picture. Before they do, `fall` makes of
    /// each of its lines what arrives there. A pixel stands for many of them, of which some may be
    /// full and others not.
    pub fn count(&self, px: &mut [V3], w: usize, h: usize, grain: &Grain, fall: impl Fn(usize, &mut [V3x8]) + Sync) {
        lines::eights(px, w, |y| grain.from(y, w), |noise, y, line| {
            fall(y, line);
            line.iter_mut().for_each(|c| *c = mixed(&self.seen, *c));
            if let Some(noise) = noise {
                noise.count(line, self.gain);
            }
        });
        burnt::hold(px, w, h, FULL);
    }

    /// The colours in what they have counted.
    #[inline(always)]
    pub fn told(&self, c: V3x8) -> V3x8 {
        mixed(&self.apart, c).max(V3x8::zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_scene::{Camera, Look, Response};

    impl Sensor {
        fn read_one(&self, c: V3) -> V3 {
            self.read(V3x8::splat(c)).lane(0)
        }

        /// A whole picture.
        fn expose(&self, px: &mut [V3], w: usize, h: usize, grain: &Grain) {
            self.count(px, w, h, grain, |_, _| ());
            lines::eights(px, w, |_| (), |_, _, line| line.iter_mut().for_each(|c| *c = self.told(*c)));
        }
    }

    const DAYLIGHT: V3 = V3::ONE;
    /// What makes the light of a candle white.
    const CANDLELIGHT: V3 = v3(0.505, 1.275, 7.35);

    /// Colours that the photosites can hold come out as they went in, however
    /// far these overlap; and white stays white in any light.
    #[test]
    fn colours_are_told_apart() {
        let day = Sensor::new(DAYLIGHT);
        for c in [v3(1.0, 0.2, 0.05), v3(0.02, 0.4, 0.1), v3(0.1, 0.1, 1.3), V3::splat(1.4)] {
            assert!((day.read_one(c) - c).len() < 2e-3, "{c:?} is read as {:?}", day.read_one(c));
        }
        let white = Sensor::new(CANDLELIGHT).read_one(V3::splat(0.7));
        assert!((white - V3::splat(0.7)).len() < 2e-3, "{white:?}");
    }

    /// Red wax by candle light is a softer red than the same red by day. The
    /// numbers are those of a photograph.
    #[test]
    fn colours_are_paler_by_candle_light() {
        let read = |c: V3| Sensor::new(CANDLELIGHT).read_one(c) / Sensor::new(CANDLELIGHT).read_one(c).x;
        let (deep, rim) = (read(v3(1.0, 0.0, 0.0)), read(v3(1.0, 0.105, 0.0)));
        assert!((0.01..0.03).contains(&deep.y) && (0.035..0.06).contains(&deep.z), "{deep:?}");
        assert!((rim.y - 0.117).abs() < 0.02 && (rim.z - 0.060).abs() < 0.03, "{rim:?}");
    }

    /// A flame has hardly any blue. Thin it is orange, thicker it is yellow,
    /// and where it is brightest it is white.
    #[test]
    fn flames_burn_out_to_white() {
        let (flame, day) = (v3(1.0, 0.45, 0.0), Sensor::new(DAYLIGHT));
        let shown = |k: f32| day.read_one(flame * k) / day.read_one(flame * k).max_comp();
        let (thin, thicker, full) = (shown(1.0), shown(5.0), shown(60.0));
        assert!((0.4..0.5).contains(&thin.y) && thin.z < 0.01, "{thin:?}");
        assert!(thicker.y > 0.6 && thicker.z < 0.2, "{thicker:?}");
        assert!(full.y > 0.99 && full.z > 0.99, "{full:?}");
    }

    /// The same goes for a picture, and what is not burnt out in it stays.
    #[test]
    fn a_picture_is_read_like_a_colour() {
        let (w, h) = (16, 8);
        let of = |x: usize| if x < 8 { v3(40.0, 18.0, 0.0) } else { v3(0.3, 0.02, 0.01) };
        let mut px: Vec<V3> = (0..w * h).map(|i| of(i % w)).collect();
        let lamp = Sensor::new(CANDLELIGHT);
        lamp.expose(&mut px, w, h, &noise(0.0, w));
        for x in [2, 13] {
            assert!((px[3 * w + x] - lamp.read_one(of(x))).len() < 2e-3, "{x}: {:?}", px[3 * w + x]);
        }
    }

    fn noise(grain: f32, w: usize) -> Grain {
        Grain::new(&Camera::default(), &Look { grain, response: Response::Sensor, ..Look::default() }, w, 3, 1e-4)
    }

    /// Noise does not change how bright anything is. Relative to the light there
    /// is more of it in the dark, and none where all photosites are full.
    #[test]
    fn noise_is_that_of_light() {
        let (w, h) = (64, 64);
        let of = |light: f32| {
            let mut px = vec![V3::splat(light); w * h];
            Sensor::new(DAYLIGHT).expose(&mut px, w, h, &noise(1.0, 1920)); // as fine as in a large picture
            let mean = px.iter().map(|p| p.luma()).sum::<f32>() / px.len() as f32;
            let spread = (px.iter().map(|p| (p.luma() - mean).powi(2)).sum::<f32>() / px.len() as f32).sqrt();
            (mean / light, spread / light)
        };
        let (dark, grey, full) = (of(0.02), of(0.18), of(60.0));
        assert!((dark.0 - 1.0).abs() < 0.02 && (grey.0 - 1.0).abs() < 0.01, "{dark:?} {grey:?}");
        assert!((2.6..3.7).contains(&(dark.1 / grey.1)) && full.1 < 1e-5, "{dark:?} {grey:?} {full:?}");
    }

    /// Told apart, the colours have little noise in common, and in patches of six pixels one
    /// has less where the others have more. Red and blue have more of it than green, and what
    /// is colour in it is coarser than its brightness. So it is in photographs.
    #[test]
    fn every_colour_has_its_own_noise() {
        let w = 384;
        for (light, white) in [("day", DAYLIGHT), ("lamps", v3(0.7, 1.1, 2.0))] {
            let mut px = vec![V3::splat(0.18); w * w];
            Sensor::new(white).expose(&mut px, w, w, &noise(0.3, 1920));
            px.iter_mut().for_each(|p| *p -= V3::splat(0.18));
            // How much two have in common, and what the first is times the second.
            let beside = |of: &mut dyn Iterator<Item = (f32, f32)>| {
                let [a, b, ab] = of.fold([0.0; 3], |[a, b, ab], (x, y)| [a + x * x, b + y * y, ab + x * y]);
                (ab / (a * b).sqrt(), (a / b).sqrt())
            };
            for (n, common) in [(1, -0.1..0.4), (6, -0.6..0.0)] {
                let mean = |i: usize| (0..n * n).fold(V3::ZERO, |s, k| s + px[(i / (w / n) * n + k / n) * w + i % (w / n) * n + k % n]);
                let all: Vec<V3> = (0..(w / n).pow(2)).map(mean).collect();
                let kinds = [("red", beside(&mut all.iter().map(|p| (p.x, p.y)))), ("blue", beside(&mut all.iter().map(|p| (p.z, p.y))))];
                for (name, (alike, more)) in kinds {
                    assert!(common.contains(&alike) && (1.0..2.2).contains(&more), "{light}, {n}, {name}: {alike} {more}");
                }
            }
            let next = |of: fn(V3) -> f32| beside(&mut px.windows(2).map(|p| (of(p[0]), of(p[1])))).0;
            let (brightness, colour) = (next(V3::luma), next(|p| p.x - p.y));
            assert!(brightness < 0.45 && colour > 0.7, "{light}: {brightness} {colour}");
        }
    }
}
