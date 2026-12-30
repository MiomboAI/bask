//! Dust on the glass of a lens.
//!
//! It takes hardly any light, and no picture shows it. But the disc of a small
//! lamp far out of focus is a picture of the lens itself, as the lamp shines
//! through it, and there one or two of them are. Only the largest are dark spots. On its way
//! to the film light is bent around the others, and those are faint rings with a
//! bright middle. Few specks lie where the iris is: light for another place on the
//! film passes another part of the outer glasses, so no two discs show the same.

use super::strokes::{Lines, Stroke};
use em_base::hash::{combine, Rng};
use em_base::{Fx8, LANES};
use em_scene::Make;
use std::array::from_fn;
use std::f32::consts::{PI, TAU};

/// Lengths are in radii of the pupil at f/2.
pub struct Speck {
    at: (f32, f32),
    radius: f32,
    /// Share of the light that it takes.
    dark: f32,
    /// How far light for the side of the picture passes from that for its middle,
    /// on the glass that the speck lies on.
    shift: f32,
}

/// So many specks lie on an ordinary lens, as far out as light for a corner passes at
/// f/1.4.
const SPECKS: f32 = 60.0;
pub const FAR: f32 = 2.5;
/// The outer glasses of a lens before and behind the iris, and two inner ones,
/// which gather less.
pub const GLASSES: [f32; 6] = [0.9, 0.9, 0.9, -0.75, -0.75, 0.3];
/// The smallest speck, and the largest that nobody has wiped off: from an ordinary lens,
/// and from one that somebody has used for years.
const SIZES: (f32, f32) = (0.008, 0.03);
const LARGEST: f32 = 0.07;

/// What lies on a used lens and is larger than this is seldom round: two to six crumbs that
/// hang together, in one of three as they fell, else along a line.
const CRUMBS: f32 = 0.016;

/// Those on one lens.
pub fn specks(make: &Make) -> Vec<Speck> {
    let used = make.seed != 0;
    let mut r = Rng::new(if used { combine(0x6475_7374, make.seed) } else { 0x6475_7374 });
    let (largest, darkest) = if used { (LARGEST, 0.9) } else { (SIZES.1, 0.43) };
    let whole: Vec<Speck> = (0..(SPECKS * make.dust) as usize)
        .map(|_| {
            let (far, turn) = (FAR * r.f().sqrt(), TAU * r.f());
            Speck {
                at: (far * turn.cos(), far * turn.sin()),
                radius: (SIZES.0 * (1.0 - r.f()).powf(-0.6)).min(largest),
                // Most are thin and let nearly all of it through.
                dark: 0.03 + (darkest - 0.03) * r.f().powi(3),
                shift: GLASSES[(r.f() * GLASSES.len() as f32) as usize],
            }
        })
        .collect();
    let crumbs = |s: Speck| if used && s.radius > CRUMBS { crumbled(&s, &mut r) } else { vec![s] };
    whole.into_iter().flat_map(crumbs).collect()
}

/// A speck in pieces, which cover about as much as it did.
fn crumbled(s: &Speck, r: &mut Rng) -> Vec<Speck> {
    let (many, turn) = (2 + (5.0 * r.f()) as usize, TAU * r.f());
    let long = if r.f() < 0.33 { 1.0 } else { 2.2 };
    let size = s.radius * 1.15 / (many as f32).sqrt();
    let mut one = || {
        let (along, across) = (r.gauss() * 0.75 * long * s.radius, r.gauss() * 0.75 / long * s.radius);
        let at = (s.at.0 + along * turn.cos() - across * turn.sin(), s.at.1 + along * turn.sin() + across * turn.cos());
        Speck { at, radius: (size * (0.6 + 0.9 * r.f())).min(0.9 * s.radius), dark: (s.dark * (0.6 + 0.8 * r.f())).min(0.95), shift: s.shift }
    };
    (0..many).map(|_| one()).collect()
}

/// What less than this of the light makes brighter or darker nobody sees.
const FAINT: f32 = 1.5e-3;

/// The wave behind something that is dark in its middle and fades like a bell, once it has
/// got to the film: the square of its radius is a number with an imaginary part there, the
/// larger the smaller Fresnel's number is. Blurring it with the image of a lamp of the
/// radius `soft` adds to the real part. What is taken from a wave of strength 1 at the
/// squared distance `r2` goes by `exp(-r2 (near + i late))`.
pub struct Spread {
    near: f32,
    late: f32,
}

