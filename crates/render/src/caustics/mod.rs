//! Light that reaches rough surfaces through glass and liquid or off mirrors.
//!
//! Paths from the camera find such light only by accident, so it is followed
//! from the lights instead: a lattice of beams goes from every light through
//! a window in front of every clear body, bends with it, and leaves patches
//! of light where it lands. What they add up to is kept in cells about the
//! size of a pixel, or of a square of pixels that share their paths, where rough
//! path vertices find it; the path tracer leaves out what is held there already
//! (`owns`).
//!
//! The lattice is tied to the body and the light, not to chance, so the
//! pattern is free of noise and moves as smoothly as they do.

mod aim;
mod beam;
mod cast;
mod follow;
mod splat;

pub use splat::Found;

use crate::cells::{Cell, Cells};
use crate::frame::Settings;
use crate::neighbours::CHANNELS;
use crate::path::surface::{look_up, surface, Faces};
use crate::prepare::Prepared;
use cast::Cast;
use em_base::{hash, Fx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::Hit;
use em_scene::Slot;
use em_shade::Bsdf;
use splat::{Splat, Splats};
use std::array::from_fn;
use std::sync::OnceLock;

/// Widest patch of a light, in radians from its middle as seen from the glass.
const WIDEST: f32 = 0.15;
/// Most beams to send, per pixel of the picture or square of pixels.
const BEAMS: f32 = 0.25;
/// How much closer they lie, along both axes, in a reference.
const EXACT: f32 = 3.0;
/// Pixels a body must cover for its caustics to be worth following.
const SMALLEST: f32 = 2.0;
/// Patches of light this much fainter than all light around are thinned out.
const DIM: f32 = 3e-3;
/// Deviation of the blur that makes a cell stand for its surroundings, in
/// edges.
const SOFT: f32 = 0.35;
/// Blur of the patches of light where they are looked at, in pixels: that of
/// a cell and of interpolating between cells.
const BLUR: f32 = 0.45;
/// Ways of light that are kept in a cell. Light through the side of a glass and
/// through its foot may both be there, and that from a mirror. And how many
/// numbers that makes, with the share of the sun by colours.
const WAYS: usize = 6;
const AGES: usize = WAYS + 3;
/// Colours seen this many pixels apart are looked up apart.
const APART: f32 = 0.1;
/// How much coarser patches may be where the camera does not look.
const UNSEEN: f32 = 8.0;

#[derive(Default)]
pub struct Caustics {
    splats: Splats,
    cells: Cells<6>,
    /// How far the light in a cell has come: which share of it is that of the sun,
    /// which has always been there, and so many ways that stand for the rest.
    /// Filled only if somebody asks.
    ages: OnceLock<Cells<AGES>>,
    /// Pixels to the side of what light is looked at in.
    grain: f32,
    /// By light, then by item: is the light they pass on held here?
    owned: Vec<bool>,
    items: usize,
}

impl Caustics {
    /// Follow light through the clear bodies of a scene.
    pub fn new(r: &Prepared, set: &Settings) -> Caustics {
        let lights = r.lights.list();
        let items = r.scene.items.len();
        let glass: Vec<u32> = (0..items as u32).filter(|&i| bends_light(r, i)).collect();
        if glass.is_empty() || lights.is_empty() || set.caustics <= 0.0 {
            return Caustics::default();
        }
        let mut owned = vec![false; lights.len() * items];
        let mut casts = vec![];
        for &item in &glass {
            let it = &r.matter.world.items[item as usize];
            let corners = [0.0, 1.0].map(|s| it.shape.bounds().corners().map(|c| it.at(s).point(c))).concat();
            let whole = it.bounds();
            let px = r.view.pixel(whole.center());
            for (i, l) in lights.iter().enumerate() {
                let lamps = aim::patches(l, whole.center(), WIDEST);
                let windows: Vec<_> = lamps.iter().filter_map(|p| aim::Window::new(*p, &corners)).collect();
                if windows.is_empty() || windows.len() < lamps.len() {
                    continue;
                }
                owned[i * items + item as usize] = true;
                if whole.size().len() >= px * SMALLEST {
                    casts.extend(windows.into_iter().map(|w| Cast::new(w, i as u32, item, px)));
                }
            }
        }
        // A coarse pass shows where the light goes and how finely it is drawn.
        // Detail that would be lost anyway.
        let squares = set.squares();
        let grain = squares.side as f32;
        let blur = |p: V3| r.view.pixel(p) * grain * BLUR * if r.view.sees(p) { 1.0 } else { UNSEEN };
        let first = cast::send(r, &casts, None);
        casts.iter_mut().zip(&first).for_each(|(c, landed)| c.refine(landed, blur));
        let cells: u64 = casts.iter().map(|c| c.cells()).sum();
        let most = (squares.len() as f32 * BEAMS).clamp(1e4, 1e6);
        let fine = set.caustics * if set.exact { EXACT } else { 1.0 };
        casts.iter_mut().for_each(|c| c.scale(fine * (most / cells as f32).sqrt().min(1.0)));
        let landed = cast::send(r, &casts, set.exact.then_some(set.seed));
        let splats: Vec<Splat> = landed
            .iter()
            .flatten()
            .flat_map(|l| Splat::landed(l, 0.1 * blur(l.beam.o), r.lights.level(l.beam.o) * DIM, hash::unit(l.beam.key)))
            .collect();
        Caustics { splats: Splats::new(splats), cells: Cells::new(squares.len() * 4), ages: OnceLock::new(), grain, owned, items }
    }

    /// Light at `p`, on the surface of `item` with normal `n`, that came
    /// through glass or off a mirror, in the detail that a pixel `size` cm
    /// wide shows. Interpolated by random numbers `u`. Who looks through water or
    /// glass sees the blue light of a place that lies `hue` further along the
    /// surface than that of the red.
    #[inline(always)]
    pub fn seen(&self, item: u32, p: V3, hue: V3, n: V3, size: f32, u: [f32; 3]) -> Option<Found> {
        if hue.len2() < (APART * size).powi(2) {
            return self.at(item, p, n, size, u);
        }
        let all = CHANNELS.map(|(aside, _)| self.at(item, p + hue * aside, n, size, u));
        let flux = V3::new(all[0].map_or(0.0, |f| f.flux.x), all[1].map_or(0.0, |f| f.flux.y), all[2].map_or(0.0, |f| f.flux.z));
        let d = all.into_iter().flatten().fold(V3::ZERO, |s, f| s + f.d * f.flux.max_comp());
        (flux.max_comp() > 0.0).then(|| Found { flux, d: d.norm() })
    }

    #[inline(always)]
    fn at(&self, item: u32, p: V3, n: V3, size: f32, u: [f32; 3]) -> Option<Found> {
        if self.splats.is_empty() {
            return None;
        }
        let cell = Cell::around(p, n, size * self.grain, u).of(hash::combine64(1, item as u64));
        let [r, g, b, x, y, z] = self.cells.get(cell, |c| {
            let f = self.splats.around(item, c.center(), c.edge() * SOFT);
            [f.flux.x, f.flux.y, f.flux.z, f.d.x, f.d.y, f.d.z]
        });
        let flux = V3::new(r, g, b);
        (flux.max_comp() > 0.0).then(|| Found { flux, d: V3::new(x, y, z) })
    }

    /// Which share of the light that is `seen` with the same `u` the sun has, by
    /// colours, and how far the rest has come from its lamp; by the random number
    /// `one` that is one of all ways there are.
    pub fn way(&self, item: u32, p: V3, n: V3, size: f32, u: [f32; 3], one: u32) -> (V3, f32) {
        let ages = self.ages.get_or_init(|| Cells::new(self.cells.room()));
        let cell = Cell::around(p, n, size * self.grain, u).of(hash::combine64(1, item as u64));
        let [r, g, b, some @ ..]: [f32; AGES] = ages.get(cell, |c| {
            let (sun, ways) = self.splats.ages::<WAYS>(item, c.center(), c.edge() * SOFT, hash::unit(c.key() as u32));
            from_fn(|k| if k < 3 { [sun.x, sun.y, sun.z][k] } else { ways[k - 3] })
        });
        (V3::new(r, g, b), some[one as usize % WAYS])
    }

    /// Does `at` account for light from `light` that meets `item` first on
    /// its way to a rough surface?
    #[inline(always)]
    pub fn owns(&self, light: u32, item: u32) -> bool {
        self.owned.get(light as usize * self.items + item as usize).copied().unwrap_or(false)
    }
}

/// Does any part of an item act as a lens or a mirror? No light passes by way
/// of lamps or of things that rays do not meet.
fn bends_light(r: &Prepared, item: u32) -> bool {
    const TRIES: usize = 32;
    let it = &r.matter.world.items[item as usize];
    if it.apart || r.scene.items[item as usize].light.is_some() {
        return false;
    }
    let n = it.shape.mesh.tri.len();
    let may = |m: u32| {
        let m = &r.matter.materials[m as usize];
        !m.thin && (m.drives(Slot::Clear) || m.drives(Slot::Metal))
    };
    let mut hits: Vec<(u32, Hit)> = (0..TRIES.min(n))
        .map(|k| Hit { t: 0.0, u: 0.3, v: 0.3, tri: (k * n / TRIES.min(n)) as u32, item, ..Hit::MISS })
        .map(|h| (r.matter.material_at(&h), h))
        .filter(|(m, _)| may(*m))
        .collect();
    hits.sort_by_key(|h| h.0);
    let mut machine = Machine::default();
    hits.chunk_by(|a, b| a.0 == b.0).any(|same| {
        let m = &r.matter.materials[same[0].0 as usize];
        let seen = |part: &[(u32, Hit)]| {
            let hits = from_fn(|l| &part[l.min(part.len() - 1)].1);
            Faces::new(&r.matter, hits, V3x8::splat(V3::Y), Fx8::zero(), Fx8::zero())
        };
        let mut faces: Vec<Faces> = same.chunks(LANES).map(seen).collect();
        let slots = look_up(&r.matter, &mut machine, m, &mut faces);
        faces.iter().enumerate().any(|(g, f)| {
            Bsdf::new(&surface(m, &slots, g), f.n, V3x8::zero(), f.n, Fx8::splat(m.ior)).is_pure_mirror().any()
        })
    })
}
