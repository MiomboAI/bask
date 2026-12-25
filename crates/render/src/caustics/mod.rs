//! Light that reaches rough surfaces through glass and liquid or off mirrors.
//!
//! Paths from the camera find such light only by accident, so it is followed
//! from the lights instead: a lattice of beams goes from every light through
//! a window in front of every clear body, bends with it, and leaves patches
//! of light where it lands. What they add up to is kept in cells about the
//! size of a pixel, where rough path vertices find it; the path tracer leaves
//! out what is held there already (`owns`).
//!
//! The lattice is tied to the body and the light, not to chance, so the
//! pattern is free of noise and moves as smoothly as they do.

mod aim;
mod beam;
mod cast;
mod follow;
mod splat;

pub use splat::Found;

use crate::camera::Projection;
use crate::cells::{Cell, Cells};
use crate::frame::Settings;
use crate::path::surface::{locate, look_up, surface};
use crate::prepare::Prepared;
use cast::Cast;
use em_base::{hash, Fx8, V3x8, V3};
use em_field::Machine;
use em_geo::Hit;
use em_scene::{Camera, LightShape, Slot};
use em_shade::Bsdf;
use follow::Landing;
use splat::{Splat, Splats};

/// Widest patch of a light, in radians from its middle as seen from the glass.
const WIDEST: f32 = 0.15;
/// Most beams to send, per pixel of the picture.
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
/// How much coarser patches may be where the camera does not look.
const UNSEEN: f32 = 8.0;

#[derive(Default)]
pub struct Caustics {
    splats: Splats,
    cells: Cells<6>,
    /// By light, then by item: is the light they pass on held here?
    owned: Vec<bool>,
    items: usize,
    sun: Option<u32>,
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
        let view = View::new(&r.scene.camera, set);
        let mut casts = vec![];
        for &item in &glass {
            let it = &r.matter.world.items[item as usize];
            let corners = it.xf.map(|x| it.shape.bounds().corners().map(|c| x.point(c))).concat();
            let whole = it.bounds();
            let px = view.pixel(whole.center());
            for (i, l) in lights.iter().enumerate() {
                let lamps = aim::patches(l, whole.center(), WIDEST);
                let windows: Vec<_> = lamps.iter().filter_map(|p| aim::Window::new(*p, &corners, r.bounds)).collect();
                if windows.is_empty() || windows.len() < lamps.len() {
                    continue;
                }
                owned[i * items + item as usize] = true;
                if whole.size().len() >= px * SMALLEST {
                    casts.extend(windows.into_iter().map(|w| Cast::new(w, item, px)));
                }
            }
        }
        // A coarse pass shows where the light goes and how finely it is drawn.
        let blur = |p: V3| view.blur(p);
        let first = cast::send(r, &casts, None);
        casts.iter_mut().zip(&first).for_each(|(c, landed)| c.refine(landed, blur));
        let cells: u64 = casts.iter().map(|c| c.cells()).sum();
        let most = ((set.w * set.h) as f32 * BEAMS).clamp(1e4, 1e6);
        let fine = set.caustics * if set.exact { EXACT } else { 1.0 };
        casts.iter_mut().for_each(|c| c.scale(fine * (most / cells as f32).sqrt().min(1.0)));
        let landed = cast::send(r, &casts, set.exact.then_some(set.seed));
        let splats: Vec<Splat> = landed
            .iter()
            .flatten()
            .filter_map(|Landing { beam: b, n }| {
                let faint = r.lights.level(b.o) * DIM;
                Splat::new(b, *n, 0.1 * blur(b.o)).thinned(faint, hash::unit(b.key))
            })
            .collect();
        let sun = lights.iter().position(|l| matches!(l.shape, LightShape::Sun { .. })).map(|i| i as u32);
        Caustics { splats: Splats::new(splats), cells: Cells::new(set.w * set.h * 4), owned, items, sun }
    }

    /// Light at `p`, on a surface with normal `n`, that came through glass or
    /// off a mirror, in the detail that a pixel `size` cm wide shows.
    /// Interpolated by random numbers `u`.
    #[inline(always)]
    pub fn at(&self, p: V3, n: V3, size: f32, u: [f32; 3]) -> Option<Found> {
        if self.splats.is_empty() {
            return None;
        }
        let [r, g, b, x, y, z] = self.cells.get(Cell::around(p, n, size, u), |c| {
            let f = self.splats.around(c.center(), c.edge() * SOFT);
            [f.flux.x, f.flux.y, f.flux.z, f.d.x, f.d.y, f.d.z]
        });
        let flux = V3::new(r, g, b);
        (flux.max_comp() > 0.0).then(|| Found { flux, d: V3::new(x, y, z) })
    }

    /// Does `at` account for light from `light` that meets `item` first on
    /// its way to a rough surface?
    #[inline(always)]
    pub fn owns(&self, light: u32, item: u32) -> bool {
        self.owned.get(light as usize * self.items + item as usize).copied().unwrap_or(false)
    }

    /// The same for the sun.
    #[inline(always)]
    pub fn owns_sun(&self, item: u32) -> bool {
        self.sun.is_some_and(|s| self.owns(s, item))
    }
}

