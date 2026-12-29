//! The opening of an iris whose blades are not all alike.
//!
//! They sit on pins that have some play, and their curves differ by a hair. No picture
//! shows that but in the discs of lamps far out of focus: some of the sides of such a
//! disc are longer than others, and a corner may stand out by itself.

use em_base::hash::{combine, Rng};
use em_base::Fx8;
use em_scene::Make;
use std::f32::consts::TAU;
use std::sync::Arc;

/// So many directions are known. Between two of them a corner is cut by less than anybody
/// can see.
const ALL: usize = 512;
/// How much a blade may be turned about its pin, radians, for one that is as much too long
/// or too short as the radius of the opening.
const LEAN: f32 = 2.0;

/// How far it is open in every direction, by the radius of the full disc.
#[derive(Clone)]
pub struct Outline(Arc<[f32; ALL + 1]>);

impl Outline {
    /// Of so many `blades`, which leave it as `round` as that, 1 being a circle; nothing if
    /// they are all alike.
    pub fn new(make: &Make, blades: u32, round: f32) -> Option<Outline> {
        if make.iris.uneven == 0.0 || round >= 1.0 {
            return None;
        }
        let mut r = Rng::new(combine(0x6972_6973, make.seed));
        let sector = TAU / blades as f32;
        let own: Vec<(f32, f32)> = (0..blades).map(|_| (1.0 + make.iris.uneven * r.gauss(), LEAN * make.iris.uneven * r.gauss())).collect();
        let far = |i: usize| {
            let a = i as f32 / ALL as f32 * blades as f32 + make.iris.turn;
            // The blade that leaves least decides. Those further off never do.
            let by = |k: f32| {
                let (long, lean) = own[k.rem_euclid(blades as f32) as usize];
                long * (sector * 0.5).cos() / ((a - k) * sector + lean).cos()
            };
            let straight = (-1..=1).map(|d| by(a.round() + d as f32)).filter(|v| *v > 0.0).fold(f32::MAX, f32::min);
            (round + (1.0 - round) * straight).clamp(0.1, 1.0)
        };
        Some(Outline(Arc::new(std::array::from_fn(far))))
    }

    /// Distance from the middle to the edge in the direction of `(x, y)`.
    #[inline(always)]
    pub fn at(&self, x: Fx8, y: Fx8) -> Fx8 {
        let turn = ((y.atan2(x) * (1.0 / TAU) + 1.0) * ALL as f32).to_array();
        Fx8::from_array(turn.map(|a| {
            let (i, on) = (a as usize % ALL, a.fract());
            self.0[i] * (1.0 - on) + self.0[i + 1] * on
        }))
    }

    /// Area as a share of the full disc.
    pub fn area(&self) -> f32 {
        self.0[..ALL].iter().map(|v| v * v).sum::<f32>() / ALL as f32
    }

    /// The direction of place `i` of `n` around it.
    #[cfg(test)]
    fn along(i: usize, n: usize) -> (Fx8, Fx8) {
        let a = (i as f32 / n as f32 - 0.5) * TAU;
        (Fx8::splat(a.cos()), Fx8::splat(a.sin()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_scene::Iris;

    /// Blades that differ by next to nothing open like those that are alike, and others
    /// make sides that are not equally long, without an opening beyond the full disc.
    #[test]
    fn blades_differ_by_a_hair() {
        let make = |uneven: f32| Make { seed: 7, iris: Iris { uneven, turn: 0.2, from: 2.8, over: 1.0, least: 0.0 }, ..Make::default() };
        assert!(Outline::new(&make(0.0), 7, 0.0).is_none() && Outline::new(&make(0.01), 7, 1.0).is_none());
        let radii = |uneven: f32| -> Vec<f32> {
            let it = Outline::new(&make(uneven), 7, 0.0).expect("it is closed");
            (0..700).map(|i| Outline::along(i, 700)).map(|(x, y)| it.at(x, y).lane(0)).collect()
        };
        let sector = TAU / 7.0;
        for (i, got) in radii(1e-6).into_iter().enumerate() {
            let a = (i as f32 / 700.0 - 0.5) * TAU / sector + 0.2;
            let want = (sector * 0.5).cos() / ((a - a.round()) * sector).cos();
            assert!((got - want).abs() < 4e-3, "{i}: {got} for {want}");
        }
        let (even, uneven) = (radii(1e-6), radii(0.015));
        let off = even.iter().zip(&uneven).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / 700.0;
        assert!((0.005..0.03).contains(&off.sqrt()) && uneven.iter().all(|v| *v <= 1.0), "{}", off.sqrt());
        // A disc has as much light as its opening is wide, and no two lenses have the same.
        let area = Outline::new(&make(0.015), 7, 0.0).unwrap().area();
        assert!((area - uneven.iter().map(|v| v * v).sum::<f32>() / 700.0).abs() < 1e-3, "{area}");
        let other = Outline::new(&Make { seed: 8, ..make(0.015) }, 7, 0.0).unwrap();
        let (x, y) = Outline::along(100, 700);
        assert!((other.at(x, y).lane(0) - uneven[100]).abs() > 1e-4);
    }
}