impl Spread {
    pub fn of(radius: f32, number: f32, soft: f32) -> Spread {
        let (wide, bent) = (radius * radius + 0.5 * soft * soft, 1.0 / (PI * number));
        let whole = wide * wide + bent * bent;
        Spread { near: wide / whole, late: -bent / whole }
    }

    /// How large `near + i late` is, and its angle.
    pub fn strong(&self) -> f32 {
        self.near.hypot(self.late)
    }

    pub fn phase(&self) -> f32 {
        self.late.atan2(self.near)
    }

    /// How far out it can be told from nothing if it takes that much in its middle.
    pub fn reach(&self, most: f32) -> f32 {
        ((most / FAINT).ln().max(0.0) / self.near).sqrt()
    }

    /// Share of the light that is left if as much as `deep` is taken from the wave in the
    /// middle, a part `turn` of a wave late.
    #[inline(always)]
    pub fn passes(&self, r2: Fx8, deep: f32, turn: f32) -> Fx8 {
        let e = (r2 * -self.near).exp() * deep;
        let (_, cos) = (r2 * -self.late + turn).sin_cos();
        Fx8::one() - e * cos * 2.0 + e * e
    }
}

/// That of a speck, which spreads to all sides.
struct Shadow {
    spread: Spread,
    deep: f32,
    turn: f32,
}

impl Shadow {
    fn of(s: &Speck, number: f32, soft: f32) -> Shadow {
        let spread = Spread::of(s.radius, number, soft);
        Shadow { deep: s.dark * s.radius * s.radius * spread.strong(), turn: spread.phase(), spread }
    }
}

/// Shadows of specks in one disc, by eights, and those of hairs and scratches.
pub struct Dust(Vec<Eight>, Lines);

struct Eight {
    at: [Fx8; 2],
    shift: Fx8,
    far: Fx8,
    each: [Shadow; LANES],
}

impl Dust {
    /// `number` is Fresnel's for the disc at f/2 (`rings`), and `soft` the radius of the
    /// image of the lamp.
    pub fn new(specks: &[Speck], strokes: &[Stroke], number: f32, soft: f32) -> Dust {
        let shown = |s: &Speck| {
            let shadow = Shadow::of(s, number, soft);
            (s.at, s.shift, shadow.spread.reach(2.0 * shadow.deep), shadow)
        };
        let mut shown: Vec<_> = specks.iter().map(shown).filter(|s| s.2 > 0.0).collect();
        while shown.len() % LANES != 0 {
            shown.push(((0.0, 0.0), 0.0, f32::NEG_INFINITY, Shadow { spread: Spread { near: 1.0, late: 0.0 }, deep: 0.0, turn: 0.0 }));
        }
        let mut all = shown.into_iter();
        let mut eights = vec![];
        while all.len() > 0 {
            let some: [_; LANES] = from_fn(|_| all.next().expect("eight of them"));
            let of = |f: &dyn Fn(usize) -> f32| Fx8::from_array(from_fn(f));
            let (at, shift, far) = ([of(&|l| some[l].0 .0), of(&|l| some[l].0 .1)], of(&|l| some[l].1), of(&|l| some[l].2));
            eights.push(Eight { at, shift, far, each: some.map(|s| s.3) });
        }
        Dust(eights, Lines::new(strokes, number, soft))
    }

