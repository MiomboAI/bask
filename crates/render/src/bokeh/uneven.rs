//! No lamp shines alike to all sides.
//!
//! It is seen through its own glass, beside its socket and its wire and past the twig that
//! it hangs on. From one point of a lens a little more of it shows than from the next, and
//! what is far out of focus is a picture of just that: one disc is brighter towards the
//! left, its neighbour towards the bottom. What a lens does to its discs is the same for
//! all of them, or goes by where they are in the picture, and in photographs that is the
//! smaller part.

use em_base::hash::{combine, Rng};
use em_base::Fx8;

/// How much more light than on the whole comes to the rim of the pupil: along either axis,
/// if it grows from one side to the other, and if two sides have more than the two between
/// them. Lamps differ that much, by discs that stand alone in three photographs of strings.
const SLOPE: f32 = 0.07;
const SADDLE: f32 = 0.05;

/// Light over the pupil: what it has more towards both axes, and along them than across.
#[derive(Copy, Clone, Debug, Default)]
pub(super) struct Uneven {
    slope: (f32, f32),
    saddle: (f32, f32),
}

impl Uneven {
    /// That of the lamp with this `id`, as far as a lens has `flaws`: a perfect one draws
    /// discs that are perfect too.
    pub fn of(id: u64, flaws: f32) -> Uneven {
        let mut r = Rng::new(combine(combine(id as u32, (id >> 32) as u32), 0x756e_6576));
        let mut some = |much: f32| much * flaws * r.gauss().clamp(-2.5, 2.5);
        Uneven { slope: (some(SLOPE), some(SLOPE)), saddle: (some(SADDLE), some(SADDLE)) }
    }

    /// How much of it comes to the pupil point `(x, y)`, over what does on the whole.
    #[inline(always)]
    pub fn at(&self, x: Fx8, y: Fx8) -> Fx8 {
        let [sx, sy, along, across] = [self.slope.0, self.slope.1, self.saddle.0, 2.0 * self.saddle.1].map(Fx8::splat);
        ((x * x - y * y) * along + x * y * across + x * sx + y * sy + 1.0).max(Fx8::zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each has its own bright side, on the whole there is none, and no light is lost.
    #[test]
    fn lamps_differ_and_give_all_their_light() {
        const N: usize = 40;
        let points: Vec<(f32, f32)> = (0..N * N).map(|n| (n % N, n / N)).map(|(i, j)| ((i as f32 + 0.5) / N as f32 * 2.0 - 1.0, (j as f32 + 0.5) / N as f32 * 2.0 - 1.0)).filter(|(x, y)| x.hypot(*y) < 1.0).collect();
        let all: Vec<[f32; 3]> = (0..400)
            .map(|id| {
                let lamp = Uneven::of(id, 1.0);
                let sum = |of: &dyn Fn(f32, f32) -> f32| points.iter().map(|(x, y)| lamp.at(Fx8::splat(*x), Fx8::splat(*y)).lane(0) * of(*x, *y)).sum::<f32>() / points.len() as f32;
                [sum(&|_, _| 1.0), 4.0 * sum(&|x, _| x), 4.0 * sum(&|_, y| y)]
            })
            .collect();
        assert!(all.iter().all(|v| (v[0] - 1.0).abs() < 1e-3));
        let mean = |of: &dyn Fn(&[f32; 3]) -> f32| all.iter().map(of).sum::<f32>() / all.len() as f32;
        assert!(mean(&|v| v[1]).abs() < 0.012 && mean(&|v| v[2]).abs() < 0.012);
        let far = mean(&|v| v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((0.085..0.115).contains(&far), "{far}");
        assert!(Uneven::of(3, 0.0).at(Fx8::splat(0.9), Fx8::zero()).lane(0) == 1.0);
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
        let sides = |id: u64| 0.5 * (at(Uneven::of(id, 1.0), 1.0, 0.0) + at(Uneven::of(id, 1.0), -1.0, 0.0));
        let usual = ((0..400).map(|id| sides(id).powi(2)).sum::<f32>() / 400.0).sqrt();
        assert!((0.04..0.06).contains(&usual), "{usual}");
    }
}
