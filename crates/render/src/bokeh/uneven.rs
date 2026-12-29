//! No lamp shines alike to all sides.
//!
//! It is seen through its own glass, beside its socket and its wire and past the twig that
//! it hangs on. From one point of a lens a little more of it shows than from the next, and
//! what is far out of focus is a picture of just that: one disc is brighter towards the
//! left, its neighbour towards the bottom, and all are a little patchy. What a lens does to
//! its discs is the same for all of them, or goes by where they are in the picture, and in
//! photographs that is the smaller part.

use crate::lens::bessel;
use em_base::hash::{combine, Rng};
use em_base::Fx8;
use em_scene::Camera;
use std::array::from_fn;
use std::f32::consts::TAU;

/// How much more light than on the whole comes to the rim of the pupil: along either axis,
/// if it grows from one side to the other, and if two sides have more than the two between
/// them. Lamps differ that much, by 470 discs that stand alone in 85 photographs of strings:
/// half of them have a seventh more on one side than in the middle, one in ten has half as
/// much again.
const SLOPE: f32 = 0.10;
const SADDLE: f32 = 0.07;
/// How deep each of the waves is that make its patches, and how long, in radii.
const PATCHES: f32 = 0.0122;
const LONG: (f32, f32) = (0.3, 1.0);
const WAVES: usize = 3;

/// Light over the pupil: what it has more towards both axes, along them than across, and
/// in patches.
#[derive(Copy, Clone, Debug, Default)]
pub(super) struct Uneven {
    slope: (f32, f32),
    saddle: (f32, f32),
    waves: [Wave; WAVES],
    /// What the waves come to on the whole.
    mean: f32,
}

#[derive(Copy, Clone, Debug, Default)]
struct Wave {
    /// Radians to the radius along both axes, and where it begins.
    a: f32,
    b: f32,
    from: f32,
    deep: f32,
}

impl Wave {
    /// Its mean over the pupil. Bessel's function of order 1 is the slope of that of order 0.
    fn mean(&self) -> f32 {
        let often = self.a.hypot(self.b).max(0.1);
        self.deep * self.from.cos() * (bessel(often - 0.05) - bessel(often + 0.05)) / (0.05 * often)
    }
}

impl Uneven {
    /// That of the lamp with this `id`, as far as a lens has flaws: a perfect one draws
    /// discs that are perfect too.
    pub fn of(id: u64, cam: &Camera) -> Uneven {
        let much = cam.flaws * cam.make.uneven;
        let mut r = Rng::new(combine(combine(id as u32, (id >> 32) as u32), 0x756e_6576));
        let mut some = |of: f32| of * much * r.gauss().clamp(-2.5, 2.5);
        let (slope, saddle) = ((some(SLOPE), some(SLOPE)), (some(SADDLE), some(SADDLE)));
        let waves = from_fn(|_| {
            let (often, turn, from) = (TAU / (LONG.0 * (LONG.1 / LONG.0).powf(r.f())), TAU * r.f(), TAU * r.f());
            Wave { a: often * turn.cos(), b: often * turn.sin(), from, deep: PATCHES * much }
        });
        Uneven { slope, saddle, waves, ..Uneven::default() }.behind(0.0)
    }

    /// The same as it is seen in the disc of a lamp whose own image is `soft` in radius, by
    /// that of the disc: the finer patches are the less of them it leaves.
    pub fn behind(mut self, soft: f32) -> Uneven {
        for w in &mut self.waves {
            w.deep *= (-0.125 * (w.a * w.a + w.b * w.b) * soft * soft).exp();
        }
        self.mean = self.waves.iter().map(Wave::mean).sum();
        self
    }

