//! The wavefront path tracer.
//!
//! A tile's paths live in parallel arrays. Every pass of the main loop traces
//! all live rays, resolves what happened along each segment (`segment`),
//! groups surface hits by material, looks the surface up (`surface`), scatters
//! eight lanes at a time (`scatter`), then traces the shadow rays that
//! shading requested (`shadow`). `record` turns finished paths into pixels.

mod aim;
mod air;
mod cone;
mod direct;
mod record;
mod scatter;
mod segment;
mod settle;
mod shadow;
pub(crate) mod surface;

use crate::bodies::Inside;
use crate::bounced::Asked;
use crate::camera;
use crate::frame::{Part, Settings, PARTS};
use crate::lens::Lens;
use crate::media::offsets;
use crate::neighbours::Neighbours;
use crate::prepare::Prepared;
use em_base::hash::combine;
use em_base::sampler::Sampler8;
use em_base::{Fx8, Ix8, Mx8, V3x8, LANES, V3};
use em_field::{Machine, CHUNK};
use em_geo::{Hit, Ray};
pub(crate) use aim::{sent, Aim};
use cone::{Beside, SURE};
pub use record::{Probe, Record};
use segment::Finds;
pub(crate) use settle::{received, scout, Start};
use shadow::ShadowRay;
use std::array::from_fn;
use surface::Faces;

/// Paths traced side by side.
const BATCH: usize = 4096;
/// Most hits shaded by one run of a material program.
pub(crate) const GROUP: usize = CHUNK * LANES;
const NOWHERE: u32 = u32::MAX;

/// What lies between a path's last wide scattering and its next surface. Some
/// light that is met after it has been counted already: by `Caustics` if the
/// path crossed a clear body or mirror last (`Past`), by `Glow` if it came
/// straight out of a body that it had crossed.
#[derive(Copy, Clone, PartialEq)]
enum Chain {
    /// Still as the lens would see it, or as a mirror lobe does.
    Seen,
    /// Left a rough surface by a wide lobe.
    Wide,
    /// Then passed mirror-like surfaces, that of this item last.
    Past(u32),
    /// Left a translucent body far from where it had entered.
    Crossed,
}

struct Paths {
    /// Pixel of the tile and which sample of it this is.
    pixel: Vec<u32>,
    index: Vec<u32>,
    /// Belongs to the second half of the pixel's samples.
    late: Vec<bool>,
    seed: Vec<u32>,
    /// What the path counts for in its pixel, and the work it has made so far.
    weight: Vec<f32>,
    work: Vec<f32>,
    o: Vec<V3>,
    d: Vec<V3>,
    /// Where the straight stretch began that the path is on; `o` moves along
    /// it past things that do not turn the path. Lamps were asked for there.
    from: Vec<V3>,
    beta: Vec<V3>,
    /// Side from which light was asked for at the last surface; zero for both.
    side: Vec<V3>,
    /// Shutter time in [0, 1].
    s: Vec<f32>,
    /// Density with which `d` was sampled, against which the chance to find
    /// light by asking is weighed. Negative after a mirror, and `-SURE` where
    /// nobody asked.
    pdf: Vec<f32>,
    /// Density per area with which the path met the surface at `from`, over
    /// the cosine at which it left. Infinite where `Spots` could not have led
    /// there: behind a mirror, or if the lobe taken was not the matte one.
    found: Vec<f32>,
    /// Radius of the ray footprint at `o` and its growth per cm.
    foot: Vec<f32>,
    spread: Vec<f32>,
    /// By how much curved mirrors and lenses have opened the cone that a pixel
    /// sees. Where they focus it is not known, so only the sky goes by it.
    fan: Vec<f32>,
    /// GGX width that the lobes of coming surfaces have at least.
    blur: Vec<f32>,
    /// Clear bodies the path is inside of.
    inside: Vec<Inside>,
    /// Bounces so far, but for those off and through clear bodies: light runs
    /// along in the wall of a glass for dozens of them.
    turns: Vec<u8>,
    /// Which kind of light the path is collecting.
    part: Vec<Part>,
    chain: Vec<Chain>,
    /// Other rays of the pixel where the path last set out, if they are known.
    neighbours: Neighbours<Vec<V3>>,
    beside: Vec<Beside>,
    /// Has a next wave.
    goes_on: Vec<bool>,
    // Results, as `Frame` describes them.
    light: [Vec<V3>; PARTS],
    body: Vec<V3>,
    gloss: Vec<V3>,
    normal: Vec<V3>,
    /// Distance travelled before the first rough surface.
    depth: Vec<f32>,
    pos: Vec<V3>,
    item: Vec<u32>,
}

