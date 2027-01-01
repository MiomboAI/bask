//! Points of the picture that are drawn one by one, with what is seen in mirrors
//! and through panes there.

use super::eye::Eye;
use super::grain::Grain;
use super::lamps::{self, Shadows, Which};
use super::meet::{Bunch, Meeting};
use super::pattern::numbers;
use super::places::{Pair, Places, Shown, NARROW, ROUGH, STEP};
use super::smooth::Sites;
use super::MIDDLE;
use crate::bodies::Inside;
use crate::camera::Projection;
use crate::media::offsets;
use crate::prepare::Prepared;
use em_base::{Fx8, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Rays};
use em_scene::Slot;
use em_shade::Outline;
use std::array::from_fn;

/// The gloss of a place holds for points that mirror what is less than so many times the
/// width of its lobe away from what it mirrors.
const TURN: f32 = 3.0;
/// Where to ask if no place next to a point speaks for it: so many places on and down.
const FARTHER: [(isize, isize); 16] = [
    (-3, 0), (3, 0), (0, -3), (0, 3), (-7, -7), (7, -7), (-7, 7), (7, 7),
    (-16, 0), (16, 0), (0, -16), (0, 16), (-24, -24), (24, -24), (-24, 24), (24, 24),
];
/// Surfaces seen at a smaller cosine than this mirror something else at each of their
/// points.
const STEEP: f32 = 0.35;
/// Mirrors and panes that are looked past, one behind the other.
const DEEP: u32 = 8;
/// Behind so many, what is mirrored counts as gloss.
const MIRRORS: u32 = 3;
/// Light that would change a point by less than this share of what falls on
/// things is not followed.
pub const FAINT: f32 = 0.02;
/// What is seen through clear things lies as far off as it is if light has kept its way in
/// them to this cosine. Otherwise they are lenses, and show an image that is close to them.
const STRAIGHT: f32 = 0.9995;
/// Marks a point that is drawn by what a pane before it mirrors.
const OVER: u32 = 1 << 31;

/// Rays on their way, the points that they draw and what they count there.
#[derive(Default)]
pub struct Wave {
    rays: Bunch,
    of: Vec<u32>,
    beta: Vec<V3>,
    /// Do they show lamps that they come upon? If not, those have been told of
    /// already.
    lamps: Vec<bool>,
    /// Have they only gone through things so far?
    through: Vec<bool>,
    /// Do they show the sun? Whatever else lets it be seen has been told of it already.
    sun: Vec<bool>,
}

/// What a ray shows that a surface sends on.
#[derive(Copy, Clone)]
struct Shows {
    lamps: bool,
    sun: bool,
    /// Does it go through the thing?
    through: bool,
    /// `OVER` if it draws what lies over its point.
    over: u32,
}

