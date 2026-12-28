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
    /// Depth of the ridges that a mould left on one of its glasses, and of the dot in
    /// their middle, in radians.
    pub ridges: f32,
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
            ridges: 1.0,
            dot: 0.0,
            polish: 1.0,
            fine: 0.0,
            brushed: 1.0,
            dust: 1.0,
            widest: None,
            iris: Iris { turn: 0.2, from: 2.8, over: 2.7, least: 0.0 },
            spherical: 1.0,
            zonal: 1.0,
            axial: [1.0; 2],
            lateral: [1.0; 2],
            aside: [[0.0; 2]; 2],
        }
    }
}

/// Widest stops of the lenses that people own.
const WIDEST: [f32; 8] = [1.4, 1.8, 1.8, 2.0, 2.8, 2.8, 4.0, 5.6];
const BLADES: [u32; 8] = [5, 6, 7, 7, 7, 8, 9, 9];

impl Make {
    /// Lens number `n` of all there are, 0 being the ordinary one; how many blades its
    /// iris has, and how far its barrel reaches over it at the side of the picture.
    pub fn number(n: u32) -> (Make, Option<(u32, f32)>) {
        if n == 0 {
            return (Make::default(), None);
        }
        let mut r = Rng::new(combine(0x6c65_6e73, n));
        // Two out of three are within a factor of `wide`.
        let mut about = |usual: f32, wide: f32, most: f32| (usual * wide.powf(r.gauss())).clamp(usual / most, usual * most);
        let (ridges, polish, dust) = (about(1.3, 2.6, 6.0), about(1.9, 1.9, 4.0), about(1.0, 2.2, 5.0));
        let (spherical, zonal) = (about(1.0, 1.6, 3.0), about(1.0, 1.6, 3.0));
        let (axial, barrel) = (about(1.6, 1.8, 4.0), about(0.32, 1.4, 2.2));
        // A deep mould has a dot in its middle more often than not.
        let dot = if r.f() < 0.25 + 0.2 * ridges { 0.35 * ridges.min(3.0) * r.gauss() } else { 0.0 };
        let pick = |of: f32| (of * 8.0) as usize % 8;
        let widest = WIDEST[pick(r.f())];
        let larger = 1.0 + 1.6 * r.gauss();
        let aside = [r.gauss(), r.gauss()].map(|v| 3.5e-4 * v);
        let make = Make {
            seed: n,
            ridges,
            dot,
            polish,
            // Real discs are as uneven on the whole as they are in detail.
            fine: 0.35 * r.gauss() - 0.25,
            brushed: 1.0 + r.gauss().abs(),
            dust,
            widest: Some(widest),
            iris: Iris { turn: r.f(), from: widest * 1.05, over: 0.4 + 2.8 * r.f(), least: if r.f() < 0.08 { -0.7 } else { 0.0 } },
            spherical,
            zonal,
            axial: [axial * (1.0 + 0.3 * r.gauss()), axial * (1.0 + 0.3 * r.gauss())],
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
        let all: Vec<_> = (0..=99).map(Make::number).collect();
        for (i, (a, iris)) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| b.0 != *a));
            assert!([a.ridges, a.polish, a.dust, a.spherical, a.zonal].iter().all(|v| (0.1..9.0).contains(v)), "{a:?}");
            assert!(iris.is_none_or(|(blades, barrel)| (5..=9).contains(&blades) && (0.1..0.8).contains(&barrel)));
        }
        // Some have deep rings, and some next to none.
        let rings = |more: f32| all.iter().filter(|m| m.0.ridges > more).count();
        assert!((8..40).contains(&rings(2.6)) && rings(0.7) < 95, "{} {}", rings(2.6), rings(0.7));
    }
}
