//! Fine rings in large blur discs, like those of a cut onion.
//!
//! One glass of a modern lens is pressed in a mould that was turned on a lathe,
//! and the tool has left ridges a few millionths of a millimetre high. In focus
//! nobody can tell. On the way to a blurred disc the light has room to gather
//! behind some ridges and to part behind others. How much it does goes by
//! Fresnel's number (`rings`), so that a disc shows some ten rings, no matter
//! which the tool has left most of.

use crate::rings::{band_mean, over_bands};
use em_base::hash::Rng;
use em_base::V3;
use std::array::from_fn;
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

/// So many kinds of ridges, as many to the radius of the pupil at f/2.
const KINDS: usize = 28;
const FINE: (f32, f32) = (3.0, 60.0);
/// How far a kind of ten to the radius delays the light, in radians. Finer ones
/// are flatter; wider ones are faults that the maker of the mould can measure, and
/// has polished away.
const HIGH: f32 = 0.026;
const USUAL: f32 = 10.0;

/// Kinds that a lamp blurs about alike go together.
const GROUPS: usize = 4;

/// Rows by Fresnel's number at f/2, so many for every doubling, and how far out
/// they go, in radii of the pupil there.
const NUMBERS: (f32, f32) = (6.0, 6000.0);
const ROWS: f32 = 8.0;
const ACROSS: usize = 256;
const FAR: f32 = 2.0;

type Groups = [V3; GROUPS];

/// How much brighter each group makes it than it would be.
struct Table(Vec<[Groups; ACROSS + 1]>);

/// How many ridges there are to the radius, `at` 0 to 1 of all kinds.
fn fine(at: f32) -> f32 {
    FINE.0 * (FINE.1 / FINE.0).powf(at)
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let mut r = Rng::new(0x6f6e_696f);
    let kinds: Vec<(f32, f32, f32)> = (0..KINDS)
        .map(|k| {
            let many = fine((k as f32 + r.f()) / KINDS as f32);
            let flat = (USUAL / many).powf(if many > USUAL { 0.8 } else { -2.0 });
            (many, HIGH * flat * r.gauss(), TAU * r.f())
        })
        .collect();
    let row = |j: usize| {
        let number = NUMBERS.0 * 2f32.powf(j as f32 / ROWS);
        // What each kind does to a band of colour at this number.
        let deep: Vec<V3> = kinds.iter().map(|(many, high, _)| over_bands(|wave| 2.0 * high * (PI * many * many * wave / (number * band_mean())).sin())).collect();
        from_fn(|x| {
            let far = x as f32 * FAR / ACROSS as f32;
            let mut all = [V3::ZERO; GROUPS];
            for (k, ((many, _, turn), deep)) in kinds.iter().zip(&deep).enumerate() {
                all[k * GROUPS / KINDS] += *deep * (TAU * many * far + turn).cos();
            }
            all
        })
    };
    Table((0..=((NUMBERS.1 / NUMBERS.0).log2() * ROWS) as usize + 1).map(row).collect())
});

/// How bright it is where the light has come by `far` from the middle of that
/// glass, both in radii of the pupil at f/2 and with Fresnel's `number` for it. The
/// lamp has an image of the radius `soft`, which blurs the rings, the finest first.
pub fn at(far: f32, number: f32, soft: f32) -> V3 {
    let left: [f32; GROUPS] = from_fn(|g| (-0.5 * (PI * fine((g as f32 + 0.5) / GROUPS as f32) * soft).powi(2)).exp());
    if number < NUMBERS.0 || left[0] < 0.02 {
        return V3::ONE;
    }
    let (y, x) = ((number.min(NUMBERS.1) / NUMBERS.0).log2() * ROWS, (far / FAR).min(0.9999) * ACROSS as f32);
    let (j, i) = (y as usize, x as usize);
    let sum = |groups: &Groups| groups.iter().zip(left).fold(V3::ZERO, |sum, (g, left)| sum + *g * left);
    let line = |j: usize| sum(&TABLE.0[j][i]) * (1.0 - x.fract()) + sum(&TABLE.0[j][i + 1]) * x.fract();
    (V3::ONE + line(j) * (1.0 - y.fract()) + line(j + 1) * y.fract()).max(V3::ZERO)
}

#[cfg(test)]
mod tests {
    #[test]
    fn large_discs_have_faint_rings_and_all_their_light() {
        for number in [8.0f32, 40.0, 150.0, 300.0, 1000.0, 5000.0] {
            let of = |soft: f32| {
                let (mut sum, mut squares, mut area) = (0.0, 0.0, 0.0);
                for i in 0..2000 {
                    let far = (i as f32 + 0.5) / 2000.0;
                    let off = super::at(far, number, soft).y - 1.0;
                    sum += off * far;
                    squares += off * off * far;
                    area += far;
                }
                (sum / area, (squares / area).sqrt())
            };
            let (off, rings) = of(0.0);
            // Small discs have the fewest: only wide ridges would show in them.
            assert!(off.abs() < 0.015 && (0.008..0.13).contains(&rings), "{number}: {off} {rings}");
            // A wide lamp has none.
            assert!(of(0.5).1 < 1e-3);
        }
    }
}
