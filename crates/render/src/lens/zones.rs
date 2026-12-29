//! Broad rings around a dot, in the blur discs of lenses with a glass from a mould.
//!
//! A mould is polished after it was turned (`ridges`). Its grooves are gone then, but
//! the tool that did it went round and round, and took a little more in one place than
//! in the next: the glass has zones, a dozen or fewer, higher and lower by a few
//! hundredths of a wave. Light parts behind the ones and gathers behind the others.
//!
//! A wave that is the same all around, highest in the middle and lower the further out
//! (Bessel's), keeps its form on the way and only grows clearer. Glass with zones is a
//! sum of such waves. If all of them are highest in the middle there is a bright dot, and
//! two or three rings around it before they are lost, as they no longer go together
//! further out. If some are lowest there, there are rings and no dot.

use super::rings::{band_mean, bessel, over_bands};
use em_base::hash::{combine, Rng};
use em_base::V3;
use em_scene::Make;
use std::array::from_fn;
use std::f32::consts::{PI, TAU};

const WAVES: usize = 10;
/// How much the zones of a lens differ in width: two out of three are within this
/// factor of the usual one.
const WIDTHS: f32 = 1.2;
/// How much more light the dot of a lens with `zones` 1 has in a disc with this one of
/// Fresnel's numbers, if the lamp is a point: at f/8 such a disc is a twentieth of the
/// picture wide. Lamps of real size leave little of that. In photographs a dot is brighter
/// than the rest by a seventh to a third.
const DOT: f32 = 0.7;
const NUMBER: f32 = 200.0;

/// Waves of a glass: how many there are to the radius of the pupil at f/2, and how deep
/// each is, in radians.
pub struct Zones([(f32, f32); WAVES]);

impl Zones {
    pub fn new(make: &Make) -> Option<Zones> {
        if make.zones == 0.0 {
            return None;
        }
        let mut r = Rng::new(combine(0x7a6f_6e65, make.seed));
        let zones = Zones(from_fn(|_| {
            let often = make.wide * WIDTHS.powf(r.gauss().clamp(-2.0, 2.0));
            // The narrower they are, the less of them has been left.
            (often, (1.0 + 0.4 * r.gauss()) / (often * often))
        }));
        let high = make.zones * DOT / zones.lit(0.0, NUMBER, 0.0).y;
        // As clear as with a dot, but some are high where others are low.
        let mut side = || if make.dot || r.f() < 0.5 { high } else { -high };
        Some(Zones(zones.0.map(|(often, deep)| (often, deep * side()))))
    }

    /// How much brighter they make a disc so `far` from the middle, by its `number`. The
    /// image of the lamp, `soft` in radius, blurs the narrow ones.
    pub fn lit(&self, far: f32, number: f32, soft: f32) -> V3 {
        self.0.iter().fold(V3::ZERO, |sum, (often, deep)| {
            let left = (-0.5 * (PI * often * soft).powi(2)).exp();
            let clear = over_bands(|wave| (PI * often * often * wave / (number * band_mean())).sin());
            sum + clear * (2.0 * deep * left * bessel(TAU * often * far))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bright dot, a dark ring, a bright one a third of the way out, and little beyond the
    /// half. All of that takes no light and gives none.
    #[test]
    fn zones_are_rings_around_a_dot() {
        assert!(Zones::new(&Make::default()).is_none());
        for seed in 1..9 {
            let zones = Zones::new(&Make { seed, zones: 1.0, wide: 5.0, ..Make::default() }).expect("it has zones");
            let at = |far: f32, number: f32, soft: f32| zones.lit(far, number, soft).y;
            let across = |from: f32, to: f32| (0..200).map(move |i| from + (to - from) * (i as f32 + 0.5) / 200.0);
            let own = |from: f32, to: f32| across(from, to).map(|far| at(far, NUMBER, 0.0));
            assert!((at(0.0, NUMBER, 0.0) / DOT - 1.0).abs() < 1e-3);
            let (dark, bright) = (own(0.0, 0.3).fold(0.0, f32::min), own(0.2, 0.6).fold(0.0, f32::max));
            let far = own(0.7, 1.0).map(f32::abs).fold(0.0, f32::max);
            assert!((0.12..0.42).contains(&(-dark / DOT)) && (0.03..0.3).contains(&(bright / DOT)) && far < 0.12 * DOT, "{seed}: {dark} {bright} {far}");
            let mean = across(0.0, 2.0).map(|far| at(far, NUMBER, 0.0) * far).sum::<f32>() / across(0.0, 2.0).sum::<f32>();
            assert!(mean.abs() < 0.03 * DOT, "{seed}: {mean}");
            // A larger disc has less of them, and so has that of a wide lamp.
            assert!(at(0.0, 4.0 * NUMBER, 0.0) < 0.4 * DOT && at(0.0, NUMBER, 0.15) < 0.4 * DOT, "{seed}");
        }
    }

    /// Without the dot there is as much of the rings.
    #[test]
    fn zones_may_have_rings_and_no_dot() {
        let of = |seed: u32, dot: bool| {
            let zones = Zones::new(&Make { seed, zones: 1.0, wide: 4.0, dot, ..Make::default() }).expect("it has zones");
            let at = |far: f32| zones.lit(far, NUMBER, 0.0).y;
            let ring = (0..100).map(|i| at(0.3 + 0.007 * i as f32).powi(2)).sum::<f32>() / 100.0;
            (at(0.0).abs(), ring.sqrt())
        };
        let mean = |dot: bool| (1..40).map(|seed| of(seed, dot)).fold((0.0, 0.0), |s, v| (s.0 + v.0 / 39.0, s.1 + v.1 / 39.0));
        let (with, without) = (mean(true), mean(false));
        assert!(without.0 < 0.5 * with.0 && (0.7..2.5).contains(&(without.1 / with.1)), "{with:?} {without:?}");
    }

    /// Light goes aside behind zones half as wide as much as behind others after a quarter
    /// of the way: that is one with four times Fresnel's number.
    #[test]
    fn narrow_zones_are_wide_ones_from_nearby() {
        let lit = |k: f32, far: f32, number: f32, soft: f32| {
            let zones = Zones(from_fn(|i| (k * (3.0 + 0.7 * i as f32), 0.1)));
            zones.lit(far / k, number * k * k, soft / k).y
        };
        for (far, number, soft) in [(0.0, 60.0, 0.0), (0.3, 60.0, 0.05), (0.5, 400.0, 0.02)] {
            let (wide, narrow) = (lit(1.0, far, number, soft), lit(2.0, far, number, soft));
            assert!((wide - narrow).abs() < 1e-3 * wide.abs() && wide.abs() > 1e-3, "{wide} {narrow}");
        }
    }
}
