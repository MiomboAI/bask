//! Fine rings in large blur discs, like those of a cut onion.
//!
//! One glass of some lenses is pressed in a mould that was turned on a lathe. The tool
//! has a round tip and moves on by the same step with every turn, so it leaves groove
//! after groove with a sharp ridge between them, a few millionths of a millimetre
//! high. In focus nobody can tell. On the way to a blurred disc the light of a groove
//! parts a little, and some of it gathers behind the ridges: the disc is even but for
//! thin lines. How much there is of that goes by Fresnel's number (`rings`).
//!
//! A tool that trembles, and the polishing that came afterwards, leave no ring whole. Some lenses
//! have thin circles all the way around, in others the rings are broken into pieces that lie around
//! one place like the grain of wood around a knot.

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
const DRIFT: f32 = 0.06;
const HEIGHTS: f32 = 1.8;
/// How uneven the rings of a lens with `ridges` 1 make a disc with one of these numbers. In 45
/// scenes laid out after photographs of lamps half of the discs have between 700 and 2,500.
const UNEVEN: f32 = 0.03;
const LARGE: (f32, f32) = (300.0, 1200.0);

/// Rows by Fresnel's number at f/2, so many for every doubling, and how far out
/// they go, in radii of the pupil there.
const NUMBERS: (f32, f32) = (6.0, 6000.0);
const ROWS: f32 = 8.0;
const ACROSS: usize = 512;
const FAR: f32 = 2.0;
/// However deep they are, light does not gather more than by this power of e.
const MOST: f32 = 1.5;
/// Rings of the open pupil, all as large, over which the light of a disc is summed up.
const PARTS: usize = 256;

type Groups = [V3; GROUPS];

/// Where a ring of a lens with `broken` 1 lies further out or in, by this share of the way to the
/// next, and by how much of itself it is stronger or weaker there.
const ASIDE: f32 = 0.16;
const PALER: f32 = 1.0;
/// Waves that say so, in all directions, and how many of them there are on the way from one ring to
/// the next: most pieces are one to three times as long as rings are apart.
const TREMBLES: usize = 8;
const OFTEN: (f32, f32) = (0.2, 0.8);
/// What polishing has left of the sharp tops of broken ridges: their finer waves are weaker by this
/// power of how many times as fine they are.
const ROUND: f32 = 1.0;

/// How rings are broken: waves across the glass and where each begins.
#[derive(Copy, Clone)]
struct Broken {
    waves: [(f32, f32, f32); TREMBLES],
    aside: f32,
    paler: f32,
}

impl Broken {
    fn new(make: &Make) -> Broken {
        let mut r = Rng::new(combine(0x6272_6f6b, make.seed));
        let even = make.broken * (2.0 / TREMBLES as f32).sqrt();
        let waves = from_fn(|_| {
            let (often, (sin, cos)) = (TAU * make.feed * (OFTEN.0 + (OFTEN.1 - OFTEN.0) * r.f()), (TAU * r.f()).sin_cos());
            (often * cos, often * sin, TAU * r.f())
        });
        Broken { waves, aside: ASIDE * even / make.feed, paler: PALER * even }
    }

    /// How much further out it is at a place of the glass, and how much stronger the ring is there.
    #[inline(always)]
    fn at(&self, x: Fx8, y: Fx8) -> (Fx8, Fx8) {
        let (aside, paler) = self.waves.iter().fold((Fx8::zero(), Fx8::zero()), |(a, b), (kx, ky, from)| {
            let (sin, cos) = (x * *kx + y * *ky + *from).sin_cos();
            (a + sin, b + cos)
        });
        (aside * self.aside, (paler * self.paler + 1.0).max(Fx8::zero()))
    }
}

/// How much brighter each group makes it than it would be.
pub struct Table {
    rows: Vec<[Groups; ACROSS + 1]>,
    /// Ridges to the radius.
    many: f32,
    broken: Option<Broken>,
    /// What polishing has made of them on another glass.
    zones: Option<Zones>,
}