    /// Share of the light that dust lets through on the way by the pupil points `(x,
    /// y)` to `(hx, hy)` on the film.
    pub fn passes(&self, (x, y): (Fx8, Fx8), (hx, hy): (Fx8, Fx8)) -> Fx8 {
        // The points lie side by side: what is far from their middle is far from all.
        let middle = |v: Fx8| ((v.least() + v.most()) * 0.5, (v.most() - v.least()) * 0.5);
        let ([(px, wide), (py, high)], [(fx, more), (fy, up)]) = ([x, y].map(middle), [hx, hy].map(middle));
        let around = wide.hypot(high) + more.hypot(up);
        let mut left = self.1.pass((x, y), (hx, hy), (px, py), (fx, fy), around);
        for s in &self.0 {
            let (dx, dy) = (s.shift * fx + px - s.at[0], s.shift * fy + py - s.at[1]);
            let near = (dx * dx + dy * dy).sqrt().lt(s.far + around);
            for l in near.each() {
                let shift = s.shift.lane(l);
                let (dx, dy) = (x + hx * shift - s.at[0].lane(l), y + hy * shift - s.at[1].lane(l));
                left *= s.each[l].spread.passes(dx * dx + dy * dy, s.each[l].deep, s.each[l].turn);
            }
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The disc of a lamp at `field`, row by row.
    fn disc(field: f32, number: f32, soft: f32) -> Vec<f32> {
        const N: i32 = 64;
        let at = |i: i32| (i as f32 + 0.5) / N as f32 * 2.0 - 1.0;
        let all = (0..N * N).map(|i| (at(i % N), at(i / N))).filter(|(x, y)| x * x + y * y < 1.0);
        let s = Fx8::splat;
        let dust = Dust::new(&specks(&Make::default()), &[], number, soft);
        all.map(|(x, y)| dust.passes((s(x), s(y)), (s(field), s(0.0))).lane(0)).collect()
    }

    fn mean(v: &[f32]) -> f32 {
        v.iter().sum::<f32>() / v.len() as f32
    }

    #[test]
    fn dust_shows_in_large_discs_only_and_takes_no_light() {
        let all = |number: f32, soft: f32| (-2..=2).flat_map(|k| disc(k as f32 * 0.4, number, soft)).collect::<Vec<_>>();
        let (large, small) = (all(400.0, 0.0), all(3.0, 0.0));
        let least = |v: &[f32]| v.iter().copied().fold(1.0, f32::min);
        assert!(least(&large) < 0.96 && mean(&large) > 0.995, "{} {}", least(&large), mean(&large));
        assert!(least(&small) > 0.98, "{}", least(&small));
        assert!(least(&all(400.0, 0.4)) > 0.97, "a wide lamp");
    }

    /// Light finds its way around a small speck, and not around a large one.
    #[test]
    fn small_specks_are_rings_and_large_ones_spots() {
        let alone = |radius: f32, r: f32| {
            let speck = Speck { at: (0.0, 0.0), radius, dark: 0.9, shift: 0.0 };
            Dust::new(&[speck], &[], 500.0, 0.004).passes((Fx8::splat(r), Fx8::zero()), (Fx8::zero(), Fx8::zero())).lane(0)
        };
        let ring = 1.0 / 1000f32.sqrt();
        assert!(alone(0.01, 0.0) > 0.95 && alone(0.01, ring) < 0.85, "{} {}", alone(0.01, 0.0), alone(0.01, ring));
        assert!(alone(0.01, ring * 3f32.sqrt()) > 1.02 && alone(0.01, 0.6) == 1.0);
        assert!(alone(0.08, 0.0) < 0.1 && (alone(0.08, 0.3) - 1.0).abs() < 0.02, "{} {}", alone(0.08, 0.0), alone(0.08, 0.3));
    }

    /// What is large on a used lens is a few crumbs side by side, that cover about as much as
    /// one round speck would. The ordinary lens has none.
    #[test]
    fn large_specks_are_crumbs() {
        let one = Speck { at: (0.3, -0.2), radius: 0.05, dark: 0.7, shift: 0.0 };
        let mut r = Rng::new(7);
        let (mut cover, mut far) = (0.0, 0.0f32);
        for _ in 0..200 {
            let all = crumbled(&one, &mut r);
            assert!((2..=6).contains(&all.len()) && all.iter().all(|s| s.radius < one.radius && s.dark < 0.96));
            cover += all.iter().map(|s| (s.radius / one.radius).powi(2)).sum::<f32>() / 200.0;
            far = far.max(all.iter().map(|s| (s.at.0 - one.at.0).hypot(s.at.1 - one.at.1)).fold(0.0, f32::max));
        }
        assert!((0.9..2.2).contains(&cover) && (0.1..0.5).contains(&far), "{cover} {far}");
        assert_eq!(specks(&Make::default()).len(), SPECKS as usize);
        assert!(specks(&Make { seed: 3, ..Make::default() }).len() > SPECKS as usize);
    }

    #[test]
    fn no_two_discs_are_alike() {
        let (a, b) = (disc(-0.6, 400.0, 0.0), disc(0.5, 400.0, 0.0));
        let (ma, mb) = (mean(&a), mean(&b));
        let both = |f: &dyn Fn(f32, f32) -> f32| a.iter().zip(&b).map(|(a, b)| f(a - ma, b - mb)).sum::<f32>();
        let alike = both(&|a, b| a * b) / (both(&|a, _| a * a) * both(&|_, b| b * b)).sqrt();
        assert!(alike.abs() < 0.2, "{alike}");
    }
}
