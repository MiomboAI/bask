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
mod late;
mod record;
mod scatter;
mod segment;
mod settle;
mod shadow;
mod shine;
mod spark;
pub(crate) mod surface;
mod touch;

use crate::bodies::Inside;
use crate::camera;
use crate::frame::{Part, Settings, PARTS};
use crate::lens::Lens;
use crate::lights::{Facing, Sees};
use crate::media::offsets;
use crate::neighbours::{Hues, Neighbours};
use crate::places::Asked;
use crate::prepare::Prepared;
use crate::rush::{Cast, Told};
use crate::sparks::Limits;
use em_base::hash::combine;
use em_base::sampler::Sampler8;
use em_base::{Fx8, Ix8, Mx8, V3x8, LANES, V3};
use em_field::{Machine, CHUNK};
use em_geo::{Hit, Ray, Rays};
use late::Log;
pub(crate) use aim::{sent, Aim};
pub(crate) use air::{air_ahead, lit_air, Aired};
use cone::{Beside, SURE};
pub(crate) use late::{late_tile, unpacked, Bundles, Come, Edge, Steps, ALWAYS, KINDS};
pub use record::{Common, Extras, Found, Probe, Record, Records};
pub(crate) use spark::{look_again, seed, Again, ONE, PUPIL};
pub use spark::{Shift, Spark};
use segment::Finds;
pub(crate) use settle::{received, scout};
use shadow::ShadowRay;
use std::array::from_fn;
use surface::Faces;
pub use touch::touch_tile;

/// Paths traced side by side.
const BATCH: usize = 4096;
/// What a path meets that shows nothing.
const GONE: Hit = Hit { item: NOWHERE - 2, ..Hit::MISS };
/// Most hits shaded by one run of a material program.
pub(crate) const GROUP: usize = CHUNK * LANES;
const NOWHERE: u32 = u32::MAX;

/// What lies between a path's last wide scattering and its next surface. Some
/// light that is met after it has been counted already: by `Caustics` if the
/// path crossed a clear body or mirror last (`Past`), by `Glow` if it came
/// straight out of a body that it had crossed, as `Part::Shine` if it is the sun
/// in a smooth surface.
#[derive(Copy, Clone, PartialEq)]
enum Chain {
    /// Still as the lens would see it, or as a mirror lobe does.
    Seen,
    /// Left a rough surface by a wide lobe.
    Wide,
    /// Left a smooth one that has been asked for the sun in it.
    Shone,
    /// Then passed mirror-like surfaces, that of this item last.
    Past(u32),
    /// Left a translucent body far from where it had entered.
    Crossed,
}

/// Light by the parts of the picture, of which a body sends on such a share.
fn told_apart(body_share: Option<V3>, light: V3) -> [V3; PARTS] {
    let mut parts = [V3::ZERO; PARTS];
    match body_share {
        None => parts[Part::Air as usize] = light,
        Some(share) => {
            let body = light * share;
            parts[Part::Body as usize] = body;
            parts[Part::Gloss as usize] = light - body;
        }
    }
    parts
}

