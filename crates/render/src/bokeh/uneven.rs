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
/// Some gather light into a crescent along the rim on one side, as the caps of diodes do and
/// glass that the light of a wire is mirrored in: so many, how much more light than on the
/// whole there is in the middle of one, and how far from the middle of the pupil it begins.
/// In a quarter of the photographs that is so with many of the lamps (`Make::crescents`).
const CRESCENT: (f32, f32) = (0.2, 1.1);
const BEGINS: f32 = 0.8;
/// Such a cap or glass also throws lines into the lens, thin arcs across a disc, if seldom: ARCS at
/// the most, with `Make::lines` for how many lamps have any. How far away the middle of their circle
/// lies, how wide they are, how long, and how much more light they have: what comes of it in a picture
/// is .05 along the middle of one, as in the photographs that have any.
const AWAY: (f32, f32) = (1.6, 5.0);
const THIN: (f32, f32) = (0.03, 0.07);
const ARC: (f32, f32) = (0.3, 0.9);
const BRIGHT: (f32, f32) = (0.11, 0.52);
const ARCS: usize = 2;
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
    /// Which side its crescent is on, with how much light there is in it.
    crescent: (f32, f32),
    arcs: [Arc; ARCS],
    /// What the waves, the crescent and the arcs come to on the whole.
    mean: f32,
}

/// A thin bright line, part of a circle that is larger than the disc.
#[derive(Copy, Clone, Debug, Default)]
struct Arc {
    /// Where the middle of its circle is, the direction to it, and its radius.
    from: (f32, f32),
    to: (f32, f32),
    radius: f32,
    thin: f32,
    /// How far to both sides it goes on, and how much more light it has.
    long: f32,
    bright: f32,
}

impl Arc {
    fn new(r: &mut Rng, much: f32) -> Arc {
        let mut some = |of: (f32, f32)| of.0 * (of.1 / of.0).powf(r.f());
        let (away, thin, long, bright) = (some(AWAY), some(THIN), some(ARC), some(BRIGHT));
        let (turn, across) = (TAU * r.f(), 1.4 * r.f() - 0.7);
        Arc { from: (away * turn.cos(), away * turn.sin()), to: (turn.cos(), turn.sin()), radius: away + across, thin, long, bright: much * bright }
    }

    /// How much more light there is by it.
    #[inline(always)]
    fn at(&self, x: Fx8, y: Fx8) -> Fx8 {
        let (dx, dy) = (x - self.from.0, y - self.from.1);
        let off = ((dx * dx + dy * dy).sqrt() - self.radius) * (1.0 / self.thin);
        let along = (y * self.to.0 - x * self.to.1).abs() * (-1.0 / self.long) + 1.3;
        (off * off * -1.0).exp() * along.max(Fx8::zero()).min(Fx8::one()) * self.bright
    }

    /// The same seen in the disc of a lamp whose image is `soft` in radius.
    fn behind(mut self, soft: f32) -> Arc {
        let wide = self.thin.hypot(0.7 * soft);
        self.bright *= self.thin / wide;
        self.thin = wide;
        self
    }

