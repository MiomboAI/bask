//! Fine rings in large blur discs, like those of a cut onion.
//!
//! One glass of some lenses is pressed in a mould that was turned on a lathe. The tool
//! has a round tip and moves on by the same step with every turn, so it leaves groove
//! after groove with a sharp ridge between them, a few millionths of a millimetre
//! high. In focus nobody can tell. On the way to a blurred disc the light of a groove
//! parts a little, and some of it gathers behind the ridges: the disc is even but for
//! thin lines. How much there is of that goes by Fresnel's number (`rings`).

use super::rings::{band_mean, over_bands};
use super::zones::Zones;
use em_base::hash::{combine, Rng};
use em_base::{Fx8, V3x8, V3};
use em_scene::Make;
use std::array::from_fn;
use std::f32::consts::{PI, TAU};

/// A row of grooves is made of so many waves, each as many times as fine as the first,
/// of which those go together that a lamp blurs about alike.
const WAVES: usize = 6;
const GROUPS: usize = 4;
const GROUP: [usize; WAVES] = [0, 1, 2, 2, 3, 3];
const MIDDLE: [f32; GROUPS] = [1.0, 2.0, 3.4, 5.4];
/// No table shows more of them to the radius.
const FINEST: f32 = 90.0;

/// Steps of the tool differ by this share, and ridges in height by this factor.
const DRIFT: f32 = 0.03;
const HEIGHTS: f32 = 1.5;
/// How uneven the rings of a lens with `ridges` 1 make a disc with one of these numbers.
const UNEVEN: f32 = 0.03;
const LARGE: (f32, f32) = (150.0, 600.0);

/// Rows by Fresnel's number at f/2, so many for every doubling, and how far out
/// they go, in radii of the pupil there.
const NUMBERS: (f32, f32) = (6.0, 6000.0);
const ROWS: f32 = 8.0;
const ACROSS: usize = 512;
const FAR: f32 = 2.0;

type Groups = [V3; GROUPS];

/// The dot in their middle, where the tool lifted off: its radius.
const DOT: f32 = 0.03;

/// How much brighter each group makes it than it would be, and how far the dot delays
/// the light.
pub struct Table {
    rows: Vec<[Groups; ACROSS + 1]>,
    /// Ridges to the radius.
    many: f32,
    dot: f32,
    /// What polishing has made of them on another glass.
    zones: Option<Zones>,
}

