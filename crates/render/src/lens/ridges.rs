//! Fine rings in large blur discs, like those of a cut onion.
//!
//! One glass of a modern lens is pressed in a mould that was turned on a lathe,
//! and the tool has left ridges a few millionths of a millimetre high. In focus
//! nobody can tell. On the way to a blurred disc the light has room to gather
//! behind some ridges and to part behind others. How much it does goes by
//! Fresnel's number (`rings`), so that a disc shows some ten rings, no matter
//! which the tool has left most of.

use super::rings::{band_mean, over_bands};
use em_base::hash::{combine, Rng};
use em_base::{Fx8, V3x8, V3};
use em_scene::Make;
use std::array::from_fn;
use std::f32::consts::{PI, TAU};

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

/// The dot in their middle, where the tool lifted off: its radius.
const DOT: f32 = 0.03;

/// How much brighter each group makes it than it would be, and how far the dot delays
/// the light.
pub struct Table {
    rows: Vec<[Groups; ACROSS + 1]>,
    dot: f32,
}

/// How many ridges there are to the radius, `at` 0 to 1 of all kinds.
fn fine(at: f32) -> f32 {
    FINE.0 * (FINE.1 / FINE.0).powf(at)
}

impl Table {
    pub fn new(make: &Make) -> Table {
        let mut r = Rng::new(if make.seed == 0 { 0x6f6e_696f } else { combine(0x6f6e_696f, make.seed) });
        let kinds: Vec<(f32, f32, f32)> = (0..KINDS)
            .map(|k| {
                let many = fine((k as f32 + r.f()) / KINDS as f32);
                let flat = (USUAL / many).powf(if many > USUAL { 0.8 } else { -2.0 });
                (many, make.ridges * HIGH * flat * r.gauss(), TAU * r.f())
            })
            .collect();
        // How far each has turned from ring to ring of the table is the same in all rows.
        let turned: Vec<[f32; KINDS]> = (0..=ACROSS).map(|x| from_fn(|k| (TAU * kinds[k].0 * (x as f32 * FAR / ACROSS as f32) + kinds[k].2).cos())).collect();
        let row = |j: usize| {
            let number = NUMBERS.0 * 2f32.powf(j as f32 / ROWS);
            // What each kind does to a band of colour at this number.
            let deep: Vec<V3> = kinds.iter().map(|(many, high, _)| over_bands(|wave| 2.0 * high * (PI * many * many * wave / (number * band_mean())).sin())).collect();
            from_fn(|x| {
                let mut all = [V3::ZERO; GROUPS];
                for (k, deep) in deep.iter().enumerate() {
                    all[k * GROUPS / KINDS] += *deep * turned[x][k];
                }
                all
            })
        };
        Table { rows: (0..=((NUMBERS.1 / NUMBERS.0).log2() * ROWS) as usize + 1).map(row).collect(), dot: make.dot }
    }

    /// How much brighter the dot makes it so `far` from the middle: a bump that light
    /// is a little late behind gathers it, and there are rings around that
    /// (`dust::shadow` has the same for what keeps light out).
    fn lit(&self, far: f32, number: f32, soft: f32) -> V3 {
        let own = DOT * DOT;
        over_bands(|wave| {
            let (wide, bent) = (own + 0.5 * soft * soft, wave / (band_mean() * PI * number));
            let whole = wide * wide + bent * bent;
            let (sin, cos) = (far * far * bent / whole).sin_cos();
            2.0 * self.dot * own / whole * (-far * far * wide / whole).exp() * (bent * cos - wide * sin)
        })
    }
}

/// The rings of one disc: how bright it is from the middle of that glass outwards,
/// or nothing if there are none.
pub struct Ridges(Vec<V3>);

impl Ridges {
    /// Those with Fresnel's `number`, at f/2. The lamp has an image of the radius
    /// `soft`, in radii of the pupil there, which blurs the rings, the finest first.
    pub fn new(table: &Table, number: f32, soft: f32) -> Ridges {
        let left: [f32; GROUPS] = from_fn(|g| (-0.5 * (PI * fine((g as f32 + 0.5) / GROUPS as f32) * soft).powi(2)).exp());
        if number < NUMBERS.0 || left[0] < 0.02 {
            return Ridges(vec![]);
        }
        let y = (number.min(NUMBERS.1) / NUMBERS.0).log2() * ROWS;
        let (rows, on) = (&table.rows[y as usize..], y.fract());
        let of = |i: usize| {
            let dot = if table.dot != 0.0 { table.lit(i as f32 * FAR / ACROSS as f32, number, soft) } else { V3::ZERO };
            (0..GROUPS).fold(dot, |sum, g| sum + rows[0][i][g] * (left[g] * (1.0 - on)) + rows[1][i][g] * (left[g] * on))
        };
        // Deep ones add up like delays do, and never take more light than there is.
        Ridges((0..=ACROSS).map(|i| of(i).map(f32::exp)).collect())
    }

    /// Where the light has come by `far` from the middle, in the same radii.
    pub fn at(&self, far: Fx8) -> V3x8 {
        if self.0.is_empty() {
            return V3x8::one();
        }
        let x = ((far * (1.0 / FAR)).min(Fx8::splat(0.9999)) * ACROSS as f32).to_array();
        V3x8::from_lanes(|l| {
            let (i, on) = (x[l] as usize, x[l].fract());
            self.0[i] * (1.0 - on) + self.0[i + 1] * on
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_discs_have_faint_rings_and_all_their_light() {
        for number in [8.0f32, 40.0, 150.0, 300.0, 1000.0, 5000.0] {
            let of = |soft: f32| {
                let rings = Ridges::new(&Table::new(&Make::default()), number, soft);
                let (mut sum, mut squares, mut area) = (0.0, 0.0, 0.0);
                for i in 0..2000 {
                    let far = (i as f32 + 0.5) / 2000.0;
                    let off = rings.at(Fx8::splat(far)).lane(0).y - 1.0;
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