struct Paths {
    /// How many there are but for companions, which stand behind the others.
    own: usize,
    /// Pixel of the tile and which sample of it this is.
    pixel: Vec<u32>,
    index: Vec<u32>,
    seed: Vec<u32>,
    /// The path for which this one collects, itself unless it is a companion.
    of: Vec<u32>,
    /// What the path counts for in its pixel, the work it has made so far, and
    /// how much that was when it had found out what there is to see.
    weight: Vec<f32>,
    work: Vec<f32>,
    glance: Vec<f32>,
    /// How many steps the last ray took.
    steps: Vec<f32>,
    o: Vec<V3>,
    d: Vec<V3>,
    /// How far it is from the lens to `o`, cm in air: what light goes through
    /// counts by its index.
    way: Vec<f32>,
    /// Where the straight stretch began that the path is on; `o` moves along
    /// it past things that do not turn the path. Lamps were asked for there.
    from: Vec<V3>,
    beta: Vec<V3>,
    /// For whose sake light was asked for at the last surface, as `Facing` has
    /// it: `side`, `mirrors`, `body`, `gloss` and `width2` in one, and `sees`.
    side: Vec<V3>,
    mirrors: Vec<V3>,
    sends: Vec<V3>,
    sees: Vec<Sees>,
    /// Whether the last surface asked for the sun apart from the other lights
    /// when weighing light sampling against the surface.
    split_sun: Vec<bool>,
    /// Shutter time in [0, 1].
    s: Vec<f32>,
    /// Density with which `d` was sampled, against which the chance to find
    /// light by asking is weighed. Negative after a mirror, and `-SURE` where
    /// nobody asked.
    pdf: Vec<f32>,
    /// Density per area with which the path met the surface at `from`, over
    /// the cosine at which it left. Infinite where `Spots` could not have led
    /// there: behind a mirror, or if places do not tell of the lobe taken.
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
    /// Which share of the light that the path collects is sent on by the body of the first
    /// surface, and not by its gloss. None before there is one.
    body_share: Vec<Option<V3>>,
    chain: Vec<Chain>,
    /// Other rays of the pixel where the path last set out, if they are known.
    neighbours: Neighbours<Vec<V3>>,
    beside: Vec<Beside>,
    /// And how its colours part, which they do only where neighbours are known.
    hues: Hues<Vec<V3>>,
    /// Has a next wave.
    goes_on: Vec<bool>,
    // Results, as `Frame` describes them.
    light: [Vec<V3>; PARTS],
    body: Vec<V3>,
    gloss: Vec<V3>,
    normal: Vec<V3>,
    /// Distance travelled before the first rough surface.
    depth: Vec<f32>,
    /// Radius of the smallest blur disc, in pixels, of what a path has seen on
    /// its way there.
    disc: Vec<f32>,
    /// What there was first on that way to show other things instead of itself.
    pane: Vec<Pane>,
    pos: Vec<V3>,
    item: Vec<u32>,
    /// Luminance from which on what a path sees by itself is a `Spark`, for a
    /// weight of one. That of the brightest it has seen, and how it moves.
    limit: Vec<f32>,
    glint: Vec<f32>,
    shift: Vec<Shift>,
    /// Where things that rush by are taken, what these paths tell of them.
    told: Vec<Told>,
    /// All light that is found, piece by piece, if somebody asks how long it
    /// has been under way.
    log: Option<Log>,
}

/// A mirror or a clear body that a path from the lens has come upon.
#[derive(Copy, Clone, Default)]
struct Pane {
    /// Where it lies: the direction from the lens, and how far away.
    d: V3,
    way: f32,
    /// Radius of its own blur disc, in pixels.
    disc: f32,
}

impl Paths {
    fn new(n: usize) -> Paths {
        let v = || vec![V3::ZERO; n];
        let f = || vec![0.0f32; n];
        Paths {
            own: n,
            pixel: vec![0; n],
            index: vec![0; n],
            seed: vec![0; n],
            of: (0..n as u32).collect(),
            weight: f(),
            work: vec![work::PATH; n],
            glance: vec![f32::INFINITY; n],
            steps: f(),
            o: v(),
            d: v(),
            way: f(),
            from: v(),
            beta: vec![V3::ONE; n],
            side: v(),
            mirrors: v(),
            sends: vec![V3::X; n],
            sees: vec![Sees::ALL; n],
            split_sun: vec![false; n],
            s: f(),
            pdf: vec![-SURE; n],
            found: vec![f32::INFINITY; n],
            foot: f(),
            spread: f(),
            fan: f(),
            blur: f(),
            inside: vec![Inside::AIR; n],
            turns: vec![0; n],
            body_share: vec![None; n],
            chain: vec![Chain::Seen; n],
            neighbours: Neighbours { dp: from_fn(|_| v()), dd: from_fn(|_| v()) },
            beside: vec![Beside::Lens; n],
            hues: Hues { dp: [v()], dd: [v()] },
            goes_on: vec![false; n],
            light: from_fn(|_| v()),
            body: v(),
            gloss: v(),
            normal: v(),
            depth: f(),
            disc: vec![f32::INFINITY; n],
            pane: vec![Pane::default(); n],
            pos: v(),
            item: vec![NOWHERE; n],
            limit: vec![f32::INFINITY; n],
            glint: f(),
            shift: vec![Shift::default(); n],
            told: vec![],
            log: None,
        }
    }

