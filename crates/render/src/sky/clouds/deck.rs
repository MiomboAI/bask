//! The grey deck of a dull day.
//!
//! No beam gets through so much cloud. What comes out of it below has lost its way and
//! shines about the same to all sides: more of it where the deck is thin, and less where it
//! is thick, and hangs down lower.

use super::{at, reach};
use crate::sky::air::Air;
use em_base::{v3, Fx8, V3, V3x8};
use em_field::noise::fbm;

/// Height of its lower side, km, and how far that lies below it where the deck is thicker
/// than elsewhere by one part of its spread.
pub const HIGH: f32 = 1.0;
const HANGS: f32 = 0.07;
/// Nothing hangs lower or gives way more than so many of these parts.
const MOST: f32 = 2.2;
/// Places on a way through all these heights where one looks how far it has got into the
/// deck. It is as dense as it gets so far inside, km, and takes this much of the light per km.
const PLACES: usize = 10;
const SOFT: f32 = 0.09;
const TAKES: f32 = 12.0;
/// Weather, rolls across the wind and along it, and lumps: sizes in km, and what each counts.
const WEATHER: (f32, f32) = (9.0, 2.6);
const ROLLS: (f32, f32, f32) = (2.3, 4.6, 2.6);
const LUMPS: (f32, f32) = (0.9, 1.7);
/// Which way the wind goes.
const WIND: (f32, f32) = (0.82, 0.57);
/// What keeps light from getting through a deck of the usual thickness, against what does
/// not depend on that; and how much thicker one part of the spread is, as a power of e.
const DENSE: f32 = 3.0;
const VARIES: f32 = 0.55;
/// The share that gets through on the whole.
const THRU: f32 = 0.262;
/// Thick cloud lets through more of the blue than of the red.
const TINT: V3 = v3(1.04, 1.0, 0.95);

pub struct Deck {
    /// Light of the zenith on the whole.
    grey: V3,
}

impl Deck {
    pub fn new(grey: V3) -> Deck {
        Deck { grey }
    }

    /// How thick it is over `p` but for its lumps, in parts of the spread, as somebody sees it
    /// who makes out what is `width` km wide.
    fn thick(p: V3x8, width: Fx8) -> Fx8 {
        let level = |y: f32| V3x8::new(p.x, Fx8::splat(y), p.z);
        let weather = fbm::<false>(level(3.1) * (1.0 / WEATHER.0), width * (1.0 / WEATHER.0), 2, 0.7).v;
        let (along, across) = (p.x * WIND.0 + p.z * WIND.1, p.z * WIND.0 - p.x * WIND.1);
        // The weather has bent the rolls.
        let rolls = V3x8::new(across * (1.0 / ROLLS.0) + weather * 2.0, Fx8::splat(7.7), along * (1.0 / ROLLS.1));
        weather * WEATHER.1 + fbm::<false>(rolls, width * (1.0 / ROLLS.0), 2, 0.6).v * ROLLS.2
    }

    /// What lumps add to that.
    fn lumps(p: V3x8, width: Fx8) -> Fx8 {
        fbm::<false>(V3x8::new(p.x, Fx8::splat(5.3), p.z) * (1.0 / LUMPS.0), width * (1.0 / LUMPS.0), 4, 0.5).v * LUMPS.1
    }

    /// What gets through where it is so `thick`, against what does on the whole.
    fn thru(thick: Fx8) -> Fx8 {
        ((thick * VARIES).exp() * DENSE + 1.0).recip() * (1.0 / THRU)
    }

