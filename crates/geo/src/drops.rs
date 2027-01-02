//! Shapes of drops that cling to upright glass.
//!
//! Each is a bead at rest, see [`crate::beads`], on a foot such as rain leaves:
//! round where a small one fell, wavy and slanting where a large one slid a
//! little, with a waist where two have run into each other, narrow above where
//! one has drawn back. There is a set of them for every size, for the larger
//! they are the lower they hang. They are worked out when first needed and
//! never change.

use crate::beads::{around, cap, Bead, Cap};
use em_base::hash::{combine, Rng};
use em_base::{par, v3, V3};
use std::f32::consts::{PI, TAU};
use std::sync::{LazyLock, OnceLock};

/// Radii for which there are shapes, cm, and how many for each.
const SIZES: [f32; 5] = [0.04, 0.085, 0.14, 0.2, 0.27];
const KINDS: usize = 16;
/// Corners around them, in the nets there are.
const NETS: [usize; 3] = [12, 24, 48];
/// Height of a drop over its radius, if it weighed nothing: water meets glass
/// that is not quite clean at about fifty degrees, and greasy or waxed glass at
/// eighty.
const STEEP: [f32; 2] = [0.47, 0.84];
/// How far along the foot, as an angle, a notch in it is drawn round.
const EASE: f32 = 0.6;

/// Places at which the foot of one is known.
const AROUND: usize = 24;

/// One of them, of radius `r` in the mean.
pub struct Drop {
    pub r: f32,
    nets: [OnceLock<Cap>; 3],
    bead: Bead,
}

static DROPS: LazyLock<Vec<Drop>> = LazyLock::new(|| {
    let set = |steep: f32| {
        let make = move |k: usize| Drop { r: SIZES[k / KINDS], nets: Default::default(), bead: clinging(SIZES[k / KINDS], steep, k as u32) };
        (0..SET).map(make)
    };
    STEEP.into_iter().flat_map(set).collect()
});

/// Those for one kind of glass, and those of them that are for glass `greasy`
/// from 0 to 1.
const SET: usize = SIZES.len() * KINDS;
fn on(greasy: f32) -> usize {
    (greasy > 0.5) as usize
}

/// The bead of radius `r` with number `k`.
fn clinging(r: f32, steep: f32, k: u32) -> Bead {
    let mut rng = Rng::new(combine(0xd20b, k));
    // The pull of its surface keeps what is smaller than two millimetres round.
    let odd = 0.015 + 1.7 * r * r;
    let waves: [(f32, f32); 5] = std::array::from_fn(|i| (odd * rng.gauss() / (1.0 + i as f32).powf(1.3), rng.f() * TAU));
    // Along a line that slants a little.
    let (slant, long) = (0.3 * rng.gauss(), (0.04 + 9.0 * r * r) * rng.f());
    let joined = (rng.f() < 0.03 + 1.6 * r).then(|| (0.6 * rng.gauss() + if rng.f() < 0.7 { PI } else { 0.0 }, rng.range(0.55, 1.05), rng.range(0.45, 0.85)));
    let tail = if joined.is_none() && rng.f() < 0.08 { rng.range(0.15, 0.4) } else { 0.0 };
    let line = around(|a| {
        let bumps: f32 = waves.iter().enumerate().map(|(i, (w, at))| w * ((i + 2) as f32 * a + at).cos()).sum();
        let one = 1.0 + bumps + long * (a - slant).cos().abs() + 0.5 * tail * (a.cos() * -1.0).max(0.0);
        let Some((way, far, wide)) = joined else { return one };
        // As far as the edge of the other one, in the same direction.
        let (sin, cos) = (a - way).sin_cos();
        let other = far * cos + (wide * wide - far * far * sin * sin).max(0.0).sqrt();
        (one.powi(4) + other.max(0.0).powi(4)).powf(0.25)
    });
    let line = eased(&line);
    Bead { foot: [2.0 * r; 2], high: steep * r * rng.range(0.7, 1.25), slope: 90.0, deep: 0.0, tail, line }
}

/// The line of a foot without sharp notches and corners: the water draws them
/// round.
fn eased(line: &[f32]) -> Vec<f32> {
    let (n, far) = (line.len(), (EASE / TAU * line.len() as f32) as usize);
    let near = |i: usize, k: usize| line[(i + n + k - far) % n] * (1.0 + (PI * (k as f32 - far as f32) / (far + 1) as f32).cos());
    (0..n).map(|i| (0..=2 * far).map(|k| near(i, k)).sum::<f32>() / (far + 1) as f32 / 2.0).collect()
}

/// A shape for a drop of radius `r`, one of many by its `key`, on glass `greasy`
/// from 0 to 1, and how many times as high the drop is there.
pub fn drop(r: f32, key: u32, greasy: f32) -> (&'static Drop, f32) {
    let nearest = |a: &f32, b: &f32| (a / r).ln().abs().total_cmp(&(b / r).ln().abs());
    let size = SIZES.iter().position(|s| Some(s) == SIZES.iter().min_by(|a, b| nearest(a, b))).unwrap_or(0);
    let set = on(greasy);
    let steep = STEEP[0] + (STEEP[1] - STEEP[0]) * greasy;
    (&DROPS[set * SET + size * KINDS + key as usize % KINDS], steep / STEEP[set])
}