    /// A companion for path `i`: it stands where that one does, as if it had
    /// come the same way, and has collected nothing yet.
    fn split(&mut self, i: usize) -> u32 {
        fn twice<T: Clone>(v: &mut Vec<T>, i: usize) {
            v.push(v[i].clone());
        }
        let k = self.o.len() as u32;
        [&mut self.pixel, &mut self.index, &mut self.of].into_iter().for_each(|v| twice(v, i));
        self.seed.push(combine(self.seed[i], 0xc0));
        [&mut self.o, &mut self.d, &mut self.from, &mut self.beta, &mut self.side, &mut self.mirrors, &mut self.sends]
            .into_iter()
            .for_each(|v| twice(v, i));
        [&mut self.way, &mut self.steps, &mut self.s, &mut self.pdf, &mut self.found, &mut self.foot, &mut self.spread, &mut self.fan, &mut self.blur]
            .into_iter()
            .for_each(|v| twice(v, i));
        twice(&mut self.sees, i);
        twice(&mut self.split_sun, i);
        twice(&mut self.inside, i);
        twice(&mut self.turns, i);
        twice(&mut self.body_share, i);
        twice(&mut self.chain, i);
        self.neighbours.dp.iter_mut().chain(&mut self.neighbours.dd).for_each(|v| twice(v, i));
        self.hues.dp.iter_mut().chain(&mut self.hues.dd).for_each(|v| twice(v, i));
        twice(&mut self.beside, i);
        self.goes_on.push(false);
        let nothing = [&mut self.body, &mut self.gloss, &mut self.normal, &mut self.pos];
        self.light.iter_mut().chain(nothing).for_each(|v| v.push(V3::ZERO));
        twice(&mut self.limit, i);
        self.shift.push(Shift::default());
        [&mut self.work, &mut self.glint].into_iter().for_each(|v| v.push(0.0));
        [&mut self.weight, &mut self.depth].into_iter().for_each(|v| twice(v, i));
        twice(&mut self.pane, i);
        [&mut self.glance, &mut self.disc].into_iter().for_each(|v| v.push(f32::INFINITY));
        self.item.push(self.item[i]);
        if let Some(log) = &mut self.log {
            log.split(i);
        }
        k
    }

    /// Companions hand over what they have collected. Where things are is told
    /// by the paths themselves, which went the way that more of the light
    /// takes.
    fn gather(&mut self) {
        for k in self.own..self.o.len() {
            let i = self.of[k] as usize;
            for v in self.light.iter_mut().chain([&mut self.body, &mut self.gloss]) {
                let more = v[k];
                v[i] += more;
            }
            if self.glint[k] > self.glint[i] {
                (self.glint[i], self.shift[i]) = (self.glint[k], self.shift[k]);
            }
            self.glance[i] = self.glance_work(i) + self.glance_work(k);
            self.disc[i] = self.sharpest(i).min(self.sharpest(k));
            self.work[i] += self.work[k];
        }
    }

    /// What it would have cost to find out only what there is to see.
    fn glance_work(&self, i: usize) -> f32 {
        self.glance[i].min(self.work[i])
    }

    /// Radius of the smallest blur disc of all that a path has seen, or that of
    /// the pane behind which it came to nothing.
    fn sharpest(&self, i: usize) -> f32 {
        if self.disc[i].is_finite() { self.disc[i] } else { self.pane[i].disc }
    }

    /// Set out from `o` in a new direction.
    fn turn(&mut self, i: usize, o: V3, d: V3) {
        (self.o[i], self.from[i], self.d[i], self.split_sun[i]) = (o, o, d, false);
    }

    /// The same for the paths `idx` that are set in `lanes`.
    fn turn8(&mut self, idx: &[u32; LANES], lanes: Mx8, o: V3x8, d: V3x8) {
        o.store_at(&mut self.o, idx, lanes);
        o.store_at(&mut self.from, idx, lanes);
        d.store_at(&mut self.d, idx, lanes);
    }

    /// Carry on behind surfaces that do not turn the path.
    fn pass_by(&mut self, idx: &[u32; LANES], lanes: Mx8, f: &Faces) {
        (f.at.p - f.ng * offsets(f.at.p)).store_at(&mut self.o, idx, lanes);
        f.foot.store_at(&mut self.foot, idx, lanes);
        lanes.each().for_each(|l| self.goes_on[idx[l] as usize] = true);
    }

