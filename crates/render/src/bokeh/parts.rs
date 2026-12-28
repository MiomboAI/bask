//! Lamps about as large as their blur.
//!
//! What is small against its blur shows as a disc, whatever its shape. A window across
//! the street does not: its picture is the window, smeared by the disc. Paths come upon
//! it often, but not often enough for an even picture, and what the noise filter has to
//! leave looks like dirt on the glass. So it is drawn too, as the small lamps next to
//! each other that it is made of.

/// Side of a part on the film, in radii of the blur.
const SIDE: f32 = 0.5;
/// What would take more parts than this is found often enough.
const MOST: usize = 128;

/// A part of the face that a lamp turns to the lens.
#[derive(Copy, Clone, Debug)]
pub(super) struct Part {
    /// Its middle and its size, in half-axes of the face.
    pub at: (f32, f32),
    pub size: (f32, f32),
}

impl Part {
    pub const WHOLE: Part = Part { at: (0.0, 0.0), size: (1.0, 1.0) };

    /// How soft the disc of a part is, in sides of it, unless it is all there is. The
    /// edge of such a disc has no share in waves that are one side long, and so there
    /// are no ripples where many discs lie next to each other.
    pub const EVEN: f32 = 0.715;

    /// Those of a face with these half-axes on the film, in radii of the blur, if they
    /// are not too many.
    pub fn all(half: (f32, f32), round: bool) -> Option<Vec<Part>> {
        if round {
            let least = std::f32::consts::PI * half.0 * half.1 / (SIDE * SIDE);
            return (1..).map(|rings| 1 + 3 * rings * (rings + 1)).take_while(|n| *n <= MOST).position(|n| n as f32 >= least).map(|k| rings(k + 1));
        }
        let [across, up] = [half.0, half.1].map(|h| (2.0 * h / SIDE).ceil().max(1.0));
        (across * up <= MOST as f32).then(|| grid(across as usize, up as usize))
    }
}

fn grid(across: usize, up: usize) -> Vec<Part> {
    let at = |i: usize, n: usize| (2 * i + 1) as f32 / n as f32 - 1.0;
    let size = (1.0 / across as f32, 1.0 / up as f32);
    (0..across * up).map(|i| Part { at: (at(i % across, across), at(i / across, up)), size }).collect()
}

/// One in the middle and six more in every ring around it than in the one before, all
/// of the same size.
fn rings(count: usize) -> Vec<Part> {
    let n = (1 + 3 * count * (count + 1)) as f32;
    let one = |ring: usize, i: usize| {
        // As far out as the light of its share of the face is on the whole.
        let far = if ring == 0 { 0.0 } else { ((3.0 * (ring * ring) as f32 + 0.5) / n).sqrt() };
        let (sin, cos) = ((i as f32 + 0.5 * ring as f32) / (6 * ring).max(1) as f32 * std::f32::consts::TAU).sin_cos();
        Part { at: (far * cos, far * sin), size: (n.sqrt().recip(), n.sqrt().recip()) }
    };
    (0..=count).flat_map(|ring| (0..(6 * ring).max(1)).map(move |i| one(ring, i))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parts are as large and spread as far as what they are parts of.
    #[test]
    fn parts_make_up_the_whole() {
        for (half, round, inertia) in [((1.0, 0.3), false, 1.0 / 3.0), ((2.6, 2.6), false, 1.0 / 3.0), ((1.0, 1.0), true, 0.25), ((2.9, 2.9), true, 0.25)] {
            let all = Part::all(half, round).unwrap();
            let own = if round { 0.25 } else { 1.0 / 3.0 };
            let sum = |of: &dyn Fn(&Part) -> f32| all.iter().map(|p| p.size.0 * p.size.1 * of(p)).sum::<f32>();
            assert!((sum(&|_| 1.0) - 1.0).abs() < 1e-3);
            assert!(sum(&|p| p.at.0).abs() < 1e-3 && sum(&|p| p.at.1).abs() < 1e-3);
            let spread = [sum(&|p| p.at.0.powi(2) + own * p.size.0.powi(2)), sum(&|p| p.at.1.powi(2) + own * p.size.1.powi(2))];
            assert!(spread.iter().all(|s| (s - inertia).abs() < 0.004), "{half:?} {spread:?}");
        }
        assert!(Part::all((9.0, 9.0), false).is_none() && Part::all((9.0, 9.0), true).is_none());
        assert_eq!(Part::all((12.0, 0.1), false).unwrap().len(), 48);
    }
}