/// Work out all of them for such glass on the nets that are `wanted`, side by
/// side.
pub fn prepare(wanted: [bool; 3], greasy: f32) {
    let first = on(greasy) * SET;
    let all: Vec<(usize, usize)> = (first..first + SET).flat_map(|k| (0..3).map(move |n| (k, n))).filter(|(k, n)| wanted[*n] && DROPS[*k].nets[*n].get().is_none()).collect();
    par::for_each(all.len(), |i| {
        DROPS[all[i].0].net(all[i].1);
    });
}

impl Drop {
    /// Its surface on net `n`, of which there are three, the last the finest.
    pub fn net(&self, n: usize) -> &Cap {
        self.nets[n].get_or_init(|| {
            // One that is too heavy for its foot loses some of its water.
            let lighter = |k: i32| cap(&Bead { high: self.bead.high * em_base::power(0.8, k), ..self.bead.clone() }, NETS[n]);
            (0..8).find_map(lighter).expect("so little water holds anywhere")
        })
    }

    /// The line in which it meets the pane, as places around it.
    pub fn foot(&self) -> impl Iterator<Item = V3> + '_ {
        self.bead.line(AROUND).into_iter().map(|(p, _)| Drop::upright(p))
    }

    /// Where a place or a direction on it is on a pane seen from the front, x to
    /// the right, y up and z out of it.
    pub fn upright(p: V3) -> V3 {
        v3(-p.z, -p.x, p.y)
    }
}

/// The glass that a drop covers, by the places around it.
pub struct Foot(pub Vec<V3>);

impl Foot {
    fn sides(&self) -> impl Iterator<Item = (V3, V3)> + '_ {
        self.0.iter().zip(self.0.iter().cycle().skip(1)).map(|(a, b)| (*a, *b))
    }

    fn holds(&self, p: V3) -> bool {
        let right = |(a, b): &(V3, V3)| (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y);
        self.sides().filter(right).count() % 2 == 1
    }

    pub fn meets(&self, other: &Foot) -> bool {
        other.0.iter().any(|p| self.holds(*p)) || self.0.iter().any(|p| other.holds(*p))
    }

    /// Whether a round one of radius `r` at `p` touches it.
    pub fn touches(&self, p: V3, r: f32) -> bool {
        let off = |(a, b): (V3, V3)| (a + (b - a) * ((p - a).dot(b - a) / (b - a).len2().max(1e-12)).clamp(0.0, 1.0) - p).len();
        self.holds(p) || self.sides().any(|side| off(side) < r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small ones are round, large ones are all different.
    #[test]
    fn the_smaller_the_rounder() {
        let strays = |some: &[Drop]| {
            let odd = some.iter().map(|d| {
                let mean = d.bead.line.iter().sum::<f32>() / d.bead.line.len() as f32;
                (d.bead.line.iter().map(|v| (v / mean - 1.0).powi(2)).sum::<f32>() / d.bead.line.len() as f32).sqrt()
            });
            let mut odd: Vec<f32> = odd.collect();
            odd.sort_by(f32::total_cmp);
            odd[KINDS / 2]
        };
        let odd: Vec<f32> = DROPS[..SET].chunks(KINDS).map(strays).collect();
        assert!(odd[0] < 0.03 && odd[1] < 0.05 && odd[4] > 0.12, "{odd:?}");
    }

    /// All of them hold with the water they were meant to have, and the larger
    /// they are, the lower their highest point lies.
    #[test]
    fn they_hold_and_hang() {
        prepare([true, false, false], 0.0);
        let sinks: Vec<f32> = DROPS[..SET].chunks(KINDS).map(|some| {
            let sinks = some.iter().map(|d| {
                assert!(cap(&d.bead, NETS[0]).is_some(), "{} does not hold", d.r);
                let top = d.net(0).p.iter().copied().max_by(|a, b| a.y.total_cmp(&b.y)).expect("it has places");
                -Drop::upright(top).y / d.r
            });
            sinks.sum::<f32>() / KINDS as f32
        }).collect();
        assert!(sinks[0] < 0.1 && sinks[4] > 0.3, "{sinks:?}");
    }

    /// Small ones stand twice as high on greasy glass, and large ones do not
    /// fail there: they lose what is too heavy.
    #[test]
    fn grease_makes_them_stand_up() {
        let high = |greasy: f32| {
            prepare([true, false, false], greasy);
            let high = |size: usize| (0..KINDS as u32).map(|k| {
                let (d, tall) = drop(SIZES[size], k, greasy);
                d.net(0).p.iter().fold(0.0f32, |h, p| h.max(p.y)) * tall / d.r
            }).sum::<f32>() / KINDS as f32;
            (high(0), high(4))
        };
        let [clean, half, greasy] = [0.0, 0.5, 1.0].map(high);
        assert!((clean.0 / 0.46 - 1.0).abs() < 0.1 && (greasy.0 / 0.82 - 1.0).abs() < 0.1, "{clean:?} {greasy:?}");
        assert!(clean.0 < half.0 && half.0 < greasy.0 && greasy.1 > clean.1, "{clean:?} {half:?} {greasy:?}");
    }
}