impl Table {
    pub fn new(make: &Make) -> Table {
        let zones = Zones::new(make);
        if make.ridges == 0.0 {
            return Table { rows: vec![], many: make.feed, dot: 0.0, zones };
        }
        let mut r = Rng::new(combine(0x6f6e_696f, make.seed));
        let slow: [(f32, f32, f32); 3] = from_fn(|_| (0.5 + 2.0 * r.f(), TAU * r.f(), r.gauss()));
        let heights: Vec<f32> = (0..(make.feed * FAR * 1.5) as usize + 4).map(|_| HEIGHTS.powf(r.gauss())).collect();
        // How far it is from one ridge to the next, and how high they are there.
        let near = |x: usize| {
            let far = x as f32 * FAR / ACROSS as f32;
            let late: f32 = slow.iter().map(|(often, from, much)| much / (3f32.sqrt() * TAU * often) * (TAU * often * far + from).sin()).sum();
            let step = (make.feed * (far + DRIFT * late) + 0.5).max(0.0);
            let (last, on) = ((step as usize).min(heights.len() - 2), step.fract());
            (on, heights[last] * (1.0 - on) + heights[last + 1] * on)
        };
        let near: Vec<(f32, f32)> = (0..=ACROSS).map(near).collect();
        let waves: Vec<f32> = (1..=WAVES).map(|k| k as f32).filter(|k| k * make.feed <= FINEST).collect();
        let row = |j: usize| -> [Groups; ACROSS + 1] {
            let number = NUMBERS.0 * 2f32.powf(j as f32 / ROWS);
            // What each wave does to a band of colour at this number.
            let deep: Vec<V3> = waves.iter().map(|k| over_bands(|wave| (PI * (k * make.feed).powi(2) * wave / (number * band_mean())).sin() / (k * k))).collect();
            from_fn(|x| {
                let mut all = [V3::ZERO; GROUPS];
                for ((k, deep), group) in waves.iter().zip(&deep).zip(GROUP) {
                    all[group] += *deep * ((TAU * k * near[x].0).cos() * near[x].1);
                }
                all
            })
        };
        let mut rows: Vec<_> = (0..=((NUMBERS.1 / NUMBERS.0).log2() * ROWS) as usize + 1).map(row).collect();
        // As uneven as wanted over the pupil at f/2, on average over the numbers of large
        // discs: by itself a feed may show no trace at one of them.
        let of = |number: f32| ((number / NUMBERS.0).log2() * ROWS) as usize;
        let large = rows[of(LARGE.0)..of(LARGE.1)].iter().flat_map(|row| row[..ACROSS / FAR as usize].iter().enumerate());
        let (squares, area) = large.fold((0.0, 0.0), |(s, a), (x, all)| (s + all.iter().map(|v| v.y).sum::<f32>().powi(2) * x as f32, a + x as f32));
        let high = make.ridges * UNEVEN / (squares / area).sqrt().max(1e-9);
        rows.iter_mut().flatten().flatten().for_each(|v| *v = *v * high);
        Table { rows, many: make.feed, dot: make.dot, zones }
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
        let left: [f32; GROUPS] = from_fn(|g| (-0.5 * (PI * table.many * MIDDLE[g] * soft).powi(2)).exp());
        let ridges = !table.rows.is_empty() && left[0] >= 0.02;
        if number < NUMBERS.0 || !ridges && table.zones.is_none() {
            return Ridges(vec![]);
        }
        let y = (number.min(NUMBERS.1) / NUMBERS.0).log2() * ROWS;
        let (rows, on) = (table.rows.get(y as usize..).unwrap_or(&[]), y.fract());
        let of = |i: usize| {
            let far = i as f32 * FAR / ACROSS as f32;
            let zones = table.zones.as_ref().map_or(V3::ZERO, |z| z.lit(far, number, soft));
            if !ridges {
                return zones;
            }
            let dot = if table.dot != 0.0 { table.lit(far, number, soft) } else { V3::ZERO };
            (0..GROUPS).fold(zones + dot, |sum, g| sum + rows[0][i][g] * (left[g] * (1.0 - on)) + rows[1][i][g] * (left[g] * on))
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

    /// The light of a disc from its middle outwards, less one: its mean, its spread, and
    /// whether bright lines stand out (above 0) or dark ones.
    fn disc(make: &Make, number: f32, soft: f32) -> (f32, f32, f32) {
        let rings = Ridges::new(&Table::new(make), number, soft);
        let all: Vec<(f32, f32)> = (0..2000).map(|i| (i as f32 + 0.5) / 2000.0).map(|far| (rings.at(Fx8::splat(far)).lane(0).y - 1.0, far)).collect();
        let mean = |of: &dyn Fn(f32) -> f32| all.iter().map(|(v, w)| of(*v) * w).sum::<f32>() / all.iter().map(|v| v.1).sum::<f32>();
        let off = mean(&|v| v);
        let spread = mean(&|v| (v - off).powi(2)).sqrt();
        (off, spread, mean(&|v| (v - off).powi(3)) / spread.max(1e-9).powi(3))
    }

    #[test]
    fn large_discs_have_faint_rings_and_all_their_light() {
        for feed in [6.0, 12.0, 25.0, 40.0] {
            let make = Make { ridges: 1.0, feed, seed: 3, ..Make::default() };
            for number in [8.0f32, 40.0, 150.0, 300.0, 1000.0, 5000.0] {
                let (off, rings, _) = disc(&make, number, 0.0);
                assert!(off.abs() < 0.015 && rings < 0.12, "{feed}, {number}: {off} {rings}");
            }
            let large = [150.0, 210.0, 300.0, 420.0, 600.0].map(|n| disc(&make, n, 0.0).1.powi(2)).iter().sum::<f32>() / 5.0;
            assert!((0.6..1.6).contains(&(large.sqrt() / UNEVEN)), "{feed}: {}", large.sqrt());
            // A wide lamp has none, and a lens without ridges neither.
            assert!(disc(&make, 300.0, 0.5).1 < 1e-3 && disc(&Make { ridges: 0.0, ..make }, 300.0, 0.0).1 == 0.0);
        }
    }

    /// Light that is not yet far from wide grooves is even, with thin bright lines.
    #[test]
    fn ridges_are_lines_and_no_waves() {
        for seed in 1..6 {
            let make = Make { ridges: 1.0, feed: 7.0, seed, ..Make::default() };
            let (_, _, bright) = disc(&make, 600.0, 0.0);
            assert!(bright > 1.0, "{seed}: {bright}");
        }
    }
}