impl Paths {
    fn new(n: usize) -> Paths {
        let v = || vec![V3::ZERO; n];
        let f = || vec![0.0f32; n];
        Paths {
            pixel: vec![0; n],
            index: vec![0; n],
            late: vec![false; n],
            seed: vec![0; n],
            weight: f(),
            work: vec![work::PATH; n],
            o: v(),
            d: v(),
            from: v(),
            beta: vec![V3::ONE; n],
            side: v(),
            s: f(),
            pdf: vec![-SURE; n],
            found: vec![f32::INFINITY; n],
            foot: f(),
            spread: f(),
            fan: f(),
            blur: f(),
            inside: vec![Inside::AIR; n],
            turns: vec![0; n],
            part: vec![Part::Air; n],
            chain: vec![Chain::Seen; n],
            neighbours: Neighbours { dp: from_fn(|_| v()), dd: from_fn(|_| v()) },
            beside: vec![Beside::Lens; n],
            goes_on: vec![false; n],
            light: from_fn(|_| v()),
            body: v(),
            gloss: v(),
            normal: v(),
            depth: f(),
            pos: v(),
            item: vec![NOWHERE; n],
        }
    }

    /// Set out from `o` in a new direction.
    fn turn(&mut self, i: usize, o: V3, d: V3) {
        (self.o[i], self.from[i], self.d[i]) = (o, o, d);
    }

    /// The same for the paths `idx` that are set in `lanes`.
    fn turn8(&mut self, idx: &[u32; LANES], lanes: Mx8, o: V3x8, d: V3x8) {
        o.store_at(&mut self.o, idx, lanes);
        o.store_at(&mut self.from, idx, lanes);
        d.store_at(&mut self.d, idx, lanes);
    }

    /// Carry on behind surfaces as if they were not there.
    fn pass_by(&mut self, idx: &[u32; LANES], lanes: Mx8, f: &Faces) {
        (f.at.p - f.ng * offsets(f.at.p)).store_at(&mut self.o, idx, lanes);
        f.foot.store_at(&mut self.foot, idx, lanes);
        lanes.each().for_each(|l| self.goes_on[idx[l] as usize] = true);
    }

    fn add(&mut self, i: usize, light: V3) {
        self.light[self.part[i] as usize][i] += light;
    }

    fn sampler(&self, idx: &[u32; LANES]) -> Sampler8 {
        Sampler8 {
            seed: Ix8::from_array(from_fn(|l| self.seed[idx[l] as usize] as i32)),
            index: Ix8::from_array(from_fn(|l| self.index[idx[l] as usize] as i32)),
        }
    }
}

/// Waves a path may spend on passing through things on top of its bounces.
const PASSING: u32 = 52;

/// Groups of random numbers used per wave, after those of the camera.
const WAVE_DIMS: u32 = 9;
mod dim {
    /// Through the body or not.
    pub const BODY: u32 = 0;
    /// Which lobe, and where in it.
    pub const LOBE: u32 = 1;
    /// Which lamp, and where on it.
    pub const LIGHT: u32 = 2;
    /// Which of several looks at lamps is kept.
    pub const LOOK: u32 = 3;
    pub const ROULETTE: u32 = 4;
    pub const CUT: u32 = 5;
    pub const BEAM: u32 = 6;
    pub const SPOT: u32 = 8;
}