impl Wave {
    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// The points of rays that do not show lamps.
    pub fn blurred(&self) -> impl Iterator<Item = u32> + '_ {
        self.of.iter().zip(&self.lamps).filter(|(_, lamps)| !**lamps).map(|(i, _)| *i)
    }

    pub fn push(&mut self, of: u32, beta: V3, o: V3, d: V3, lamps: bool) {
        self.add(of, beta, o, d, 0.0, Inside::AIR, Shows { lamps, sun: lamps, through: lamps, over: 0 });
    }

    /// The same for one that has met something already.
    pub fn push_met(&mut self, of: u32, beta: V3, o: V3, d: V3, hit: Hit) {
        self.push(of, beta, o, d, true);
        self.rays.hit.push(hit);
    }

    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, of: u32, beta: V3, o: V3, d: V3, way: f32, inside: Inside, s: Shows) {
        self.rays.push(o, d, way, inside);
        (self.of.push(of | s.over), self.beta.push(beta));
        (self.lamps.push(s.lamps), self.sun.push(s.sun), self.through.push(s.through));
    }

    /// Send lane `l` of a meeting on along `d`, from the side of the surface that this
    /// leads to. It shows no more than what it comes from.
    #[allow(clippy::too_many_arguments)]
    fn on(&mut self, m: &Meeting, from: &Wave, l: usize, d: V3, beta: V3, inside: Inside, s: Shows) {
        if beta.max_comp() < FAINT {
            return;
        }
        let i = m.idx[l] as usize;
        let (p, n) = (m.faces.at.p.lane(l), m.faces.ng.lane(l));
        let off = offsets(V3x8::splat(p)).lane(0);
        let o = p + n * if d.dot(n) < 0.0 { -off } else { off };
        let s = Shows { lamps: s.lamps && from.lamps[i], sun: s.sun && from.sun[i], through: s.through && from.through[i], ..s };
        self.add(from.of[i], beta, o, d, from.rays.way[i] + from.rays.hit[i].t, inside, s);
    }

    fn trace(&mut self, r: &Prepared) {
        let n = self.rays.len();
        for i in (0..n).step_by(LANES) {
            let idx: [u32; LANES] = from_fn(|l| (i + l).min(n - 1) as u32);
            let (o, d) = (V3x8::load_at(&self.rays.o, &idx), V3x8::load_at(&self.rays.d, &idx));
            let eight = Rays { o, d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) }.only(Mx8::first(n - i));
            let hits = r.matter.world.hit_together(eight, Fx8::splat(MIDDLE));
            self.rays.hit.extend(hits.iter().take(n - i));
        }
        // Of windows, and whatever is behind them, blurred looks have been told already.
        for i in (0..n).filter(|i| !self.lamps[*i]) {
            let (d, way, hit) = (self.rays.d[i], self.rays.way[i], &mut self.rays.hit[i]);
            let far = if hit.item == Hit::NONE { f32::INFINITY } else { way + hit.t };
            if r.lights.lead_out(self.rays.o[i] - d * way, d, far) {
                (hit.item, self.beta[i]) = (Hit::NONE, V3::ZERO);
            }
        }
    }

    /// Leave out what drinks and coloured glass swallow on the way: twice where it ends
    /// at something in them, for light has to get there too.
    fn dim(&mut self, r: &Prepared) {
        for ((inside, hit), beta) in self.rays.inside.iter().zip(&self.rays.hit).zip(&mut self.beta).filter(|((i, _), _)| **i != Inside::AIR) {
            if let Some(m) = inside.owner(&r.matter).and_then(|m| m.interior) {
                let ends = hit.item != Hit::NONE && !r.matter.materials[r.matter.material_at(hit) as usize].drives(Slot::Clear);
                let way = hit.t.min(1e6) * if ends { 2.0 } else { 1.0 };
                *beta = *beta * m.absorb.map(|a| (-a * way).exp());
            }
        }
    }
}

pub struct Brush<'a> {
    r: &'a Prepared<'a>,
    eye: &'a Eye<'a>,
    places: &'a Places,
    seen: &'a Projection,
    machine: Machine,
    /// First surfaces of which the colour rests on a single look.
    pub grains: Vec<Grain>,
    /// What points show through clear things: how much of it, and one over how far ahead
    /// it is.
    behind: Vec<(u32, f32, f32)>,
    /// What the first pane before each point mirrors, for those who want to have it apart.
    pub over: Vec<V3>,
    /// Keep what panes mirror apart from the rest, allocating `over` only if any arrives.
    pub keep_over: bool,
}

/// What points have got so far, and what lies over them.
struct Told<'a> {
    all: &'a mut [V3],
    over: &'a mut Vec<V3>,
    keep_over: bool,
}

impl Told<'_> {
    #[inline(always)]
    fn add(&mut self, of: u32, c: V3) {
        let i = (of & !OVER) as usize;
        if of & OVER != 0 && self.keep_over {
            if self.over.is_empty() {
                self.over.resize(self.all.len(), V3::ZERO);
            }
            self.over[i] += c;
        } else {
            self.all[i] += c;
        }
    }
}

/// Which pixel a point is.
type Pixel<'a> = &'a dyn Fn(u32) -> (usize, usize);

