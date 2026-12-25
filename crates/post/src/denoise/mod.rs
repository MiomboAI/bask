//! Noise filtering.
//!
//! Each part of the light is divided by the reflectance that patterns it, so
//! that texture never enters the filter, averaged over look-alike pixels
//! (`nlm`), and multiplied back.

mod guides;
mod nlm;
mod plane;

use em_base::V3;
use em_render::{Frame, Part, PARTS};
use guides::Guides;
use nlm::{Look, Window};
use plane::Plane;

/// How alike noisy light must be to be averaged, in standard deviations, by
/// `Part`. Reflections hold detail that no guide announces.
const TOLERANCE: [f32; PARTS] = [0.6, 0.6, 0.35];
/// Reflectances below this divide nothing: there is no pattern to protect.
const DARK: f32 = 0.02;

/// Filtered radiance of a frame.
pub fn denoise(f: &Frame) -> Vec<V3> {
    let (w, h) = (f.w, f.h);
    let guides = Guides::new(f);
    let mut sum = vec![V3::ZERO; w * h];
    for part in [Part::Air, Part::Body, Part::Gloss] {
        let light = &f.light[part as usize];
        let under = |i: usize| match part {
            Part::Air => V3::ONE,
            Part::Body => f.guides.body[i].max(V3::splat(DARK)),
            Part::Gloss => f.guides.gloss[i].max(V3::splat(DARK)),
        };
        let c = plane::colour(w, h, |i| light.mean(i) / under(i));
        let var = Plane::from_fn(w, h, |i| {
            let v = light.var[i] / (under(i) * under(i));
            v.x + v.y + v.z
        });
        let look = Look { c: &c, var: &var.blur(1), k: TOLERANCE[part as usize] };
        let clean = nlm::filter(&c, &var, &look, &guides.checks(), Window { radius: 5, patch: 1 }).0;
        for (i, s) in sum.iter_mut().enumerate() {
            *s += plane::pixel(&clean, i) * under(i);
        }
    }
    sum
}