/// What the stages of a path cost, in closest-hit rays.
mod work {
    pub const PATH: f32 = 1.0;
    pub const RAY: f32 = 1.0;
    pub const SHADE: f32 = 3.0;
    /// One step of a walk below a surface.
    pub const STEP: f32 = 0.5;
}

/// Render the rectangle `[x, y, w, h]`. `range` tells how many samples a
/// pixel already has and how many it shall have.
pub fn render_tile(r: &Prepared, set: &Settings, [x0, y0, w, h]: [usize; 4], range: impl Fn(usize, usize) -> (u32, u32)) -> Record {
    let mut tracer = Tracer::new(r, set, Errand::Picture);
    let mut out = Record::new(w, h);
    let mut spans = vec![];
    let mut room = BATCH as u32;
    for pixel in 0..(w * h) as u32 {
        let (x, y) = (x0 + pixel as usize % w, y0 + pixel as usize / w);
        let (mut first, total) = range(x, y);
        while first < total {
            let count = room.min(total - first);
            spans.push(Span { pixel, x, y, first, count, half: total / 2 });
            (first, room) = (first + count, room - count);
            if room == 0 {
                out.add(&tracer.batch(&spans));
                spans.clear();
                room = BATCH as u32;
            }
        }
    }
    if !spans.is_empty() {
        out.add(&tracer.batch(&spans));
    }
    out
}

/// Consecutive samples of one pixel, `first` and the `count` from there on.
struct Span {
    /// Place in the tile and in the picture.
    pixel: u32,
    x: usize,
    y: usize,
    first: u32,
    count: u32,
    /// Where the second half of the pixel's samples begins.
    half: u32,
}

/// Path space regularisation (Kaplanyan and Dachsbacher 2013): the share of a
/// lobe's width that later lobes on the path have at least. A lamp seen in a
/// glossy thing by a matte one is a rare bright accident; through a wider lobe
/// it is found by asking the lamp. Shrinks with more samples, so the picture
/// still converges to the exact one.
fn soften(set: &Settings) -> f32 {
    if set.exact {
        0.0
    } else {
        0.4 * (set.spp as f32).powf(-0.25)
    }
}

/// What paths are sent out for.
#[derive(Copy, Clone, PartialEq)]
enum Errand {
    /// A picture.
    Picture,
    /// To see where in the scene those of the picture will ask `Bounced`.
    Scout,
    /// The light at a place where they do, but for what comes to it straight
    /// from lamps.
    Place,
}

struct Tracer<'a> {
    r: &'a Prepared<'a>,
    set: &'a Settings,
    errand: Errand,
    soften: f32,
    machine: Machine,
    /// What scouts have found.
    asked: Vec<Asked>,
    // To be worked off in each wave.
    /// Paths at a surface, by its material.
    arrived: Vec<Vec<u32>>,
    finds: Finds,
    shadows: Vec<ShadowRay>,
}