    /// How much of it comes to the pupil point `(x, y)`, over what does on the whole.
    #[inline(always)]
    pub fn at(&self, x: Fx8, y: Fx8) -> Fx8 {
        let [sx, sy, along, across] = [self.slope.0, self.slope.1, self.saddle.0, 2.0 * self.saddle.1].map(Fx8::splat);
        let mut more = (x * x - y * y) * along + x * y * across + x * sx + y * sy + (1.0 - self.mean);
        for w in self.waves.iter().filter(|w| w.deep > 5e-4) {
            more += (x * w.a + y * w.b + w.from).cos() * w.deep;
        }
        more.max(Fx8::zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(flaws: f32) -> Camera {
        Camera { flaws, ..Camera::default() }
    }

    /// Each has its own bright side, on the whole there is none, and no light is lost.
    #[test]
    fn lamps_differ_and_give_all_their_light() {
        const N: usize = 40;
        let points: Vec<(f32, f32)> = (0..N * N).map(|n| (n % N, n / N)).map(|(i, j)| ((i as f32 + 0.5) / N as f32 * 2.0 - 1.0, (j as f32 + 0.5) / N as f32 * 2.0 - 1.0)).filter(|(x, y)| x.hypot(*y) < 1.0).collect();
        let all: Vec<[f32; 3]> = (0..400)
            .map(|id| {
                let lamp = Uneven::of(id, &with(1.0));
                let sum = |of: &dyn Fn(f32, f32) -> f32| points.iter().map(|(x, y)| lamp.at(Fx8::splat(*x), Fx8::splat(*y)).lane(0) * of(*x, *y)).sum::<f32>() / points.len() as f32;
                [sum(&|_, _| 1.0), 4.0 * sum(&|x, _| x), 4.0 * sum(&|_, y| y)]
            })
            .collect();
        assert!(all.iter().all(|v| (v[0] - 1.0).abs() < 1e-3));
        let mean = |of: &dyn Fn(&[f32; 3]) -> f32| all.iter().map(of).sum::<f32>() / all.len() as f32;
        assert!(mean(&|v| v[1]).abs() < 0.012 && mean(&|v| v[2]).abs() < 0.012);
        let far = mean(&|v| v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((0.125..0.155).contains(&far), "{far}");
        assert!(Uneven::of(3, &with(0.0)).at(Fx8::splat(0.9), Fx8::zero()).lane(0) == 1.0);
    }

    /// Some have more of it on two sides than on the two between them.
    #[test]
    fn two_sides_may_be_brighter_than_the_others() {
        let at = |lamp: Uneven, x: f32, y: f32| lamp.at(Fx8::splat(x), Fx8::splat(y)).lane(0) - 1.0;
        let level = Uneven { saddle: (0.05, 0.0), ..Uneven::default() };
        let askew = Uneven { saddle: (0.0, 0.05), ..Uneven::default() };
        for (one, other) in [((level, 1.0, 0.0), (level, 0.0, 1.0)), ((askew, 0.707, 0.707), (askew, 0.707, -0.707))] {
            let (more, less) = (at(one.0, one.1, one.2), at(other.0, other.1, other.2));
            assert!((more - 0.05).abs() < 1e-3 && (less + 0.05).abs() < 1e-3, "{more} {less}");
        }
        // Over many lamps, on both sides together, where a slope tells nothing.
        let sides = |id: u64| 0.5 * (at(Uneven::of(id, &with(1.0)), 1.0, 0.0) + at(Uneven::of(id, &with(1.0)), -1.0, 0.0));
        let usual = ((0..400).map(|id| sides(id).powi(2)).sum::<f32>() / 400.0).sqrt();
        assert!((0.055..0.085).contains(&usual), "{usual}");
    }

    /// What is left without the slope and the saddle goes up and down a few times over a
    /// disc, by a hundredth or two.
    #[test]
    fn discs_are_a_little_patchy() {
        let point = |i: usize| (0.7 * (i as f32 * 0.754_877_7).fract() - 0.35, 0.7 * (i as f32 * 0.569_840_3).fract() - 0.35);
        let patches = |id: u64| {
            let lamp = Uneven { slope: (0.0, 0.0), saddle: (0.0, 0.0), ..Uneven::of(id, &with(1.0)) };
            (0..64).map(point).map(|(x, y)| (lamp.at(Fx8::splat(x), Fx8::splat(y)).lane(0) - 1.0).powi(2)).sum::<f32>() / 64.0
        };
        let usual = ((0..200).map(patches).sum::<f32>() / 200.0).sqrt();
        assert!((0.012..0.018).contains(&usual), "{usual}");
        // Not those of a lamp that is as large as its disc is wide.
        let large = Uneven { slope: (0.0, 0.0), saddle: (0.0, 0.0), ..Uneven::of(3, &with(1.0)) }.behind(1.0);
        assert!((0..64).map(point).all(|(x, y)| (large.at(Fx8::splat(x), Fx8::splat(y)).lane(0) - 1.0).abs() < 1e-3));
    }
}