    /// Sun-independent geometry of the deck along `d`: mean distance and
    /// relative transmitted colour.
    pub fn geo(d: V3x8, step: f32) -> (Fx8, V3x8) {
        let [from, to] = [-MOST, MOST].map(|k| reach(d.y, HIGH + k * HANGS));
        // From below one sees it at a slant.
        let wide = d.y.max(Fx8::splat(0.01)).sqrt().recip() * step;
        let stride = (to - from) * (1.0 / PLACES as f32);
        // What of it is seen, on the whole: where, and how thick. Its lower side is no wall.
        let (mut left, mut far, mut thick) = (Fx8::one(), Fx8::zero(), Fx8::zero());
        for k in 0..PLACES {
            let t = from + stride * (k as f32 + 0.5);
            let p = at(d, t);
            let here = Deck::thick(p, t * wide);
            let deep = p.y - HIGH + here.clamp(-MOST, MOST) * HANGS;
            let gone = if k + 1 < PLACES { (stride * -TAKES * (deep * (1.0 / SOFT)).saturate()).exp() } else { Fx8::zero() };
            let share = left * gone.inv();
            (far, thick, left) = (far + t * share, thick + here * share, left * gone);
        }
        let thick = thick + Deck::lumps(at(d, far), far * wide);
        let thru = Deck::thru(thick);
        let thru = V3x8::new(thru.powf(Fx8::splat(TINT.x)), thru, thru.powf(Fx8::splat(TINT.z)));
        (far, thru)
    }

    /// Shade precomputed deck geometry `(far, thru)` with the air in front of it.
    pub fn shade(&self, d: V3x8, far: Fx8, thru: V3x8, air: &Air) -> V3x8 {
        // On the whole it is three times as bright overhead as at the horizon.
        let mean = V3x8::splat(self.grey) * ((d.y * 2.0 + 1.0) * (1.0 / 3.0));
        let clear = V3x8::from_lanes(|l| air.pass(d.lane(l), far.lane(l)));
        mean * (V3x8::splat(V3::ONE) - clear + clear * thru)
    }

    /// Its light in the directions `d`, with that of the air before it. `step` is what is made
    /// out there, in radians.
    pub fn look(&self, d: V3x8, step: f32, air: &Air) -> V3x8 {
        let (far, thru) = Deck::geo(d, step);
        self.shade(d, far, thru, air)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its light in a direction so many degrees above the horizon, and as many to the right
    /// for each of eight places.
    fn seen(up: f32, right: impl Fn(usize) -> f32) -> [f32; 8] {
        let air = Air::new(v3(0.0, 0.6, -0.8), V3::ONE, 1.0, V3::splat(0.2));
        let (s, c) = up.to_radians().sin_cos();
        let d = V3x8::from_lanes(|l| {
            let (x, z) = right(l).to_radians().sin_cos();
            v3(c * x, s, -c * z)
        });
        Deck::new(V3::ONE).look(d, 0.002, &air).luma().to_array()
    }

    /// Below all of it the ground gets what it would get from an even one.
    #[test]
    fn it_lets_through_what_it_should_on_the_whole() {
        let at = |k: usize| V3x8::from_lanes(|l| v3(((k * 8 + l) % 200) as f32 * 2.3, HIGH, ((k * 8 + l) / 200) as f32 * 2.3));
        let thru = |k: usize| Deck::thru(Deck::thick(at(k), Fx8::zero()) + Deck::lumps(at(k), Fx8::zero()));
        let mean = (0..5000).map(|k| thru(k).sum()).sum::<f32>() / 40_000.0;
        assert!((mean - 1.0).abs() < 0.03, "{mean}");
    }

    #[test]
    fn it_is_uneven_overhead_and_ends_in_the_light_of_the_air() {
        let spread = |up: f32| {
            let all: Vec<f32> = (0..45).flat_map(|k| seen(up, |l| (k * 8 + l) as f32)).collect();
            let mean = all.iter().sum::<f32>() / all.len() as f32;
            (mean, (all.iter().map(|v| (v / mean - 1.0).powi(2)).sum::<f32>() / all.len() as f32).sqrt())
        };
        let ((_, high), (end, low)) = (spread(30.0), spread(0.1));
        assert!((0.2..0.5).contains(&high), "{high} overhead");
        assert!(low < 0.03 && (end * 3.0 - 1.0).abs() < 0.05, "{end}, give or take {low}, at the horizon");
    }

    /// What hangs down ends softly before what is behind it.
    #[test]
    fn its_lower_side_is_no_wall() {
        let most = (0..60).map(|k| {
            let [a, b] = [0.0, 0.03].map(|more| seen(2.0 + k as f32 * 0.1 + more, |l| l as f32 * 45.0));
            a.iter().zip(b).map(|(a, b)| (a / b).ln().abs()).fold(0.0, f32::max)
        });
        let most = most.fold(0.0, f32::max);
        assert!(most < 0.25, "{most} from one place to the next");
    }
}