    /// Its mean over the pupil.
    fn mean(&self) -> f32 {
        const N: usize = 40;
        let points = (0..N * N).map(|n| [n % N, n / N].map(|i| (i as f32 + 0.5) / N as f32 * 2.0 - 1.0)).filter(|[x, y]| x * x + y * y < 1.0);
        let (sum, all) = points.fold((0.0, 0), |(sum, all), [x, y]| (sum + self.at(Fx8::splat(x), Fx8::splat(y)).lane(0), all + 1));
        sum / all as f32
    }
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
        let (has, turn, strong) = (r.f() < cam.make.crescents, TAU * r.f(), CRESCENT.0 * (CRESCENT.1 / CRESCENT.0).powf(r.f()));
        let crescent = if has { (cam.flaws * strong * turn.cos(), cam.flaws * strong * turn.sin()) } else { (0.0, 0.0) };
        // Numbers are drawn for as many arcs as there are crescents, and few of them are kept: so all
        // else about a lamp is the same however many that is.
        let arcs = from_fn(|_| {
            let lot = r.f();
            let arc = if lot < 0.8 * cam.make.crescents { Arc::new(&mut r, cam.flaws) } else { Arc::default() };
            if lot < cam.make.lines / ARCS as f32 { arc } else { Arc::default() }
        });
        Uneven { slope, saddle, waves, crescent, arcs, ..Uneven::default() }.behind(0.0)
    }

    /// How much of its crescent there is at a point of the pupil, for one that points to the
    /// direction `(a, b)`: `r2` is the square of how far out it is, and `on` how far to that side.
    #[inline(always)]
    fn crescent(r2: Fx8, on: Fx8) -> Fx8 {
        let out = ((r2 - BEGINS * BEGINS) * (1.0 / (1.0 - BEGINS * BEGINS))).max(Fx8::zero());
        let side = on.max(Fx8::zero());
        out * out * side * side
    }

    /// The mean of that over the pupil.
    fn crescent_mean() -> f32 {
        let (inside, ring) = (BEGINS * BEGINS, 1.0 - BEGINS * BEGINS);
        0.25 * ring * (inside / 3.0 + 0.25 * ring)
    }

    /// The same as it is seen in the disc of a lamp whose own image is `soft` in radius, by
    /// that of the disc: the finer patches are the less of them it leaves.
    pub fn behind(mut self, soft: f32) -> Uneven {
        for w in &mut self.waves {
            w.deep *= (-0.125 * (w.a * w.a + w.b * w.b) * soft * soft).exp();
        }
        // One as thin as that is blurred away by a lamp a fifth as large as its disc.
        let left = 1.0 / (1.0 + (soft / 0.1).powi(2));
        self.crescent = (self.crescent.0 * left, self.crescent.1 * left);
        self.arcs = self.arcs.map(|a| if a.bright > 0.0 { a.behind(soft) } else { a });
        let arcs: f32 = self.arcs.iter().filter(|a| a.bright > 0.0).map(Arc::mean).sum();
        self.mean = self.waves.iter().map(Wave::mean).sum::<f32>() + self.crescent.0.hypot(self.crescent.1) * Uneven::crescent_mean() + arcs;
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
        for a in self.arcs.iter().filter(|a| a.bright > 0.01) {
            more += a.at(x, y);
        }
        let strong = self.crescent.0.hypot(self.crescent.1);
        if strong > 0.01 {
            more += Uneven::crescent(x * x + y * y, (x * self.crescent.0 + y * self.crescent.1) * (1.0 / strong)) * strong;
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

    /// Thin lines across a disc: bright where they are, nothing beside them, and none of the light
    /// of the lamp is new. A lamp that is not small beside its disc shows none. With a lens that is
    /// told by a number few lamps have one, and what else they are does not go by how many do.
    #[test]
    fn some_have_lines_across() {
        let make = em_scene::Make { crescents: 0.6, lines: 2.0, uneven: 0.0, ..em_scene::Make::default() };
        let of = |id: u64| Uneven { crescent: (0.0, 0.0), ..Uneven::of(id, &Camera { make, ..with(1.0) }) }.behind(0.0);
        let points: Vec<(f32, f32)> = (0..6000).map(|i| (((i as f32 + 0.5) / 6000.0).sqrt(), i as f32 * 2.399_963)).map(|(r, t)| (r * t.cos(), r * t.sin())).collect();
        let light = |lamp: &Uneven| -> Vec<f32> { points.iter().map(|(x, y)| lamp.at(Fx8::splat(*x), Fx8::splat(*y)).lane(0)).collect() };
        let some: Vec<Uneven> = (0..60).map(of).filter(|l| l.arcs.iter().any(|a| a.bright > 0.0)).collect();
        assert!((25..55).contains(&some.len()), "{}", some.len());
        for lamp in &some {
            let all = light(lamp);
            let (mean, most) = (all.iter().sum::<f32>() / all.len() as f32, all.iter().copied().fold(0.0, f32::max));
            let wide = all.iter().filter(|v| **v > 1.05).count() as f32 / all.len() as f32;
            assert!((mean - 1.0).abs() < 0.006 && most > 1.06 && wide < 0.2, "{mean} {most} {wide}");
            assert!(light(&lamp.behind(0.5)).iter().all(|v| *v < 0.4 * (most - 1.0) + 1.0));
        }
        let mut few = 0;
        for id in 0..99 * 40 {
            let make = em_scene::Make::number(id as u32 % 99 + 1, 2.8).0;
            let [as_is, none, all] = [make.lines, 0.0, 2.0].map(|lines| Uneven::of(id, &Camera { make: em_scene::Make { lines, ..make }, ..with(1.0) }));
            few += as_is.arcs.iter().any(|a| a.bright > 0.0) as u32;
            assert!(none.arcs.iter().all(|a| a.bright == 0.0));
            assert!([as_is, all].iter().all(|l| (l.slope, l.saddle, l.crescent) == (none.slope, none.saddle, none.crescent)));
            assert!(as_is.arcs.iter().zip(&all.arcs).all(|(a, b)| a.bright == 0.0 || (a.from, a.long) == (b.from, b.long)));
        }
        assert!((35..85).contains(&few), "{few}");
    }

    /// A few have a bright crescent along the rim on one side: as many as the lens is told,
    /// none with the ordinary one, and no lamp gives more light on the whole for it.
    #[test]
    fn some_have_a_crescent() {
        let make = em_scene::Make { crescents: 0.5, uneven: 0.0, ..em_scene::Make::default() };
        let of = |id: u64| Uneven { arcs: Default::default(), ..Uneven::of(id, &Camera { make, ..with(1.0) }) }.behind(0.0);
        let light = |lamp: &Uneven, r: f32, turn: f32| lamp.at(Fx8::splat(r * turn.cos()), Fx8::splat(r * turn.sin())).lane(0);
        let bright: Vec<Uneven> = (0..200).map(of).filter(|l| l.crescent != (0.0, 0.0)).collect();
        assert!((75..125).contains(&bright.len()), "{}", bright.len());
        assert!((0..200).all(|id| Uneven::of(id, &with(1.0)).crescent == (0.0, 0.0)));
        for lamp in &bright {
            let there = lamp.crescent.1.atan2(lamp.crescent.0);
            let (side, other, middle) = (light(lamp, 0.99, there), light(lamp, 0.99, there + 3.1), light(lamp, 0.5, there));
            assert!(side > 1.12 && (other - middle).abs() < 1e-3 && middle > 0.95, "{side} {other} {middle}");
            let all = (0..4000).map(|i| ((i as f32 + 0.5) / 4000.0).sqrt()).enumerate().map(|(i, r)| light(lamp, r, i as f32 * 2.399_963)).sum::<f32>() / 4000.0;
            assert!((all - 1.0).abs() < 2e-3, "{all}");
            // A lamp half as large as its disc shows none of it.
            let soft = lamp.behind(0.5);
            assert!(light(&soft, 0.99, there) < 1.05);
        }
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