impl<'a> Tracer<'a> {
    fn new(r: &'a Prepared<'a>, set: &'a Settings, errand: Errand) -> Tracer<'a> {
        Tracer {
            r,
            set,
            errand,
            soften: soften(set),
            machine: Machine::default(),
            asked: vec![],
            arrived: vec![vec![]; r.matter.materials.len()],
            finds: Finds::default(),
            shadows: vec![],
        }
    }

    /// Trace the samples in `spans` to completion.
    fn batch(&mut self, spans: &[Span]) -> Paths {
        let mut p = Paths::new(spans.iter().map(|s| s.count as usize).sum());
        self.start(&mut p, spans);
        self.trace(&mut p);
        p
    }

    /// Follow paths that have set out to their ends.
    fn trace(&mut self, p: &mut Paths) {
        let first = (0..p.o.len()).map(|i| self.meet(p, i)).collect();
        self.follow(p, first);
    }

    /// The same, if it is known what they meet first.
    fn follow(&mut self, p: &mut Paths, first: Vec<Hit>) {
        let mut live: Vec<u32> = (0..first.len() as u32).collect();
        let mut hits = first;
        // Cut-outs, nested boundaries and clear bodies cost a wave but not a
        // bounce.
        for wave in 0..self.set.bounces + PASSING {
            for &i in &live {
                self.segment(p, i, &hits[i as usize], wave);
            }
            self.collect(p);
            for mat in 0..self.arrived.len() {
                let mut arrived = std::mem::take(&mut self.arrived[mat]);
                for idx in arrived.chunks(GROUP) {
                    self.shade(p, &hits, mat as u32, idx, wave);
                }
                arrived.clear();
                self.arrived[mat] = arrived;
            }
            self.resolve_shadows(p);
            live.retain(|&i| std::mem::take(&mut p.goes_on[i as usize]));
            if live.is_empty() {
                break;
            }
            for &i in &live {
                hits[i as usize] = self.meet(p, i as usize);
            }
        }
    }

    /// The next thing on the way of a path.
    fn meet(&self, p: &mut Paths, i: usize) -> Hit {
        p.work[i] += work::RAY;
        let ray = Ray { o: p.o[i], d: p.d[i], tmin: 0.0, tmax: f32::INFINITY };
        if p.beside[i] == Beside::Lens {
            self.look(ray, p.s[i])
        } else {
            self.r.matter.world.hit(ray, p.s[i])
        }
    }

    /// What the camera shows along a ray. It looks through things that are off
    /// camera and through lamps that are drawn separately, however many.
    fn look(&self, mut ray: Ray, s: f32) -> Hit {
        let shown = |item: u32| !self.r.scene.items[item as usize].off_camera && !self.r.bokeh.draws(item);
        loop {
            let hit = self.r.matter.world.hit(ray, s);
            if hit.item == Hit::NONE || shown(hit.item) {
                return hit;
            }
            // The next number there is: a larger step would skip what lies
            // right behind, a smaller one could stay in place for ever.
            ray.tmin = hit.t.next_up();
        }
    }

    /// Send out the camera rays of `spans`.
    fn start(&self, p: &mut Paths, spans: &[Span]) {
        let set = self.set;
        let cam = &self.r.scene.camera;
        let mut place = Vec::with_capacity(p.o.len());
        for s in spans {
            let seed = combine(combine(s.x as u32 | (s.y as u32) << 16, set.seed), 0x51_ab);
            for index in s.first..s.first + s.count {
                let i = place.len();
                (p.pixel[i], p.index[i], p.late[i], p.seed[i]) = (s.pixel, index, index >= s.half, seed);
                place.push((s.x as f32, s.y as f32));
            }
        }
        // Angle covered by half a pixel.
        let spread = cam.half_pixel(set.w);
        let lens = Lens::new(cam);
        let n = place.len();
        for k in (0..n).step_by(LANES) {
            let idx: [u32; LANES] = from_fn(|l| (k + l).min(n - 1) as u32);
            let at = idx.map(|i| place[i as usize]);
            let pixel = (Fx8::from_array(at.map(|a| a.0)), Fx8::from_array(at.map(|a| a.1)));
            let rays = camera::rays(cam, &lens, set.w, set.h, pixel, &p.sampler(&idx));
            let lanes = Mx8::first(n - k);
            p.turn8(&idx, lanes, rays.o, rays.d);
            rays.s.store_at(&mut p.s, &idx, lanes);
            rays.weight.store_at(&mut p.weight, &idx, lanes);
            V3x8::gray(rays.weight).store_at(&mut p.beta, &idx, lanes);
        }
        p.spread.fill(spread);
    }
}

/// How many independent samples the looks at lights are worth when weighed
/// against directions chosen by the surface.
const WORTH: f32 = 2.0;