    /// The same as if there were none: where a leaf is cut out, a pixel shows
    /// what lies behind it.
    fn pass_through(&mut self, idx: &[u32; LANES], lanes: Mx8, f: &Faces) {
        self.pass_by(idx, lanes, f);
        for (i, item) in lanes.each().map(|l| (idx[l] as usize, f.item[l])) {
            if self.item[i] == item && self.beside[i] == Beside::Lens {
                self.item[i] = NOWHERE;
            }
        }
    }

    /// Surfaces of the kind `f` ask for light for the paths `idx` that are set
    /// in `lanes`.
    fn face(&mut self, idx: &[u32; LANES], lanes: Mx8, f: &Facing) {
        f.side.store_at(&mut self.side, idx, lanes);
        f.mirrors.store_at(&mut self.mirrors, idx, lanes);
        V3x8::new(f.body, f.gloss, f.width2).store_at(&mut self.sends, idx, lanes);
        lanes.each().for_each(|l| self.sees[idx[l] as usize] = f.sees[l]);
    }

    fn facing(&self, idx: &[u32; LANES]) -> Facing {
        let sends = V3x8::load_at(&self.sends, idx);
        let (side, mirrors) = (V3x8::load_at(&self.side, idx), V3x8::load_at(&self.mirrors, idx));
        Facing { side, mirrors, body: sends.x, gloss: sends.y, width2: sends.z, sees: idx.map(|i| self.sees[i as usize]) }
    }

    fn split_sun(&self, idx: &[u32; LANES]) -> Mx8 {
        Mx8::from_bits((0..LANES).fold(0, |m, l| m | (self.split_sun[idx[l] as usize] as u32) << l))
    }

    /// Path `i` has found `light` that is `way` old when it gets to the lens, as
    /// `Paths::way` counts, or `ALWAYS`.
    fn add(&mut self, i: usize, light: V3, way: f32) {
        self.add_parts(i, &told_apart(self.body_share[i], light), way);
    }

    /// The same if it is known which parts of the picture it belongs to.
    fn add_parts(&mut self, i: usize, parts: &[V3; PARTS], way: f32) {
        self.light.iter_mut().zip(parts).for_each(|(sum, light)| sum[i] += *light);
        if let Some(log) = &mut self.log {
            // What a path comes upon later, thrown back by glass around a lamp, was found by few,
            // and would be white dots if it were not evened out.
            let edge = self.body_share[i].is_none() || way != ALWAYS && log.straight(i);
            log.note(i, parts, way, edge);
        }
    }

    /// Path `i` has not met a rough surface yet.
    fn is_unmet(&self, i: usize) -> bool {
        self.body_share[i].is_none()
    }

    /// Those of the paths `idx` that have not.
    fn unmet(&self, idx: &[u32; LANES]) -> Mx8 {
        Mx8::from_bits((0..LANES).fold(0, |m, l| m | (self.is_unmet(idx[l] as usize) as u32) << l))
    }

    /// Those of the paths `idx` that are still on their way straight from the
    /// lens, without having bent off a mirror or through a clear body.
    fn straight(&self, idx: &[u32; LANES]) -> Mx8 {
        Mx8::from_bits((0..LANES).fold(0, |m, l| m | ((self.beside[idx[l] as usize] == Beside::Lens) as u32) << l))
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
    /// Which of several looks at lamps is kept, and where on the sun's disc.
    pub const LOOK: u32 = 3;
    pub const ROULETTE: u32 = 4;
    pub const CUT: u32 = 5;
    pub const BEAM: u32 = 6;
    pub const SPOT: u32 = 8;
}

/// What the stages of a path cost, nanoseconds. Fitted to the times of paths
/// and glances in 19 scenes, which it tells to within a fifth or so; only the
/// proportions matter.
mod work {
    pub const PATH: f32 = 220.0;
    /// A step of a ray through the trees.
    pub const STEP: f32 = 46.0;
    /// To look a surface up, times what its material costs by itself.
    pub const LOOK: f32 = 0.6;
    /// A shadow ray, and what it costs more for every step that the ray before
    /// it took: both are in the same thicket.
    pub const SHADOW: f32 = 456.0;
    pub const SHADOW_STEP: f32 = 28.0;
    /// A step of a walk below a surface.
    pub const BELOW: f32 = 392.0;
}

/// What the paths of a tile are sent out for, what they are to show, and from
/// where on what they see is a spark.
#[derive(Copy, Clone)]
pub struct Order<'a> {
    pub errand: Errand,
    pub cast: Cast,
    pub limits: Option<&'a Limits>,
}