impl Brush<'_> {
    pub fn new<'a>(r: &'a Prepared<'a>, eye: &'a Eye<'a>, places: &'a Places, seen: &'a Projection) -> Brush<'a> {
        Brush { r, eye, places, seen, machine: Machine::default(), grains: vec![], behind: vec![], over: vec![], keep_over: false }
    }

    /// Add to `told` what these rays see. They have been past `deep` mirrors and
    /// panes; if none, they have met something already.
    pub fn follow(&mut self, mut wave: Wave, deep: u32, told: &mut [V3], pixel: impl Fn(u32) -> (usize, usize)) {
        let mut over = std::mem::take(&mut self.over);
        let (mut told, pixel) = (Told { all: told, over: &mut over, keep_over: self.keep_over }, |i: u32| pixel(i & !OVER));
        for deep in deep..DEEP {
            if wave.is_empty() {
                break;
            }
            if deep > 0 {
                wave.trace(self.r);
                wave.dim(self.r);
            }
            wave = self.show(&wave, deep, &mut told, &pixel);
        }
        self.over = over;
    }

    /// Does a ray that shows a pixel still go the way there?
    fn is_straight(&self, (x, y): (usize, usize), d: V3) -> bool {
        self.eye.way(x, y).dot(d) > STRAIGHT
    }

    fn show(&mut self, wave: &Wave, deep: u32, told: &mut Told, pixel: Pixel) -> Wave {
        let (r, rays, mut next) = (self.r, &wave.rays, Wave::default());
        let out: Vec<usize> = (0..rays.hit.len()).filter(|i| rays.hit[*i].item == Hit::NONE && wave.beta[*i] != V3::ZERO).collect();
        for eight in out.chunks(LANES) {
            let [p, d] = [&rays.o, &rays.d].map(|of| V3x8::from_lanes(|l| of[eight[l.min(eight.len() - 1)]]));
            let light = r.lights.beyond(p, d, self.eye.sky, deep == 0);
            for (l, &i) in eight.iter().enumerate() {
                let sun = if deep > 0 && wave.sun[i] { lamps::sun_seen(r, rays.d[i]) } else { V3::ZERO };
                told.add(wave.of[i], (light.lane(l) + sun) * wave.beta[i]);
                if deep > 0 && wave.through[i] && self.is_straight(pixel(wave.of[i]), rays.d[i]) {
                    self.behind.push((wave.of[i], wave.beta[i].luma(), 0.0));
                }
            }
        }
        let (mut grains, mut behind) = (std::mem::take(&mut self.grains), std::mem::take(&mut self.behind));
        // What waits for its shadow.
        let mut asks = Shadows::default();
        let mut machine = std::mem::take(&mut self.machine);
        rays.meet(r, &mut machine, self.eye.spread, |m| {
            let beta = V3x8::load_at(&wave.beta, &m.idx);
            let (solid, clear) = (m.solid(), m.clear());
            for l in (m.lanes & !solid).each() {
                let i = m.idx[l] as usize;
                let inside = if m.over.real.has(l) { rays.inside[i] } else { m.over.far[l] };
                next.on(m, wave, l, rays.d[i], beta.lane(l), inside, Shows { lamps: true, sun: true, through: true, over: 0 });
            }
            let mut tell = |lanes: Mx8, light: V3x8| {
                let light = light * beta;
                lanes.each().for_each(|l| told.add(wave.of[m.idx[l] as usize], light.lane(l)));
            };
            if let Some(glow) = m.glow() {
                tell(solid, glow);
            }
            if m.faces.item.iter().any(|i| r.scene.items[*i as usize].light.is_some()) {
                let light = V3x8::from_lanes(|l| {
                    let i = m.idx[l] as usize;
                    if wave.lamps[i] { lamps::seen(r, m.faces.item[l], rays.o[i], rays.d[i], rays.hit[i].t, deep == 0) } else { V3::ZERO }
                });
                tell(solid, light);
            }
            if clear.any() {
                past(m, wave, clear, beta, &mut next, pixel, if deep == 0 { OVER } else { 0 });
            }
            let shown = solid & !clear;
            if !shown.any() {
                return;
            }
            if deep > 0 {
                let (near, bright) = (self.eye.near(m.faces.at.p).to_array(), beta.luma().to_array());
                for l in shown.each() {
                    let (i, of) = (m.idx[l] as usize, wave.of[m.idx[l] as usize]);
                    if wave.through[i] && self.is_straight(pixel(of), rays.d[i]) {
                        behind.push((of, bright[l], near[l]));
                    }
                }
            }
            let (body, gloss) = m.bsdf.albedo();
            let around = self.corners(m, |l| pixel(wave.of[m.idx[l] as usize]), deep);
            let outline = m.bsdf.outline();
            let (mut light, mut share, mut known, mirrored) = self.light(m, &around, &outline);
            if (shown & !known).any() {
                self.farther(m, &around, shown & !known, &mut light, &mut share, &mut known);
            }
            // What is mirrored is looked up, unless places know how it looks when it
            // is blurred.
            let clearly = outline.width.lt(Fx8::splat(ROUGH));
            let told_of = mirrored & !clearly;
            let looks = shown & !told_of & outline.width.lt(Fx8::splat(NARROW)) & (beta * gloss).max_comp().gt(Fx8::splat(FAINT)) & Mx8::splat(deep < MIRRORS);
            // A look shows only what is clear of it. The rest shows what is all around.
            let soft = m.skirt.as_ref().map_or(Fx8::zero(), |(_, share)| clearly.select(Fx8::zero(), *share));
            for l in looks.each() {
                let i = m.idx[l] as usize;
                next.on(m, wave, l, outline.mirrors.lane(l), (beta * gloss * soft.inv()).lane(l), rays.inside[i], Shows { lamps: clearly.has(l), sun: false, through: false, over: 0 });
            }
            if deep == 0 {
                let steep = m.faces.n.dot(outline.mirrors).lt(Fx8::splat(STEEP));
                let mirror = clearly & !steep & gloss.max_comp().gt(body.max_comp());
                let albedo = body + gloss;
                grains.extend((shown & !mirror & (!known | looks & (steep | !clearly))).each().map(|l| Grain {
                    of: wave.of[m.idx[l] as usize],
                    item: m.faces.item[l],
                    p: m.faces.at.p.lane(l),
                    n: m.faces.n.lane(l),
                    albedo: albedo.lane(l),
                }));
            }
            let own = looks & known & !clearly;
            if (own & soft.gt(Fx8::zero())).any() {
                tell(own, gloss * soft * self.nearby(m, &around));
            }
            if own.any() && self.places.lamps.any(Which::Both) {
                let bare = Pair { body: V3x8::zero(), gloss };
                let s = self.places.lamps.shine(r, m, &bare, Which::Both, None);
                tell(own, gloss * s.all.gloss - s.sent);
                asks.ask(m, own, &self.places.lamps.near_each(r, &s.lamp, m.faces.at.p, outline.mirrors), [s.sent * beta, V3x8::zero()]);
            }
            let albedo = Pair { body, gloss: V3x8::select(looks & clearly, V3x8::zero(), gloss) };
            tell(shown & known, albedo.body * light.body + V3x8::select(own, V3x8::zero(), albedo.gloss) * light.gloss);
            // The sun: where all places around agree, there is no need to ask.
            if r.lights.sun().is_some() {
                let look = lamps::at_sun(r, m, (Fx8::zero(), Fx8::zero()));
                let s = lamps::shone(m, &look, &Pair { body, gloss });
                let s = body * s.body + gloss * s.gloss;
                let sure = known & (share.lt(Fx8::splat(0.001)) | share.gt(Fx8::splat(0.999)));
                tell(shown & sure, s * share);
                asks.ask(m, shown & !sure, &look, [s * beta, V3x8::zero()]);
            }
            // Where no place knows of any light it is asked for right here.
            let alone = shown & !known;
            if alone.any() {
                let u = numbers(|l| pixel(wave.of[m.idx[l] as usize]), 3);
                let mut around = self.nearby(m, &around);
                if let Some(sky) = &self.places.sky {
                    // What is seen through a window has the light that there is outside.
                    let outside = Mx8::from_bits(alone.each().fold(0, |all, l| {
                        let i = m.idx[l] as usize;
                        let (d, way) = (rays.d[i], rays.way[i]);
                        all | (r.lights.lead_out(rays.o[i] - d * way, d, way + rays.hit[i].t) as u32) << l
                    }));
                    around = V3x8::select(outside, sky.at(m.faces.n), around);
                }
                tell(alone, (albedo.body + albedo.gloss) * around);
                if self.places.lamps.any(Which::Both) {
                    // The strongest lamp throws a shadow.
                    let s = self.places.lamps.shine(r, m, &albedo, Which::Both, None);
                    tell(alone, albedo.body * s.all.body + albedo.gloss * s.all.gloss - s.sent);
                    asks.ask(m, alone, &self.places.lamps.at_each(r, &s.lamp, m.faces.at.p, (u[1], u[2])), [s.sent * beta, V3x8::zero()]);
                }
                if self.places.lamps.many {
                    let look = lamps::at_any(r, m, u);
                    let s = lamps::shone(m, &look, &albedo);
                    asks.ask(m, alone, &look, [(albedo.body * s.body + albedo.gloss * s.gloss) * beta, V3x8::zero()]);
                }
            }
        });
        asks.resolve(r, &mut machine, |i, light, left| told.add(wave.of[i as usize], light[0] * left));
        (self.machine, self.grains, self.behind) = (machine, grains, behind);
        next
    }

    /// For points that show mostly what is behind clear things: one over how far ahead that
    /// is.
    pub fn farthest(&mut self) -> Vec<(u32, f32)> {
        let mut all = std::mem::take(&mut self.behind);
        all.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        all.dedup_by_key(|b| b.0);
        all.into_iter().map(|(of, _, near)| (of, near)).collect()
    }

    /// The places around where surfaces are seen.
    fn corners(&self, m: &Meeting, pixel: impl Fn(usize) -> (usize, usize), deep: u32) -> Corners {
        let (p, g) = (m.faces.at.p, self.places.g);
        let (seen, x, y) = if deep == 0 {
            let at: [(usize, usize); LANES] = from_fn(pixel);
            (Mx8::splat(true), Fx8::from_array(at.map(|a| a.0 as f32)), Fx8::from_array(at.map(|a| a.1 as f32)))
        } else {
            let (seen, x, y) = self.seen.eight(p);
            (seen, x - 0.5, y - 0.5)
        };
        let step = 1.0 / STEP as f32;
        let (gx, gy) = (x * step, y * step);
        let within = |v: Fx8, n: usize| v.ge(Fx8::splat(-1.0)) & v.lt(Fx8::splat(n as f32));
        let seen = seen & within(gx, g.w) & within(gy, g.h) & m.lanes;
        let inner = |v: Fx8, n: usize| seen.select(v.clamp(0.0, (n - 1) as f32), Fx8::zero());
        let (gx, gy) = (inner(gx, g.w), inner(gy, g.h));
        let (x0, y0) = (gx.floor(), gy.floor());
        let (fx, fy) = (gx - x0, gy - y0);
        let (xs, ys) = (x0.to_array(), y0.to_array());
        let counts = [fx.inv() * fy.inv(), fx * fy.inv(), fx.inv() * fy, fx * fy];
        Corners { seen, each: from_fn(|k| (from_fn(|l| ((xs[l] as usize + k % 2).min(g.w - 1), (ys[l] as usize + k / 2).min(g.h - 1))), counts[k])) }
    }

    /// Light at surfaces, from the places `around`, with what is blurred in their gloss
    /// if that is known; the share of the sun; the lanes that have found any, and those in
    /// which it holds for their gloss too.
    fn light(&self, m: &Meeting, around: &Corners, outline: &Outline) -> (Pair, Fx8, Mx8, Mx8) {
        let own = Sites::new(m.faces.at.p, Fx8::from_array(m.faces.item.map(|i| i as f32)), m.faces.n, Fx8::zero(), Mx8::splat(true));
        let (mut sum, mut share, mut count) = ([Fx8::zero(); 6], Fx8::zero(), Fx8::zero());
        // Highlights lie where places mirror about the same as here.
        let eye = V3x8::splat(self.eye.at);
        let least = Fx8::one() - outline.width.sq() * (0.5 * TURN * TURN);
        let mut turned = Mx8::splat(false);
        for (at, weight) in around.each {
            if !around.seen.any() {
                break;
            }
            let site = Sites::of(self.places.sites.each(&at));
            let alike = around.seen & own.alike(&site);
            if !alike.any() {
                continue;
            }
            turned |= alike & (eye - site.p).norm().reflect(site.n).dot(outline.mirrors).lt(least);
            let w = alike.select(weight + 1e-3, Fx8::zero());
            count += w;
            for (s, v) in sum.iter_mut().zip(self.places.light.each(&at)) {
                *s = v.mul_add(w, *s);
            }
            if let Some(m) = &self.places.mirrored {
                let blurred = site.width().ge(Fx8::splat(ROUGH));
                for (s, v) in sum[3..].iter_mut().zip(m.each(&at)) {
                    *s += blurred.select(v * w, Fx8::zero());
                }
            }
            share += Shown::of(self.places.shown.each(&at)).share * w;
        }
        let (per, some) = (count.max(Fx8::splat(1e-9)).recip(), count.gt(Fx8::zero()));
        let mirrored = if self.places.mirrored.is_some() { some & !turned } else { Mx8::splat(false) };
        (Pair::of(sum.map(|s| s * per)), share * per, some, mirrored)
    }

    /// Where no place next to them speaks for surfaces others may that lie farther off in
    /// all directions: behind a pane, say, of which they show what is beside it.
    fn farther(&self, m: &Meeting, around: &Corners, wanted: Mx8, light: &mut Pair, share: &mut Fx8, known: &mut Mx8) {
        let wanted = wanted & around.seen;
        if !wanted.any() {
            return;
        }
        let (p, g) = (m.faces.at.p, self.places.g);
        let own = Sites::new(p, Fx8::from_array(m.faces.item.map(|i| i as f32)), m.faces.n, Fx8::zero(), Mx8::splat(true));
        let (mut sum, mut lit, mut count) = ([Fx8::zero(); 6], Fx8::zero(), Fx8::zero());
        for (dx, dy) in FARTHER {
            let there = |v: usize, by: isize, n: usize| (v as isize + by).clamp(0, n as isize - 1) as usize;
            let at = around.each[0].0.map(|(x, y)| (there(x, dx, g.w), there(y, dy, g.h)));
            let site = Sites::of(self.places.sites.each(&at));
            let alike = wanted & own.alike(&site);
            if !alike.any() {
                continue;
            }
            let w = alike.select((site.p - p).len2().max(Fx8::splat(1e-6)).recip(), Fx8::zero());
            count += w;
            for (s, v) in sum.iter_mut().zip(self.places.light.each(&at)) {
                *s = v.mul_add(w, *s);
            }
            lit += Shown::of(self.places.shown.each(&at)).share * w;
        }
        let (per, some) = (count.max(Fx8::splat(1e-20)).recip(), count.gt(Fx8::zero()));
        let found = Pair::of(sum.map(|s| s * per));
        light.body = V3x8::select(some, found.body, light.body);
        light.gloss = V3x8::select(some, found.gloss, light.gloss);
        *share = some.select(lit * per, *share);
        *known |= some;
    }

    /// Light from all around at surfaces that no place speaks for. It is about the same
    /// as at whatever is near, and if nothing is, as anywhere.
    fn nearby(&self, m: &Meeting, around: &Corners) -> V3x8 {
        let p = m.faces.at.p;
        let far2 = (p - V3x8::splat(self.eye.at)).len2();
        let mut count = (far2 * 0.04).recip();
        let mut sum = self.places.usual.at(m.faces.n) * count;
        for (at, _) in around.each {
            let site = Sites::of(self.places.sites.each(&at));
            let w = (around.seen & site.some()).select(((site.p - p).len2() + far2 * 1e-4).recip(), Fx8::zero());
            let [r, g, b] = self.places.around.each(&at);
            sum += V3x8::new(r, g, b) * w;
            count += w;
        }
        sum / count
    }
}