/// How much detail the camera can see at a point.
struct View<'a> {
    camera: &'a Camera,
    projection: Projection,
    w: usize,
    h: usize,
}

impl View<'_> {
    fn new<'a>(camera: &'a Camera, set: &Settings) -> View<'a> {
        View { camera, projection: Projection::new(camera, set.w, set.h), w: set.w, h: set.h }
    }

    /// Size of a pixel at `p`, cm.
    fn pixel(&self, p: V3) -> f32 {
        (p - self.camera.xf[0].o).len() * 2.0 * self.camera.half_pixel(self.w)
    }

    /// Is `p` in the picture, or not far outside?
    fn sees(&self, p: V3) -> bool {
        let (w, h) = (self.w as f32, self.h as f32);
        let near = |(x, y): (f32, f32)| (x / w - 0.5).abs() < 0.6 && (y / h - 0.5).abs() < 0.6;
        self.camera.panorama || self.projection.of(p).is_some_and(near)
    }

    /// Detail that would be lost anyway at `p`, cm.
    fn blur(&self, p: V3) -> f32 {
        self.pixel(p) * BLUR * if self.sees(p) { 1.0 } else { UNSEEN }
    }
}

/// Does any part of an item act as a lens or a mirror?
fn bends_light(r: &Prepared, item: u32) -> bool {
    const TRIES: usize = 32;
    let it = &r.matter.world.items[item as usize];
    let n = it.shape.mesh.tri.len();
    let lamp = r.scene.items[item as usize].light.is_some();
    let may = |m: u32| {
        let m = &r.matter.materials[m as usize];
        !m.thin && (m.drives(Slot::Clear) || m.drives(Slot::Metal))
    };
    let mut hits: Vec<(u32, Hit)> = (0..TRIES.min(n))
        .map(|k| Hit { t: 0.0, u: 0.3, v: 0.3, tri: (k * n / TRIES.min(n)) as u32, item })
        .map(|h| (r.matter.material_at(&h), h))
        .filter(|(m, _)| !lamp && may(*m))
        .collect();
    hits.sort_by_key(|h| h.0);
    let mut machine = Machine::default();
    hits.chunk_by(|a, b| a.0 == b.0).any(|same| {
        let m = &r.matter.materials[same[0].0 as usize];
        let mut lanes: Vec<_> = same.iter().map(|(_, h)| locate(&r.matter, 0, h, V3::Y, 0.0, 0.0)).collect();
        let slots = look_up(&r.matter, &mut machine, m, &mut lanes);
        (0..lanes.len().div_ceil(8)).any(|g| {
            let n = V3x8::from_lanes(|l| lanes[(g * 8 + l).min(lanes.len() - 1)].n);
            Bsdf::new(&surface(m, &slots, g), n, V3x8::zero(), n, Fx8::splat(m.ior)).is_pure_mirror().any()
        })
    })
}