impl Table {
    pub fn new(make: &Make) -> Table {
        let zones = Zones::new(make);
        if make.ridges == 0.0 {
            return Table { rows: vec![], many: make.feed, broken: None, zones };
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
            let deep: Vec<V3> = waves.iter().map(|k| over_bands(|wave| (PI * (k * make.feed).powi(2) * wave / (number * band_mean())).sin() / k.powf(2.0 + ROUND * make.broken))).collect();
            from_fn(|x| {
                let mut all = [V3::ZERO; GROUPS];
                for ((k, deep), group) in waves.iter().zip(&deep).zip(GROUP) {
                    all[group] += *deep * ((TAU * k * near[x].0).cos() * near[x].1);
                }
                all
            })
        };
        let mut rows: Vec<_> = (0..=((NUMBERS.1 / NUMBERS.0).log2() * ROWS) as usize + 1).map(row).collect();
        // As uneven as wanted over the pupil at f/2 in that one of the large discs which shows
        // most of them: in others the same feed may leave no trace.
        let of = |number: f32| ((number / NUMBERS.0).log2() * ROWS) as usize;
        let across = ACROSS / FAR as usize;
        let squares = |row: &[Groups; ACROSS + 1]| row[..across].iter().enumerate().map(|(x, all)| all.iter().map(|v| v.y).sum::<f32>().powi(2) * x as f32).sum::<f32>();
        let most = rows[of(LARGE.0)..of(LARGE.1)].iter().map(squares).fold(1e-12, f32::max);
        let high = make.ridges * UNEVEN / (most / (0.5 * (across * across) as f32)).sqrt();
        rows.iter_mut().flatten().flatten().for_each(|v| *v = *v * high);
        Table { rows, many: make.feed, broken: (make.broken > 0.0).then(|| Broken::new(make)), zones }
    }
}

/// The rings of one disc: how bright it is from the middle of that glass outwards,
/// or nothing if there are none.
pub struct Ridges {
    lit: Vec<V3>,
    broken: Option<Broken>,
}

impl Ridges {
    /// Those with Fresnel's `number`, at f/2. The lamp has an image of the radius
    /// `soft`, in radii of the pupil there, which blurs the rings, the finest first. The
    /// lens is open as far as `stop`, in the same radii.
    pub fn new(table: &Table, number: f32, soft: f32, stop: f32) -> Ridges {
        let left: [f32; GROUPS] = from_fn(|g| (-0.5 * (PI * table.many * MIDDLE[g] * soft).powi(2)).exp());
        let ridges = !table.rows.is_empty() && left[0] >= 0.02;
        if number < NUMBERS.0 || !ridges && table.zones.is_none() {
            return Ridges { lit: vec![], broken: None };
        }
        let y = (number.min(NUMBERS.1) / NUMBERS.0).log2() * ROWS;
        let (rows, on) = (table.rows.get(y as usize..).unwrap_or(&[]), y.fract());
        let of = |i: usize| {
            let far = i as f32 * FAR / ACROSS as f32;
            let zones = table.zones.as_ref().map_or(V3::ZERO, |z| z.lit(far, number, soft));
            if !ridges {
                return zones;
            }
            (0..GROUPS).fold(zones, |sum, g| sum + rows[0][i][g] * (left[g] * (1.0 - on)) + rows[1][i][g] * (left[g] * on))
        };
        // Deep ones add up like delays do, and never take more light than there is.
        let deep = |v: f32| (MOST * (v / MOST).tanh()).exp();
        let rings = Ridges { lit: (0..=ACROSS).map(|i| of(i).map(deep)).collect(), broken: table.broken.filter(|_| ridges) };
        // Light only goes elsewhere: what one ring has more, the others have less.
        let all = (0..PARTS).fold(V3::ZERO, |sum, i| sum + rings.near(stop * ((i as f32 + 0.5) / PARTS as f32).sqrt()));
        let even = all.map(|v| PARTS as f32 / v);
        Ridges { lit: rings.lit.into_iter().map(|v| v * even).collect(), ..rings }
    }

