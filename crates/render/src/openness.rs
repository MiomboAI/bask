//! How much of the light from outside finds its way in.
//!
//! Between walls the sky is out of sight, and to ask it for light is a waste.
//! What does come in comes through openings, which are asked by themselves.

use crate::env::EnvMap;
use crate::matter::Matter;
use crate::openings::Opening;
use crate::view::View;
use em_base::hash::Rng;
use em_base::{Fx8, LANES};
use em_geo::Ray;
use std::array::from_fn;

const LOOKS: usize = 512;
/// The sky is never ruled out: there may be a gap that no look has found.
const LEAST: f32 = 0.0005;

/// Share of the light of `env` that reaches the surfaces in the picture other
/// than through `openings`.
pub fn openness(matter: &Matter, env: &EnvMap, openings: &[Opening], view: &View) -> f32 {
    let mut rng = Rng::new(0x0be4);
    let (mut open, mut all) = (0.0f32, 0.0);
    for from in view.surfaces(matter, LOOKS).chunks(LANES) {
        let mut u = || Fx8::from_array(from_fn(|_| rng.f()));
        for (&(o, n), d) in from.iter().zip(env.sample(u(), u()).d.to_lanes()) {
            let light = d.dot(n).max(0.0);
            all += light;
            let asked = openings.iter().any(|w| w.cross(o, d).is_some());
            if light > 0.0 && !asked && !matter.world.blocked(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0) {
                open += light;
            }
        }
    }
    if all > 0.0 { (open / all).max(LEAST) } else { 1.0 }
}
