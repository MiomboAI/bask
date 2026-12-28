//! Dust on the glass of a lens.
//!
//! It takes hardly any light, and no picture shows it. But the disc of a small
//! lamp far out of focus is a picture of the lens itself, as the lamp shines
//! through it, and every speck is a dot there. Few of them lie where the iris is:
//! light for another place on the film passes another part of the outer glasses,
//! so no two discs show the same.

use em_base::hash::Rng;
use em_base::Fx8;
use std::sync::LazyLock;

/// Lengths are in radii of the pupil at f/2.
struct Speck {
    at: (f32, f32),
    radius: f32,
    /// Share of the light that it takes.
    dark: f32,
    /// How far light for the side of the picture passes from that for its middle,
    /// on the glass that the speck lies on.
    shift: f32,
}

/// So many specks lie as far out as light for a corner passes at f/1.4.
const SPECKS: usize = 240;
const FAR: f32 = 2.5;
/// The outer glasses of a lens before and behind the iris, and two inner ones,
/// which gather less.
const GLASSES: [f32; 6] = [0.9, 0.9, 0.9, -0.75, -0.75, 0.3];
/// The smallest speck, and the largest that nobody has wiped off.
const SIZES: (f32, f32) = (0.005, 0.045);

static SPECKS_ON: LazyLock<Vec<Speck>> = LazyLock::new(|| {
    let mut r = Rng::new(0x6475_7374);
    (0..SPECKS)
        .map(|_| {
            let (far, turn) = (FAR * r.f().sqrt(), std::f32::consts::TAU * r.f());
            Speck {
                at: (far * turn.cos(), far * turn.sin()),
                radius: (SIZES.0 * (1.0 - r.f()).powf(-0.6)).min(SIZES.1),
                // Most are thin and let nearly all of it through.
                dark: 0.05 + 0.85 * r.f().powi(3),
                shift: GLASSES[(r.f() * GLASSES.len() as f32) as usize],
            }
        })
        .collect()
});

/// Share of the light that dust lets through on the way by the pupil points `(x,
/// y)` to `(hx, hy)` on the film. `number` is Fresnel's for the disc at f/2
/// (`rings`): light is bent around a speck too, so in small discs there is no
/// trace of it. Nor is there if the lamp is not so small: `soft` is the radius of
/// its image.
pub fn passes((x, y): (Fx8, Fx8), (hx, hy): (Fx8, Fx8), number: f32, soft: Fx8) -> Fx8 {
    let faint = |s: &Speck| 3.0 * number * s.radius * s.radius * s.dark < 0.02;
    let mut left = Fx8::one();
    if 3.0 * number * SIZES.1 * SIZES.1 < 0.02 {
        return left;
    }
    for s in SPECKS_ON.iter().filter(|s| !faint(s)) {
        let (dx, dy) = (x + hx * s.shift - s.at.0, y + hy * s.shift - s.at.1);
        let own = s.radius * s.radius;
        let bent = number * own;
        let wide = 0.5 * own * (1.0 + 0.3 / bent);
        let whole = Fx8::splat(wide) + soft * soft * 0.25;
        let deep = Fx8::splat(s.dark * (3.0 * bent).min(1.0) * wide) / whole;
        left *= Fx8::one() - deep * (-(dx * dx + dy * dy) / (whole * 2.0)).exp();
    }
    left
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
        all.map(|(x, y)| passes((s(x), s(y)), (s(field), s(0.0)), number, s(soft)).lane(0)).collect()
    }

    fn mean(v: &[f32]) -> f32 {
        v.iter().sum::<f32>() / v.len() as f32
    }

    #[test]
    fn dust_shows_in_large_discs_only_and_takes_no_light() {
        let all = |number: f32, soft: f32| (-2..=2).flat_map(|k| disc(k as f32 * 0.4, number, soft)).collect::<Vec<_>>();
        let (large, small) = (all(400.0, 0.0), all(3.0, 0.0));
        let least = |v: &[f32]| v.iter().copied().fold(1.0, f32::min);
        assert!(least(&large) < 0.85 && mean(&large) > 0.98, "{} {}", least(&large), mean(&large));
        assert_eq!(least(&small), 1.0);
        assert!(least(&all(400.0, 0.4)) > 0.97, "a wide lamp");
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
