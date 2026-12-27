//! A traced frame made ready for the filter: fireflies brought down,
//! everything laid out in planes, and light divided by the reflectance that
//! patterns it, so that it can be compared with that of other frames.

use super::chance;
use super::outlier::{self, Calm};
use super::plane::{colour, Plane};
use super::rush;
use super::signal::Signal;
use em_base::{Xf, V3};
use em_render::{Frame, Overlay, Part};
use em_scene::Camera;
use std::array::from_fn;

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

/// Light of one kind from surfaces. A pixel through which no path went has none
/// of its own.
pub struct Lit {
    /// What paths have brought, and the reflectance they met.
    pub light: [Plane; 3],
    pub met: [Plane; 3],
    /// The same divided by the reflectance that is there, for every pixel: how
    /// much falls on a surface is told by its surroundings where it has to be.
    /// And how bright that is.
    pub even: Signal,
    pub bright: Plane,
}

pub struct Plate {
    pub w: usize,
    pub h: usize,
    pub camera: Camera,
    /// Light that is seen directly, and the sun in smooth surfaces. There is
    /// nothing to divide them by.
    pub(super) air: Signal,
    pub(super) shine: Signal,
    /// That from surfaces, in the order of `Part::LIT`, and how many paths of
    /// every pixel have brought it.
    pub(super) lit: [Lit; Part::LIT.len()],
    pub(super) paths: Plane,
    /// Indexed by `Guide`.
    pub(super) guides: [Signal; GUIDES.len()],
    /// First surfaces, as in `Frame`.
    pub(super) item: Vec<u32>,
    pub(super) pos: Vec<V3>,
    pub(super) items: Vec<(u64, Xf)>,
    /// Radius of the smallest blur disc in every pixel.
    pub(super) blur: Plane,
    pub(super) overlay: Vec<Overlay>,
}

impl Plate {
    pub fn new(f: &Frame) -> Plate {
        let (w, h, g) = (f.w, f.h, &f.guides);
        let Calm { air, var, lit } = outlier::calm(f);
        let guides = GUIDES.map(|k| {
            let var = &g.var[k as usize];
            match k {
                Guide::Body => Signal::colour(w, h, |i| g.body[i], |i| var[i]),
                Guide::Gloss => Signal::colour(w, h, |i| g.gloss[i], |i| var[i]),
                Guide::Normal => Signal::colour(w, h, |i| g.normal[i], |i| var[i]),
                Guide::Depth => Signal::scalar(w, h, |i| g.depth[i] * DEPTH, |i| var[i] * DEPTH * DEPTH),
            }
        });
        let paths = Plane::from_fn(w, h, |i| f.lit[0].light.count[i] as f32);
        // The first two guides are the reflectances.
        let lit = from_fn(|k| {
            let (light, met) = (colour(w, h, |i| lit[k][i]), colour(w, h, |i| f.lit[k].met[i]));
            let there = chance::known(&guides[k].c, &Plane::from_fn(w, h, |i| g.var[k][i]));
            let even = chance::even(&light, &met, &paths, &there);
            Lit { light, met, bright: even.grey(), even }
        });
        Plate {
            w,
            h,
            camera: f.camera.clone(),
            air: Signal::colour(w, h, |i| air[i], |i| var[i]),
            shine: Signal::colour(w, h, |i| f.shine.light.mean[i], |i| f.shine.var[i]),
            lit,
            paths,
            guides,
            item: f.item.clone(),
            pos: f.pos.clone(),
            items: f.items.clone(),
            blur: Plane::from_fn(w, h, |i| g.blur[i]),
            overlay: rush::lay(f),
        }
    }
}

/// The reflectance a kind of light is divided by.
pub fn under(part: Part, body: V3, gloss: V3) -> V3 {
    match part {
        Part::Air | Part::Shine => V3::ONE,
        Part::Body => body.max(V3::splat(DARK)),
        Part::Gloss => gloss.max(V3::splat(DARK)),
    }
}
