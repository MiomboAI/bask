//! A traced frame made ready for the filter: fireflies brought down, light
//! divided by the reflectance that patterns it, everything laid out in
//! planes.

use super::chance;
use super::lit::{Lit, LIT};
use super::outlier;
use super::plane::Plane;
use super::signal::Signal;
use em_base::{Xf, V3};
use em_render::{Frame, Overlay, Part};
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

/// A picture of light and of what tells which of its pixels belong together.
pub struct Layers {
    pub w: usize,
    pub h: usize,
    /// Kinds of light, and they themselves divided by their reflectance.
    pub kinds: &'static [Part],
    pub light: Vec<Signal>,
    /// Indexed by `Guide`.
    pub guides: [Signal; GUIDES.len()],
    /// First surfaces, as in `Frame`.
    pub item: Vec<u32>,
    pub pos: Vec<V3>,
}

pub struct Plate {
    pub w: usize,
    pub h: usize,
    pub camera: Camera,
    /// All kinds of light in the order of `Part`. Those from surfaces are in a
    /// smaller picture of their own if squares of pixels share them.
    pub(super) layers: Vec<Layers>,
    pub(super) overlay: Vec<Overlay>,
    pub(super) items: Vec<(u64, Xf)>,
}

impl Plate {
    pub fn new(f: &Frame) -> Plate {
        let (w, h, g, lit) = (f.w, f.h, &f.guides, Lit::new(f));
        let guides = GUIDES.map(|k| {
            let var = &g.var[k as usize];
            match k {
                Guide::Body => Signal::colour(w, h, |i| g.body[i], |i| var[i]),
                Guide::Gloss => Signal::colour(w, h, |i| g.gloss[i], |i| var[i]),
                Guide::Normal => Signal::colour(w, h, |i| g.normal[i], |i| var[i]),
                Guide::Depth => Signal::scalar(w, h, |i| g.depth[i] * DEPTH, |i| var[i] * DEPTH * DEPTH),
            }
        });
        // The same for squares, if light comes by them.
        let small = (f.side > 1).then(|| guides.each_ref().map(Signal::half));
        let doubt = |k: usize| {
            let own = Plane::from_fn(w, h, |i| g.var[k][i]);
            if f.side > 1 { own.half().map(|v| 0.25 * v) } else { own }
        };
        let (calm, var) = outlier::calm(f, &lit);
        let [air, body, gloss] = &calm;
        let there = small.as_ref().unwrap_or(&guides);
        let even = |light: &[V3], k: usize| chance::even(light, &lit.met[k], &there[k].c, &doubt(k));
        // What is seen directly has met nothing to divide it by.
        let (air, from) = (Signal::colour(w, h, |i| air[i], |i| var[i]), [even(body, 0), even(gloss, 1)]);
        let picture = |kinds, light: Vec<Signal>, guides| Layers { w, h, kinds, light, guides, item: f.item.clone(), pos: f.pos.clone() };
        let layers = match small {
            None => vec![picture(&Part::ALL, std::iter::once(air).chain(from).collect(), guides)],
            Some(small) => {
                let from = Layers { w: lit.w, h: lit.h, kinds: &LIT, light: from.into(), guides: small, item: lit.item.to_vec(), pos: lit.pos.to_vec() };
                vec![picture(&[Part::Air], vec![air], guides), from]
            }
        };
        Plate { w, h, camera: f.camera.clone(), layers, overlay: f.overlay.clone(), items: f.items.clone() }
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