    fn near(&self, far: f32) -> V3 {
        let x = (far * (1.0 / FAR)).min(0.9999) * ACROSS as f32;
        let (i, on) = (x as usize, x.fract());
        self.lit[i] * (1.0 - on) + self.lit[i + 1] * on
    }

    /// Where the light has come by the place `(x, y)` of that glass, from its middle in the same radii.
    pub fn at(&self, x: Fx8, y: Fx8) -> V3x8 {
        if self.lit.is_empty() {
            return V3x8::one();
        }
        let far = (x * x + y * y).sqrt();
        let Some(broken) = &self.broken else { return V3x8::from_lanes(|l| self.near(far.lane(l))) };
        let (aside, strong) = broken.at(x, y);
        let far = (far + aside).abs();
        V3x8::one() + (V3x8::from_lanes(|l| self.near(far.lane(l))) - V3x8::one()) * strong
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The light of a disc from its middle outwards, less one: its mean, its spread, and
    /// whether bright lines stand out (above 0) or dark ones.
    fn disc(make: &Make, number: f32, soft: f32) -> (f32, f32, f32) {
        let rings = Ridges::new(&Table::new(make), number, soft, 1.0);
        let all: Vec<(f32, f32)> = (0..2000).map(|i| (i as f32 + 0.5) / 2000.0).map(|far| (rings.at(Fx8::splat(far), Fx8::zero()).lane(0).y - 1.0, far)).collect();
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
            let large = [300.0, 420.0, 600.0, 850.0, 1200.0].map(|n| disc(&make, n, 0.0).1).into_iter().fold(0.0, f32::max);
            assert!((0.7..1.2).contains(&(large / UNEVEN)), "{feed}: {large}");
            // A wide lamp has none, and a lens without ridges neither.
            assert!(disc(&make, 300.0, 0.5).1 < 1e-3 && disc(&Make { ridges: 0.0, ..make }, 300.0, 0.0).1 == 0.0);
        }
    }

    /// Broad zones are strong in small discs. Even there, and however far the iris is
    /// closed, a disc has all of its light and no more than that, no white-hot dot and no
    /// place without any.
    #[test]
    fn small_discs_have_all_their_light_too() {
        for seed in 1..13 {
            for (zones, dot, ridges, soft) in [(1.1, true, 0.0, 0.0), (2.2, true, 0.0, 0.0), (7.0, true, 0.0, 0.1), (7.0, false, 0.0, 0.1), (0.0, true, 1.5, 0.0)] {
                let table = Table::new(&Make { seed, zones, wide: 5.0, dot, ridges, feed: 12.0, ..Make::default() });
                for number in [60.0, 120.0, 250.0, 600.0] {
                    for stop in [1.0, 0.5, 0.25] {
                        let rings = Ridges::new(&table, number, soft, stop);
                        let across = |i: usize| stop * (i as f32 + 0.5) / 2000.0;
                        let (sum, all) = (0..2000).map(across).fold((0.0, 0.0), |(s, a), far| (s + rings.at(Fx8::splat(far), Fx8::zero()).lane(0).y * far, a + far));
                        let least = (0..500).map(|i| rings.at(Fx8::splat(stop * i as f32 / 500.0), Fx8::zero()).lane(0).y).fold(f32::MAX, f32::min);
                        let dot = rings.at(Fx8::zero(), Fx8::zero()).lane(0).y;
                        assert!((sum / all - 1.0).abs() < 0.01 && dot < 5.5 && least > 0.1, "{seed}, {zones}, {ridges}, {number}, {stop}: {} {dot} {least}", sum / all);
                    }
                }
            }
        }
    }