/// The four places around points of the picture, and what each counts; `seen` are those
/// that lie in it.
struct Corners {
    seen: Mx8,
    each: [([(usize, usize); LANES], Fx8); 4],
}

/// Off a smooth interface and across it. Points that get what is mirrored are marked as
/// `over`.
fn past(m: &Meeting, wave: &Wave, lanes: Mx8, beta: V3x8, next: &mut Wave, pixel: Pixel, over: u32) {
    let here = |l: usize| wave.rays.inside[m.idx[l] as usize];
    let (both, ways) = m.bsdf.both_ways();
    for l in (lanes & both).each() {
        for w in ways.iter().filter(|w| w.valid.has(l)) {
            let inside = if w.crossed.has(l) { m.over.far[l] } else { here(l) };
            let crossed = w.crossed.has(l);
            next.on(m, wave, l, w.wi.lane(l), (beta * w.weight).lane(l), inside, Shows { lamps: true, sun: true, through: crossed, over: if crossed { 0 } else { over } });
        }
    }
    let rest = lanes & !both;
    if rest.any() {
        let [u, v, w] = numbers(|l| pixel(wave.of[m.idx[l] as usize]), 4);
        let s = m.bsdf.sample(u, v, w);
        for l in (rest & s.valid).each() {
            let inside = if s.crossed.has(l) { m.over.far[l] } else { here(l) };
            let crossed = s.crossed.has(l);
            next.on(m, wave, l, s.wi.lane(l), (beta * s.weight).lane(l), inside, Shows { lamps: true, sun: true, through: crossed, over: if crossed { 0 } else { over } });
        }
    }
}
