//! The wavefront path tracer.
//!
//! A tile's paths live in parallel arrays. Every pass of the main loop traces
//! all live rays, resolves what happened along each segment (`segment`),
//! groups surface hits by material, looks the surface up (`surface`), scatters
//! eight lanes at a time (`scatter`), then traces the shadow rays that
//! shading requested (`shadow`). `record` turns finished paths into pixels.

mod record;
mod scatter;
mod segment;
mod shadow;
pub(crate) mod surface;

use crate::bodies::Inside;
use crate::camera;
use crate::frame::{Frame, Settings};
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::sampler::Sampler8;
use em_base::{Fx8, Ix8, V3};
use em_field::{Machine, CHUNK};
use em_geo::{Hit, Ray};
use shadow::ShadowRay;
use std::array::from_fn;

/// Paths per pixel handled in one batch; more samples run as further passes.
const PASS: u32 = 16;
const LANES: usize = 8;
/// Most hits shaded by one run of a material program.
const GROUP: usize = CHUNK * LANES;
const NOWHERE: u32 = u32::MAX;

/// Which output buffer a path feeds, decided at its first rough surface.
#[derive(Copy, Clone, PartialEq)]
enum Class {
    Undecided,
    Diffuse,
    Glossy,
}

struct Paths {
    o: Vec<V3>,
    d: Vec<V3>,
    beta: Vec<V3>,
    /// Shutter time in [0, 1].
    s: Vec<f32>,
    /// Density with which `d` was sampled; negative after a mirror, where
    /// light sampling had no chance and emission counts in full.
    pdf: Vec<f32>,
    /// Radius of the ray footprint at `o` and its growth per cm.
    foot: Vec<f32>,
    spread: Vec<f32>,
    /// Clear bodies the path is inside of.
    inside: Vec<Inside>,
    class: Vec<Class>,
    seed: Vec<u32>,
    index: Vec<u32>,
    // Results.
    diffuse: Vec<V3>,
    glossy: Vec<V3>,
    albedo: Vec<V3>,
    normal: Vec<V3>,
    pos: Vec<V3>,
    depth: Vec<f32>,
    item: Vec<u32>,
}

impl Paths {
    fn new(n: usize) -> Paths {
        let v = || vec![V3::ZERO; n];
        let f = || vec![0.0f32; n];
        Paths {
            o: v(),
            d: v(),
            beta: vec![V3::ONE; n],
            s: f(),
            pdf: vec![-1.0; n],
            foot: f(),
            spread: f(),
            inside: vec![Inside::AIR; n],
            class: vec![Class::Undecided; n],
            seed: vec![0; n],
            index: vec![0; n],
            diffuse: v(),
            glossy: v(),
            albedo: v(),
            normal: v(),
            pos: v(),
            depth: f(),
            item: vec![NOWHERE; n],
        }
    }

    fn add(&mut self, i: usize, light: V3) {
        match self.class[i] {
            Class::Diffuse => self.diffuse[i] += light,
            _ => self.glossy[i] += light,
        }
    }

    fn sampler(&self, idx: &[u32; LANES]) -> Sampler8 {
        Sampler8 {
            seed: Ix8::from_array(from_fn(|l| self.seed[idx[l] as usize] as i32)),
            index: Ix8::from_array(from_fn(|l| self.index[idx[l] as usize] as i32)),
        }
    }
}

/// Dimension pairs used per wave; the camera uses the first `CAMERA_DIMS`.
const CAMERA_DIMS: u32 = 4;
const WAVE_DIMS: u32 = 8;
mod dim {
    pub const LOBE: u32 = 0;
    pub const DIR: u32 = 1;
    pub const LIGHT: u32 = 2;
    pub const LIGHT_POS: u32 = 3;
    pub const ROULETTE: u32 = 4;
    pub const CUT: u32 = 5;
}

/// Render the rectangle `[x, y, w, h]`.
pub fn render_tile(r: &Prepared, set: &Settings, rect: [usize; 4]) -> Frame {
    let mut tracer = Tracer { r, set, machine: Machine::default(), shadows: vec![] };
    let mut out = record::Record::new(rect[2], rect[3]);
    let mut done = 0;
    while done < set.spp {
        let spp = PASS.min(set.spp - done);
        out.add(&tracer.batch(rect, done, spp), spp as usize);
        done += spp;
    }
    out.finish()
}