    /// Seven photographs of lamps have clear rings, half of those with four hundredths of the
    /// light in them and the clearest with a seventh, but for a dot in the middle and the ring
    /// next to it. Their lamps have an image an eighth as wide as their discs.
    #[test]
    fn no_lens_has_deep_rings() {
        let (mut some, mut wide) = (0, vec![]);
        for n in 1..=99 {
            let make = Make::number(n, 2.8).0;
            if make.ridges == 0.0 && make.zones == 0.0 {
                continue;
            }
            some += 1;
            let table = Table::new(&make);
            // Wide open, and closed by a stop.
            for stop in [0.714, 0.505] {
                for own in [150.0, 250.0, 400.0, 600.0] {
                    let rings = Ridges::new(&table, own / (stop * stop), 0.12 * stop, stop);
                    let all: Vec<(f32, f32)> = (600..2000).map(|i| (i as f32 + 0.5) / 2000.0).map(|far| (rings.at(Fx8::splat(far * stop), Fx8::zero()).lane(0).y, far)).collect();
                    let mean = |of: &dyn Fn(f32) -> f32| all.iter().map(|(v, w)| of(*v) * w).sum::<f32>() / all.iter().map(|v| v.1).sum::<f32>();
                    let off = mean(&|v| v);
                    let deep = mean(&|v| (v - off).powi(2)).sqrt() / off;
                    assert!(deep < if own < 200.0 { 0.25 } else { 0.15 }, "lens {n} at {own}, open to {stop}: {deep}");
                    if make.zones > 0.0 && stop > 0.7 && own == 400.0 {
                        wide.push(deep);
                    }
                }
            }
        }
        wide.sort_by(f32::total_cmp);
        assert!((33..55).contains(&some), "{some} of 99 have any");
        assert!((0.02..0.06).contains(&wide[wide.len() / 2]), "{wide:?}");
    }

    /// Whole rings are as bright all the way around, broken ones here and there, and their disc has as
    /// much light as one with whole ones.
    #[test]
    fn some_rings_are_in_pieces() {
        for seed in 1..6 {
            let of = |broken: f32| {
                let rings = Ridges::new(&Table::new(&Make { ridges: 1.5, feed: 10.0, broken, seed, ..Make::default() }), 300.0, 0.01, 1.0);
                // Along circles, by how far they are out, and the light of the whole disc.
                let (mut along, mut off, mut all) = (0.0, 0.0, 0.0);
                for i in 0..200 {
                    let far = (i as f32 + 0.5) / 200.0;
                    let around: Vec<f32> = (0..90).map(|k| (TAU * k as f32 / 90.0).sin_cos()).map(|(sin, cos)| rings.at(Fx8::splat(far * cos), Fx8::splat(far * sin)).lane(0).y).collect();
                    let mean = around.iter().sum::<f32>() / 90.0;
                    along += around.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / 90.0 * far / 100.0;
                    off += (mean - 1.0).powi(2) * far / 100.0;
                    all += mean * far / 100.0;
                }
                (along / (along + off), all)
            };
            let (whole, broken) = (of(0.0), of(1.0));
            assert!(whole.0 < 1e-6 && (0.35..0.95).contains(&broken.0) && (broken.1 - 1.0).abs() < 0.01, "{seed}: {whole:?} {broken:?}");
        }
    }

    /// The pieces of narrow rings are short: where one ring's way to the next lies between two places
    /// on a circle, they have little to do with each other.
    #[test]
    fn pieces_are_as_long_as_rings_are_apart() {
        let mut alike = 0.0;
        for seed in 1..9 {
            let rings = Ridges::new(&Table::new(&Make { ridges: 1.5, feed: 20.0, broken: 1.0, seed, ..Make::default() }), 1200.0, 0.0, 1.0);
            let (mut same, mut all) = (0.0, 0.0);
            for i in 0..60 {
                let far = 0.4 + 0.5 * i as f32 / 60.0;
                let around: Vec<f32> = (0..200).map(|k| (k as f32 * 0.05 / far).sin_cos()).map(|(sin, cos)| rings.at(Fx8::splat(far * cos), Fx8::splat(far * sin)).lane(0).y).collect();
                let mean = around.iter().sum::<f32>() / 200.0;
                same += around.windows(2).map(|v| (v[0] - mean) * (v[1] - mean)).sum::<f32>();
                all += around.iter().map(|v| (v - mean).powi(2)).sum::<f32>();
            }
            alike += same / all / 8.0;
        }
        assert!(alike < 0.35, "{alike}");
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