/// Send paths into the rectangle `[x, y, w, h]` and add them `to` its record.
/// `range` tells how many samples a pixel already has and how many it shall
/// have.
pub fn render_tile(r: &Prepared, set: &Settings, order: Order, rect: [usize; 4], to: &mut Record, range: impl Fn(usize, usize) -> (u32, u32)) {
    let Order { errand, cast, limits } = order;
    let mut tracer = Tracer { cast, limits, ..Tracer::new(r, set, errand) };
    let lit = errand == Errand::Picture;
    by_batches(rect, range, |spans| to.add(&tracer.batch(spans), set.w, lit));
}

/// Cut the samples of the rectangle `[x, y, w, h]` into batches; `range` tells
/// from which to which a pixel gets.
fn by_batches([x0, y0, w, h]: [usize; 4], range: impl Fn(usize, usize) -> (u32, u32), mut each: impl FnMut(&[Span])) {
    let mut spans = vec![];
    let mut room = BATCH as u32;
    for pixel in 0..(w * h) as u32 {
        let (x, y) = (x0 + pixel as usize % w, y0 + pixel as usize / w);
        let (mut first, total) = range(x, y);
        while first < total {
            let count = room.min(total - first);
            spans.push(Span { pixel, x, y, first, count });
            (first, room) = (first + count, room - count);
            if room == 0 {
                each(&spans);
                spans.clear();
                room = BATCH as u32;
            }
        }
    }
    if !spans.is_empty() {
        each(&spans);
    }
}

/// Consecutive samples of one pixel, `first` and the `count` from there on.
struct Span {
    /// Place in the tile and in the picture.
    pixel: u32,
    x: usize,
    y: usize,
    first: u32,
    count: u32,
}

/// Path space regularisation (Kaplanyan and Dachsbacher 2013): the share of a
/// lobe's width that later lobes on the path have at least. A lamp seen in a
/// glossy thing by a matte one is a rare bright accident; through a wider lobe
/// it is found by asking the lamp. Shrinks with more samples, so the picture
/// still converges to the exact one.
pub(crate) fn soften(set: &Settings) -> f32 {
    if set.exact {
        0.0
    } else {
        0.4 * (set.spp as f32).powf(-0.25)
    }
}

/// What paths are sent out for.
#[derive(Copy, Clone, PartialEq)]
pub enum Errand {
    /// A picture.
    Picture,
    /// Only what is to be seen in it, not the light that falls there: they end
    /// at the first rough surface. Where leaves are finer than a pixel, or
    /// things out of focus, this is most of what paths disagree about, and it
    /// is found out for a fraction of the work.
    Glance,
    /// To see for which places those of the picture will ask.
    Scout(Store),
    /// The light at such a place.
    Place(Store),
}

/// Who knows light by place.
#[derive(Copy, Clone, PartialEq)]
pub enum Store {
    /// Which lights can be seen, for all that ask them.
    Outlook,
    /// All but what comes straight from lamps, for paths that have been
    /// scattered.
    Bounced,
    /// All of it, for paths from the lens that meet something out of focus.
    Blurred,
    /// That from outside in the haze, for paths on their way there.
    Airlight,
}

