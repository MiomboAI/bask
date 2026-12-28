//! What sets one lens apart from another.
//!
//! In focus all good lenses show the same. But the disc of a lamp far out of focus
//! is a picture of the lens itself: one has rings like a cut onion, another is
//! mottled, a third shows its iris or draws a green line around everything. No two
//! photographers have the same.

use em_base::hash::{combine, Rng};

/// How a lens is made. What an ordinary one has as well counts in multiples of that.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Make {
    /// Its ridges, marks and specks are its own.
    pub seed: u32,
    /// How deep the ridges are that a mould left on one of its glasses, 0 without any,
    /// how many there are to the radius of the pupil at f/2, and how far their middle is
    /// from that of light for the side of the picture. The depth of the dot there, in
    /// radians.
    pub ridges: f32,
    pub feed: f32,
    pub moulded: f32,
    pub dot: f32,
    /// Marks of polishing; how much more there is of those half as large, in
    /// doublings; and how many times longer than wide they are.
    pub polish: f32,
    pub fine: f32,
    pub brushed: f32,
    pub dust: f32,
    /// Its widest stop, where nothing else is said the usual one for its focal length.
    pub widest: Option<f32>,
    pub iris: Iris,
    /// Light through the outer parts of the glass, and what is done against that at
    /// the rim.
    pub spherical: f32,
    pub zonal: f32,
    /// How much more light it gathers on the outer side of a disc at the side of the
    /// picture, and on one side of all of them, as a share at the rim.
    pub coma: f32,
    pub slanted: [f32; 2],
    /// Red and blue: how far behind green they meet, how much larger their image is,
    /// and how far it is aside, in half-widths of the picture.
    pub axial: [f32; 2],
    pub lateral: [f32; 2],
    pub aside: [[f32; 2]; 2],
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Iris {
    /// Where its first corner is, in blades.
    pub turn: f32,
    /// The stop from which on it is no longer a circle, and how many stops later the
    /// blades are straight.
    pub from: f32,
    pub over: f32,
    /// How round it is at last: 0 with straight sides, less if they bend inwards.
    pub least: f32,
}

impl Default for Make {
    fn default() -> Make {
        Make {
            seed: 0,
            ridges: 0.0,
            feed: 12.0,
            moulded: 0.15,
            dot: 0.0,
            polish: 1.0,
            fine: 0.0,
            brushed: 1.0,
            dust: 1.0,
            widest: None,
            iris: Iris { turn: 0.2, from: 2.8, over: 2.7, least: 0.0 },
            spherical: 1.0,
            zonal: 1.0,
            coma: 0.05,
            slanted: [0.02, -0.03],
            axial: [1.0; 2],
            lateral: [1.0; 2],
            aside: [[0.0; 2]; 2],
        }
    }
}

/// By how many stops the iris is closed: who wants large discs opens a lens as far as
/// it goes.
const CLOSED: [f32; 8] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.5];
const BLADES: [u32; 8] = [5, 6, 7, 7, 7, 8, 9, 9];

impl Make {
    /// Lens number `n` of all that are used at this stop, 0 being the ordinary one; how
    /// many blades its iris has, and how far its barrel reaches over it at the side of the
    /// picture.
    pub fn number(n: u32, stop: f32) -> (Make, Option<(u32, f32)>) {
        if n == 0 {
            return (Make::default(), None);
        }
        let mut r = Rng::new(combine(0x6c65_6e73, n));
        // Two out of three are within a factor of `wide`.
        let mut about = |usual: f32, wide: f32, most: f32| (usual * wide.powf(r.gauss())).clamp(usual / most, usual * most);
        let (ridges, polish, dust) = (about(1.0, 1.7, 3.0), about(2.3, 1.6, 2.4), about(1.0, 2.2, 5.0));
        let (spherical, zonal) = (about(1.0, 1.6, 3.0), about(1.0, 1.6, 3.0));
        let (axial, barrel) = (about(2.7, 1.6, 2.5), about(0.32, 1.4, 2.2));
        let moulded = about(0.15, 2.5, 4.0);
        // Most have no glass from a mould, or one without a trace of the tool.
        let ridges = if r.f() < 0.4 { ridges } else { 0.0 };
        let feed = 6.0 * (40.0f32 / 6.0).powf(r.f());
        let dot = if r.f() < 0.5 { 0.15 * ridges * r.gauss() } else { 0.0 };
        let pick = |of: f32| (of * 8.0) as usize % 8;
        let widest = stop * 2f32.powf(-0.5 * CLOSED[pick(r.f())]);
        // The blades of most are bent so that a closed iris is almost round.
        let least = match r.f() {
            f if f < 0.7 => 0.35 + 0.45 * r.f(),
            f if f < 0.9 => 0.0,
            _ => -0.7,
        };
        let larger = 1.0 + 1.8 * r.gauss();
        let aside = [r.gauss(), r.gauss()].map(|v| 3.5e-4 * v);
        let make = Make {
            seed: n,
            ridges,
            feed,
            moulded,
            dot,
            polish,
            // Real discs are as uneven on the whole as they are in detail.
            fine: (0.25 * r.gauss() - 0.15).clamp(-0.6, 0.3),
            brushed: 1.0 + r.gauss().abs(),
            dust,
            widest: Some(widest),
            iris: Iris { turn: r.f(), from: widest * 1.05, over: 0.4 + 2.8 * r.f(), least },
            spherical,
            zonal,
            coma: 0.08 * r.gauss(),
            slanted: [0.08 * r.gauss(), 0.08 * r.gauss()],
            // Some makers bring red and blue together in front of green, some behind it.
            axial: [axial * (0.3 + 0.8 * r.gauss()), axial * (0.3 + 0.8 * r.gauss())],
            lateral: [larger + 0.4 * r.gauss(), larger + 0.4 * r.gauss()],
            aside: [aside, aside.map(|v| -0.8 * v)],
        };
        (make, Some((BLADES[pick(r.f())], barrel)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_lens_is_like_another_and_all_can_be_built() {
        let all: Vec<_> = (0..=99).map(|n| Make::number(n, 2.8)).collect();
        for (i, (a, iris)) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| b.0 != *a));
            assert!([a.polish, a.dust, a.spherical, a.zonal].iter().all(|v| (0.1..9.0).contains(v)) && a.ridges <= 3.0, "{a:?}");
            assert!(iris.is_none_or(|(blades, barrel)| (5..=9).contains(&blades) && (0.1..0.8).contains(&barrel)));
        }
        // Some have rings, a few of them deep ones, and most are open as far as they go.
        let some = |of: fn(&Make) -> bool| all.iter().filter(|m| of(&m.0)).count();
        let (rings, deep, open) = (some(|m| m.ridges > 0.0), some(|m| m.ridges > 1.7), some(|m| m.widest == Some(2.8)));
        assert!((30..50).contains(&rings) && (2..12).contains(&deep) && (65..85).contains(&open), "{rings} {deep} {open}");
    }
}
