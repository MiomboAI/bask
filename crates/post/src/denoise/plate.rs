//! A traced frame made ready for the filter: fireflies brought down,
//! everything laid out in planes, and light divided by the reflectance that
//! patterns it, so that it can be compared with that of other frames.

use super::chance;
use super::kept::{Form, Kept};
use super::outlier::{self, Calm};
use super::plane::{colour, each, Plane};
use super::rush;
use super::signal::Signal;
use em_base::{par, Xf, V3};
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

/// Light of one kind from surfaces. A pixel through which no path went has none
/// of its own.
pub struct Lit<P = Kept> {
    /// What paths have brought, and the reflectance they met.
    pub light: [P; 3],
    pub met: [P; 3],
    /// Mean square of how far the light of single ones is from that.
    pub apart: P,
}

/// The same divided by the reflectance that is there, for every pixel: how much
/// falls on a surface is told by its surroundings where it has to be. And how
/// bright that is.
pub struct Even {
    pub light: Signal<Kept>,
    pub bright: Kept,
}

/// Of the planes as they are made, or of those that wait in a window.
pub struct Plate<P = Kept> {
    pub w: usize,
    pub h: usize,
    pub camera: Camera,
    /// Light that is seen directly, and the sun in smooth surfaces. There is
    /// nothing to divide them by.
    pub(super) air: Signal<P>,
    pub(super) shine: Signal<P>,
    /// That from surfaces, in the order of `Part::LIT`, and how many paths of
    /// every pixel have brought it.
    pub(super) lit: [Lit<P>; Part::LIT.len()],
    pub(super) paths: P,
    /// In the same order, to be compared with other frames. A picture by itself
    /// has none.
    pub(super) even: Vec<Even>,
    /// Indexed by `Guide`.
    pub(super) guides: [Signal<P>; GUIDES.len()],
    /// First surfaces, as in `Frame`.
    pub(super) item: Vec<u32>,
    pub(super) pos: Vec<V3>,
    pub(super) items: Vec<(u64, Xf)>,
    pub(super) lamps: Vec<(V3, f32)>,
    /// Radius of the smallest blur disc in every pixel.
    pub(super) blur: P,
    pub(super) overlay: Vec<Overlay>,
}

impl Plate {
    /// A frame made ready to wait for the others of its window.
    pub fn new(f: &Frame) -> Plate {
        let p = Plate::laid(f);
        let keep = |s: Signal| s.keep(Form::Amount);
        let amount = |p: Plane| Kept::new(p, Form::Amount);
        // The first two guides are the reflectances.
        let even = par::map(p.lit.len(), |k| {
            let there = chance::known(&p.guides[k].c, &Plane::from_fn(p.w, p.h, |i| f.guides.var[k][i]));
            let light = chance::even(&p.lit[k].light, &p.lit[k].met, &p.lit[k].apart, &p.paths, &there, None);
            Even { bright: amount(light.grey()), light: keep(light) }
        });
        let lit = p.lit.map(|l| Lit { light: l.light.map(amount), met: l.met.map(amount), apart: amount(l.apart) });
        let [body, gloss, normal, depth] = p.guides;
        Plate {
            w: p.w,
            h: p.h,
            camera: p.camera,
            air: keep(p.air),
            shine: keep(p.shine),
            lit,
            paths: amount(p.paths),
            even,
            guides: [keep(body), keep(gloss), normal.keep(Form::Part), keep(depth)],
            item: p.item,
            pos: p.pos,
            items: p.items,
            lamps: p.lamps,
            blur: amount(p.blur),
            overlay: p.overlay,
        }
    }
}

impl Plate<Plane> {
    pub fn laid(f: &Frame) -> Plate<Plane> {
        let (w, h, g) = (f.w, f.h, &f.guides);
        let guide = |k: usize| {
            let var = &g.var[k];
            match GUIDES[k] {
                Guide::Body => Signal::colour(w, h, |i| g.body[i], |i| var[i]),
                Guide::Gloss => Signal::colour(w, h, |i| g.gloss[i], |i| var[i]),
                Guide::Normal => Signal::colour(w, h, |i| g.normal[i], |i| var[i]),
                Guide::Depth => Signal::scalar(w, h, |i| g.depth[i] * DEPTH, |i| var[i] * DEPTH * DEPTH),
            }
        };
        let (Calm { air, var, lit, apart }, guides) = par::join(|| outlier::calm(f), || par::array(guide));
        let [paths, blur] = each(w, h, |i| [f.lit[0].light.count[i] as f32, g.blur[i]]);
        let lit = |k: usize| Lit { light: colour(w, h, |i| lit[k][i]), met: colour(w, h, |i| f.lit[k].met[i]), apart: apart[k].with(&paths, |s, n| s / n.max(1.0)) };
        let seen = |k: usize| match k {
            0 => Signal::colour(w, h, |i| air[i], |i| var[i]),
            _ => Signal::colour(w, h, |i| f.shine.light.mean[i], |i| f.shine.var[i]),
        };
        let (lit, [air, shine]) = par::join(|| par::array(lit), || par::array(seen));
        Plate { w, h, camera: f.camera.clone(), air, shine, lit, paths, even: vec![], guides, item: f.item.clone(), pos: f.pos.clone(), lamps: f.lamps.clone(), items: f.items.clone(), blur, overlay: rush::lay(f) }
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
