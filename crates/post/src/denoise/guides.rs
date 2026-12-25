//! What the lens sees, prepared as evidence of which pixels belong together.

use super::nlm::{self, Check, Look, Window};
use super::plane::{self, Plane};
use em_render::Frame;

/// Squared difference between guides that is tolerated everywhere; relief and
/// curvature blur the line further where the guides are steep or noisy.
const TOLERANCE: f32 = 6e-4;
/// Scale of the logarithmic depth against albedo and normal, which run to 1.
const DEPTH: f32 = 0.2;

struct Group {
    c: Vec<Plane>,
    var: Plane,
    tight: Plane,
}

/// Reflectances, normal and depth, freed of their own noise.
pub struct Guides(Vec<Group>);

impl Guides {
    pub fn new(f: &Frame) -> Guides {
        let (w, h, g) = (f.w, f.h, &f.guides);
        // Square roots space dark and light reflectances as the eye does.
        let root = |c: &[em_base::V3]| plane::colour(w, h, |i| c[i].map(|c| c.max(0.0).sqrt()));
        let root_var = |k: usize, c: &[em_base::V3]| Plane::from_fn(w, h, |i| g.var[k][i] / (4.0 * c[i].luma().max(0.02)));
        let raw = [
            (root(&g.body), root_var(0, &g.body)),
            (root(&g.gloss), root_var(1, &g.gloss)),
            (plane::colour(w, h, |i| g.normal[i]), Plane::from_fn(w, h, |i| g.var[2][i])),
            (vec![Plane::from_fn(w, h, |i| g.depth[i] * DEPTH)], Plane::from_fn(w, h, |i| g.var[3][i] * DEPTH * DEPTH)),
        ];
        let mut groups: Vec<Group> = raw.into_iter().map(|(c, var)| Group::new(&c, &var)).collect();
        // Outside the picture nothing matches.
        groups[3].c[0].fence(1e6);
        Guides(groups)
    }

    pub fn checks(&self) -> Vec<Check<'_>> {
        self.0.iter().map(|g| Check { c: &g.c, var: &g.var, tight: &g.tight }).collect()
    }
}

impl Group {
    /// Soft edges leave guides as noisy as light; like is averaged with like.
    fn new(raw: &[Plane], noise: &Plane) -> Group {
        let look = Look { c: raw, var: &noise.blur(1), k: 1.0 };
        let (c, var) = nlm::filter(raw, noise, &look, &[], Window { radius: 3, patch: 1 });
        let tight = Plane::from_fn(var.w, var.h, |i| {
            let (x, y) = ((i % var.w) as isize, (i / var.w) as isize);
            let steep: f32 = c
                .iter()
                .map(|p| (p.at(x + 1, y) - p.at(x - 1, y)).powi(2) + (p.at(x, y + 1) - p.at(x, y - 1)).powi(2))
                .sum();
            1.0 / (TOLERANCE + 0.4 * var.at(x, y).max(steep * 0.25))
        });
        Group { c, var, tight }
    }
}