struct Tracer<'a> {
    r: &'a Prepared<'a>,
    set: &'a Settings,
    machine: Machine,
    shadows: Vec<ShadowRay>,
}

impl Tracer<'_> {
    /// Trace `spp` paths for every pixel of a rectangle to completion.
    fn batch(&mut self, [x0, y0, w, h]: [usize; 4], first: u32, spp: u32) -> Paths {
        let n = w * h * spp as usize;
        let mut p = Paths::new(n);
        self.start(&mut p, [x0, y0, w], first, spp);
        let mut live: Vec<u32> = (0..n as u32).collect();
        let mut hits = vec![Hit::MISS; n];
        let mut order: Vec<(u32, u32)> = vec![];
        // Passing through cut-outs and nested boundaries costs a wave but not
        // a bounce, so allow some extra.
        for wave in 0..self.set.bounces + 8 {
            for &i in &live {
                let i = i as usize;
                let ray = Ray { o: p.o[i], d: p.d[i], tmin: 0.0, tmax: f32::INFINITY };
                hits[i] = self.r.world.hit(ray, p.s[i]);
            }
            let mut next = Vec::with_capacity(live.len());
            order.clear();
            for &i in &live {
                self.segment(&mut p, i, &hits[i as usize], wave, &mut order, &mut next);
            }
            order.sort_unstable();
            let mut k = 0;
            while k < order.len() {
                let mat = order[k].0;
                let end = order[k..].iter().take(GROUP).take_while(|e| e.0 == mat).count() + k;
                let idx: Vec<u32> = order[k..end].iter().map(|e| e.1).collect();
                self.shade(&mut p, &hits, mat, &idx, wave, &mut next);
                k = end;
            }
            self.resolve_shadows(&mut p);
            if next.is_empty() || wave + 1 >= self.set.bounces + 8 {
                break;
            }
            next.sort_unstable();
            live = next;
        }
        p
    }

    fn start(&self, p: &mut Paths, [x0, y0, w]: [usize; 3], first: u32, spp: u32) {
        let set = self.set;
        let cam = &self.r.scene.camera;
        let n = p.o.len();
        for i in 0..n {
            let px = i / spp as usize;
            let (x, y) = (x0 + px % w, y0 + px / w);
            p.seed[i] = combine(combine(x as u32 | (y as u32) << 16, set.seed), 0x51_ab);
            p.index[i] = first + (i % spp as usize) as u32;
        }
        // Angle covered by half a pixel.
        let spread = cam.half_width() / set.w as f32;
        for k in (0..n).step_by(LANES) {
            let idx: [u32; LANES] = from_fn(|l| (k + l).min(n - 1) as u32);
            let q = p.sampler(&idx);
            let at = |f: fn(usize, usize, usize) -> usize, o: usize| {
                Fx8::from_array(from_fn(|l| (o + f(idx[l] as usize / spp as usize, w, 0)) as f32))
            };
            let (px, py) = (at(|p, w, _| p % w, x0), at(|p, w, _| p / w, y0));
            let (jx, jy) = q.get2(0);
            // Tent filter, one pixel either side.
            let tent = |u: Fx8| {
                let a = (u * 2.0).min(Fx8::splat(2.0));
                let lo = a.max(Fx8::zero()).sqrt() - 1.0;
                let hi = Fx8::one() - (Fx8::splat(2.0) - a).max(Fx8::zero()).sqrt();
                a.lt(Fx8::one()).select(lo, hi)
            };
            let s = q.get1(2);
            let rays = camera::rays(cam, set.w, set.h, px + tent(jx) + 0.5, py + tent(jy) + 0.5, q.get2(1), s);
            let (o, d, s) = (rays.o.to_lanes(), rays.d.to_lanes(), s.to_array());
            for l in 0..LANES.min(n - k) {
                p.o[k + l] = o[l];
                p.d[k + l] = d[l];
                p.s[k + l] = s[l];
                p.spread[k + l] = spread;
            }
        }
    }
}

/// Power-heuristic weight for light found by following a sampled direction.
fn mis(pdf: f32, light: f32) -> f32 {
    if pdf < 0.0 {
        1.0
    } else {
        let (a, b) = (pdf * pdf, light * light);
        a / (a + b).max(1e-30)
    }
}