struct Tracer<'a> {
    r: &'a Prepared<'a>,
    set: &'a Settings,
    errand: Errand,
    /// What paths from the lens are to show.
    cast: Cast,
    limits: Option<&'a Limits>,
    /// If paths are to say how old the light is that they find: how far those are
    /// followed that have become faint.
    until: Option<f32>,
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
            cast: Cast::Rest,
            limits: None,
            until: None,
            soften: soften(set),
            machine: Machine::default(),
            asked: vec![],
            arrived: vec![vec![]; r.matter.materials.len()],
            finds: Finds::default(),
            shadows: vec![],
        }
    }

    /// Least width of the lobes that a path meets after one of this `width`,
    /// if it was `blur` so far.
    fn softened(&self, blur: Fx8, width: Fx8) -> Fx8 {
        blur + blur.inv() * width * self.soften
    }

    /// Trace the samples in `spans`, one pixel after its neighbour, to
    /// completion.
    fn batch(&mut self, spans: &[Span]) -> Paths {
        let n = spans.iter().map(|s| s.count as usize).sum();
        let mut p = Paths { log: self.log(n), ..Paths::new(n) };
        self.start(&mut p, spans);
        let mut first = self.look(&p);
        if self.cast == Cast::Rush {
            self.leave(&mut p, spans, &mut first);
        }
        self.follow(&mut p, first);
        for i in 0..p.told.len() {
            if p.item[i] != NOWHERE {
                p.told[i] = self.r.rush.told(&self.r.scene.items[p.item[i] as usize], p.pos[i]);
            }
        }
        p
    }

    /// Paths that meet `first` anything but what rushes by are over before they
    /// have begun.
    fn leave(&self, p: &mut Paths, spans: &[Span], first: &mut [Hit]) {
        let pixels = spans.iter().flat_map(|s| std::iter::repeat_n((s.x, s.y), s.count as usize));
        p.told = first.iter().zip(pixels).map(|(h, (x, y))| Told::other(h.t, self.r.rush.away(x, y))).collect();
        first.iter_mut().filter(|h| !self.r.rush.has(h.item)).for_each(|h| *h = GONE);
    }

    /// What paths meet that set out from the lens. Those next to each other
    /// belong to one pixel or to neighbours, and go together.
    fn look(&self, p: &Paths) -> Vec<Hit> {
        let n = p.o.len();
        let eight = |k: usize| {
            let idx: [u32; LANES] = from_fn(|l| (k + l).min(n - 1) as u32);
            let rays = Rays { o: V3x8::load_at(&p.o, &idx), d: V3x8::load_at(&p.d, &idx), tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) };
            self.r.view.look_together(self.cast, &self.r.matter.world, rays.only(Mx8::first(n - k)), Fx8::load_at(&p.s, &idx))
        };
        let mut hits: Vec<Hit> = (0..n).step_by(LANES).flat_map(eight).collect();
        hits.truncate(n);
        hits
    }

    /// Follow paths that have set out to their ends.
    fn trace(&mut self, p: &mut Paths) {
        let first = (0..p.o.len()).map(|i| self.meet(p, i)).collect();
        self.follow(p, first);
    }

    /// The same, if it is known what they meet first.
    fn follow(&mut self, p: &mut Paths, first: Vec<Hit>) {
        let mut live: Vec<u32> = (0..first.len() as u32).filter(|i| first[*i as usize].item != GONE.item).collect();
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
            live.extend(hits.len() as u32..p.o.len() as u32);
            hits.resize(p.o.len(), Hit::MISS);
            live.retain(|&i| std::mem::take(&mut p.goes_on[i as usize]));
            if live.is_empty() {
                break;
            }
            for &i in &live {
                hits[i as usize] = self.meet(p, i as usize);
            }
            if self.cast == Cast::Rush {
                live.retain(|&i| p.item[i as usize] != NOWHERE || self.r.rush.has(hits[i as usize].item));
            }
        }
        p.gather();
    }

    /// The next thing on the way of a path.
    fn meet(&self, p: &Paths, i: usize) -> Hit {
        let ray = Ray { o: p.o[i], d: p.d[i], tmin: 0.0, tmax: f32::INFINITY };
        if p.beside[i] == Beside::Lens {
            self.r.view.look(self.cast, &self.r.matter.world, ray, p.s[i])
        } else {
            self.r.matter.next(ray, p.s[i], &p.inside[i])
        }
    }

    /// Send out the camera rays of `spans`.
    fn start(&self, p: &mut Paths, spans: &[Span]) {
        let set = self.set;
        let cam = &self.r.scene.camera;
        let mut place = Vec::with_capacity(p.o.len());
        for s in spans {
            let seed = seed(set, s.x, s.y);
            let limit = self.limits.map_or(f32::INFINITY, |l| l.of(s.x, s.y));
            for index in s.first..s.first + s.count {
                let i = place.len();
                p.limit[i] = limit;
                (p.pixel[i], p.index[i], p.seed[i]) = (s.pixel, index, seed);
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
pub(crate) const WORTH: f32 = 2.0;

