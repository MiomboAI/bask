//! A traced frame made ready for the filter: fireflies brought down, light
//! divided by the reflectance that patterns it, everything laid out in
//! planes.

use super::chance;
use super::outlier;
use super::signal::Signal;
use em_base::{Xf, V3};
use em_render::{Frame, Overlay, Part, PARTS};
use em_scene::Camera;

/// Reflectances below this divide nothing: there is no pattern to protect.
pub const DARK: f32 = 0.02;
/// Scale of the logarithmic depth against albedo and normal, which run to 1.
const DEPTH: f32 = 0.2;

/// What the light left, as evidence of which pixels belong together.
#[derive(Copy, Clone)]
#[repr(usize)]
pub enum Guide {
    Body,
    Gloss,
    Normal,
    Depth,
}
pub const GUIDES: [Guide; 4] = [Guide::Body, Guide::Gloss, Guide::Normal, Guide::Depth];

/// Everything the filter looks at.
pub struct Layers {
    /// Light by `Part`, divided by its reflectance.
    pub light: [Signal; PARTS],
    /// Indexed by `Guide`.
    pub guides: [Signal; GUIDES.len()],
}

pub struct Plate {
    pub w: usize,
    pub h: usize,
    pub camera: Camera,
    pub(super) layers: Layers,
    pub(super) overlay: Vec<Overlay>,
    /// First surfaces, as in `Frame`.
    pub(super) item: Vec<u32>,
    pub(super) pos: Vec<V3>,
    pub(super) items: Vec<(u64, Xf)>,
}

impl Plate {
    pub fn new(f: &Frame) -> Plate {
        let (w, h, g) = (f.w, f.h, &f.guides);
        let around = outlier::surroundings(f);
        let light = Part::ALL.map(|part| {
            let l = &f.light[part as usize];
            let (mean, var) = outlier::calm(f, l, &around);
            let (there, met, spread) = match part {
                // What is seen directly has met nothing to divide it by.
                Part::Air => return Signal::colour(w, h, |i| mean[i], |i| var[i].x + var[i].y + var[i].z),
                Part::Body => (&g.body, &g.met[0], &g.var[Guide::Body as usize]),
                Part::Gloss => (&g.gloss, &g.met[1], &g.var[Guide::Gloss as usize]),
            };
            // Of the samples that saw what is there only some brought light.
            let fewer = |i: usize| f.light[Part::Air as usize].count[i] as f32 / l.count[i].max(1) as f32;
            chance::even(w, h, (&mean, &var), (met, &|i| spread[i] * fewer(i)), (there, &|i| spread[i]))
        });
        let guides = GUIDES.map(|k| {
            let var = &g.var[k as usize];
            match k {
                Guide::Body => Signal::colour(w, h, |i| g.body[i], |i| var[i]),
                Guide::Gloss => Signal::colour(w, h, |i| g.gloss[i], |i| var[i]),
                Guide::Normal => Signal::colour(w, h, |i| g.normal[i], |i| var[i]),
                Guide::Depth => Signal::scalar(w, h, |i| g.depth[i] * DEPTH, |i| var[i] * DEPTH * DEPTH),
            }
        });
        Plate {
            w,
            h,
            camera: f.camera.clone(),
            layers: Layers { light, guides },
            overlay: f.overlay.clone(),
            item: f.item.clone(),
            pos: f.pos.clone(),
            items: f.items.clone(),
        }
    }
}

/// The reflectance a kind of light is divided by.
pub fn under(part: Part, body: V3, gloss: V3) -> V3 {
    match part {
        Part::Air => V3::ONE,
        Part::Body => body.max(V3::splat(DARK)),
        Part::Gloss => gloss.max(V3::splat(DARK)),
    }
}
