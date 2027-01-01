//! Places, each of which stands for a few pixels: what is seen there, and the
//! light that it gets.

use super::around;
use super::brush::{Brush, Wave, FAINT};
use super::eye::Eye;
use super::lamps::{self, Lamps, Shadows, Which};
use super::meet::{Bunch, Meeting, METAL};
use super::pattern::{numbers, SIDE};
use super::sides::Sides;
use super::smooth::{even_out, smooth, Sites, Tiles, BEYOND, ONCE, TILE, TWICE};
use super::table::{Grid, Lines, Table};
use super::windows::Window;
use super::MIDDLE;
use crate::bodies::Inside;
use crate::camera::Projection;
use crate::frame::Settings;
use crate::media::offsets;
use crate::path::surface::shines;
use crate::prepare::Prepared;
use em_base::{par, Fx8, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Near};
use em_shade::microfacet;
use std::array::from_fn;

/// Pixels from one place to the next.
pub const STEP: usize = 4;
/// Gloss with narrower lobes than this shows lamps and things as if it were a
/// mirror.
pub const ROUGH: f32 = 0.015;
/// Gloss with narrower lobes than this shows things, if blurred. Wider ones only
/// show how bright it is there.
pub const NARROW: f32 = 0.3;
/// From here on what it shows is blurred farther.
const WIDE: f32 = 0.05;
/// Metal is looked into so many times.
const LOOKS: u32 = 4;
/// Neighbours whose looks differ by more than this share do not speak for the
/// pixels between them.
const ALIKE: f32 = 0.1;

/// What is known of the colour of a place.
pub const KNOWN: f32 = 0.0;
/// It is known, but does not hold for the pixels around it.
pub const ALONE: f32 = 1.0;
/// It takes looks through or past what is there.
pub const OPEN: f32 = 2.0;

pub struct Places {
    pub g: Grid,
    pub lamps: Lamps,
    /// What is seen, as `Sites` has it.
    pub sites: Table<8>,
    /// Albedo and light, as `Pair` has them.
    pub stuff: Table<6>,
    pub light: Table<6>,
    /// See `Shown`.
    pub shown: Table<12>,
    /// Light from all around at each of them, and what counts for that at surfaces that
    /// are not in the picture; and outside, if there are windows.
    pub around: Table<3>,
    pub usual: Sides,
    pub sky: Option<Sides>,
    /// Places that are `OPEN`, and what is there.
    open: Vec<Vec<(u32, Hit)>>,
    /// Looks into the gloss of places, for each part of the picture.
    into: Vec<Wave>,
    /// Tiles in which nothing but one thing is near.
    pub simple: Tiles,
    /// What is seen in the gloss of places, once that has been looked up.
    pub mirrored: Option<Table<3>>,
}

/// Two colours for each of eight places: albedo, or light as body and gloss
/// would send it on if each sent on all that it gets.
#[derive(Copy, Clone)]
pub struct Pair {
    pub body: V3x8,
    pub gloss: V3x8,
}

/// Light that places send out without lamps, what is known of their colour
/// (`KNOWN`, `ALONE`, `OPEN`), what they send on of the light of the sun if
/// nothing is in its way, the share that gets there, what of it all is the body's
/// and no highlight, and whether (1, else 0) that highlight is the sun's own image.
#[derive(Copy, Clone)]
pub struct Shown {
    pub own: V3x8,
    pub known: Fx8,
    pub sun: V3x8,
    pub share: Fx8,
    pub matte: V3x8,
    pub shines: Fx8,
}

impl Pair {
    #[inline(always)]
    pub fn of([a, b, c, d, e, f]: [Fx8; 6]) -> Pair {
        Pair { body: V3x8::new(a, b, c), gloss: V3x8::new(d, e, f) }
    }

    pub fn columns(&self) -> [Fx8; 6] {
        [self.body.x, self.body.y, self.body.z, self.gloss.x, self.gloss.y, self.gloss.z]
    }
}

impl Shown {
    #[inline(always)]
    pub fn of([r, g, b, known, x, y, z, share, u, v, w, shines]: [Fx8; 12]) -> Shown {
        Shown { own: V3x8::new(r, g, b), known, sun: V3x8::new(x, y, z), share, matte: V3x8::new(u, v, w), shines }
    }

    fn columns(&self) -> [Fx8; 12] {
        let (own, sun, matte) = (self.own, self.sun, self.matte);
        [own.x, own.y, own.z, self.known, sun.x, sun.y, sun.z, self.share, matte.x, matte.y, matte.z, self.shines]
    }
}

/// Marks a place that shows what is beyond something clear: it speaks for the pixels
/// between it and others only if these show about the same.
pub const THROUGH: f32 = 0.5;

/// The colours of places, what is known of them, and by how much one over how far ahead
/// that is changes if they show what is behind clear things; and the tiles in which they
/// hold for all that is between them.
pub struct Colours {
    pub of: Table<5>,
    pub plain: Tiles,
}

impl Places {
    pub fn new(r: &Prepared, set: &Settings, eye: &Eye, seen: &Projection) -> Places {
        let g = Grid::new(set.w.div_ceil(STEP), set.h.div_ceil(STEP), around::REACH);
        let mut sky = (!r.lights.openings().is_empty()).then(|| Sides::of_sky(r));
        let mut panes = vec![];
        if let Some(sky) = &mut sky {
            let (all, left) = Window::all(r, sky);
            (panes, *sky) = (all, Sides(sky.0.map(|c| c * left)));
        }
        let lamps = Lamps::new(r, panes);
        let beyond = [0.0, 0.0, 0.0, BEYOND, 0.0, 0.0, 0.0, 0.0];
        let (mut sites, mut stuff, mut light) = (Table::new(g, beyond), Table::new(g, [0.0; 6]), Table::new(g, [0.0; 6]));
        let (mut shown, mut way) = (Table::new(g, [0.0; 12]), Table::new(g, [0.0; 6]));
        let if_any = |any: bool| if any { Table::new(g, [0.0; 6]) } else { Table::empty(g) };
        let mut one = if_any(lamps.many);
        let mut windows = [(); 2].map(|_| if_any(lamps.any(Which::Windows)));
        // Each part of the picture fills its own lines of all of them.
        let parts = sites.parts(TILE).into_iter().zip(stuff.parts(TILE)).zip(light.parts(TILE)).zip(shown.parts(TILE)).zip(way.parts(TILE));
        let ones = one.parts(TILE).into_iter().map(Some).chain(std::iter::repeat_with(|| None));
        let [more, behind] = &mut windows;
        let windowed = more.parts(TILE).into_iter().zip(behind.parts(TILE)).map(|(light, way)| Some(Lit { light, way })).chain(std::iter::repeat_with(|| None));
        let parts: Vec<_> = parts.zip(ones).zip(windowed).collect();
        let found = if g.w * g.h < 2048 || par::threads() <= 1 {
            parts.into_iter().enumerate().map(|(k, ((((((sites, stuff), light), shown), way), one), windows))| {
                Part { r, eye, lamps: &lamps, g, top: k * TILE, sites, stuff, shown, lit: Lit { light, way }, windows, one }.look()
            }).collect()
        } else {
            par::map_into(parts, |k, ((((((sites, stuff), light), shown), way), one), windows)| {
                Part { r, eye, lamps: &lamps, g, top: k * TILE, sites, stuff, shown, lit: Lit { light, way }, windows, one }.look()
            })
        };
        let (mut open, mut into, mut simple, mut dim) = (vec![], vec![], vec![], [vec![], vec![]]);
        for f in found {
            (open.push(f.open), into.push(f.into), simple.extend(f.simple));
            dim.iter_mut().zip(f.dim).for_each(|(all, dim)| all.extend(dim));
        }
        let [dim, by_windows] = dim.map(|dim| Tiles::new(&g, dim).grown());
        if lamps.any(Which::Lamps) {
            let_through(&sites, &way, &ONCE, 0.125, &dim, &mut light);
        }
        if lamps.any(Which::Windows) {
            // They are large, and behind their bars and curtains hardly two looks find the
            // same.
            let [mut more, behind] = windows;
            let_through(&sites, &behind, &TWICE, 0.25, &by_windows, &mut more);
            add(&more, &mut light);
        }
        if lamps.many {
            add(&smooth(&sites, &one, &TWICE, 1, None), &mut light);
        }
        drop((way, one));
        let around = Table::empty(g);
        let mut all = Places { g, lamps, sites, stuff, light, shown, around, usual: Sides::same(V3::ZERO), sky, open, into, simple: Tiles::new(&g, simple), mirrored: None };
        around::add(r, set, eye, seen, &mut all);
        all
    }

    /// What places send, but for what they have from all around, and the share that they
    /// send on of that.
    pub fn sent(&self, at: &[(usize, usize); LANES]) -> (V3x8, V3x8) {
        /// Nothing sends on more of its light than this.
        const MOST: f32 = 0.95;
        let (stuff, light, s) = (Pair::of(self.stuff.each(at)), Pair::of(self.light.each(at)), Shown::of(self.shown.each(at)));
        let sent = s.own + stuff.body * light.body + stuff.gloss * light.gloss + s.sun * s.share;
        (sent, (stuff.body + stuff.gloss).min(V3x8::gray(Fx8::splat(MOST))))
    }

    /// How many show something beyond a clear thing.
    pub fn clear(&self) -> usize {
        self.open.iter().map(Vec::len).sum()
    }

    /// The colours of all places.
    pub fn colours(&mut self, r: &Prepared, eye: &Eye, seen: &Projection) -> Colours {
        let g = self.g;
        self.mirrored = Some(self.look_into(r, eye, seen));
        let mut of = Table::new(g, [0.0; 5]);
        let colour = |k: usize, mut out: Lines<5>| {
            let mut plain = vec![];
            for x in (0..g.w).step_by(TILE) {
                let simple = self.simple.at(x, k * TILE) && x + TILE < g.w && k * TILE + TILE < g.h;
                let each = (0..out.len()).map(|j| self.compose(x, k * TILE + j, &mut out, j));
                plain.push(each.fold(true, |a, b| a & b) && simple);
            }
            let open = &self.open[k];
            if !open.is_empty() {
                let mut wave = Wave::default();
                for (i, (at, hit)) in (0..).zip(open) {
                    let (x, y) = (*at as usize % g.w, *at as usize / g.w);
                    wave.push_met(i, V3::ONE, eye.at, eye.way(x * STEP, y * STEP), *hit);
                }
                let mut told = vec![V3::ZERO; open.len()];
                let pixel = |i: u32| (open[i as usize].0 as usize % g.w * STEP, open[i as usize].0 as usize / g.w * STEP);
                let mut brush = Brush::new(r, eye, self, seen);
                brush.follow(wave, 0, &mut told, pixel);
                let mut farther = vec![0.0; open.len()];
                for (i, near) in brush.farthest() {
                    let (x, y) = pixel(i);
                    let own = Sites::of(self.sites.along((x / STEP) as isize, y / STEP)).p;
                    farther[i as usize] = near - eye.near(own).lane(0);
                }
                for (((at, _), c), farther) in open.iter().zip(told).zip(farther) {
                    let (x, y) = (*at as usize % g.w, *at as usize / g.w);
                    out.put_one((x, y - k * TILE), [c.x, c.y, c.z, THROUGH, farther]);
                }
            }
            plain
        };
        let parts = of.parts(TILE);
        let plain = if g.w * g.h < 2048 || par::threads() <= 1 {
            parts.into_iter().enumerate().map(|(k, out)| colour(k, out)).collect()
        } else {
            par::map_into(parts, colour)
        };
        Colours { of, plain: Tiles::new(&g, plain.concat()) }
    }

    /// Put together what eight places send out. Does it hold for all pixels up to
    /// the next ones?
    #[inline(always)]
    fn compose(&self, x: usize, y: usize, out: &mut Lines<5>, j: usize) -> bool {
        let at = x as isize;
        let site = Sites::of(self.sites.along(at, y));
        let (all, got, s) = (Pair::of(self.stuff.along(at, y)), Pair::of(self.light.along(at, y)), Shown::of(self.shown.along(at, y)));
        let [a, b, c] = self.mirrored.as_ref().map_or([Fx8::zero(); 3], |m| m.along(at, y));
        let sent = s.own + all.body * got.body + all.gloss * (got.gloss + V3x8::new(a, b, c)) + s.sun * s.share;
        let (mut known, mut plain) = (s.known, true);
        for (i, y) in [(1, y), (0, y + 1), (1, y + 1)].into_iter().filter(|(_, y)| *y < self.g.h) {
            let (other, there) = (Pair::of(self.stuff.along(at + i, y)), Shown::of(self.shown.along(at + i, y)));
            let same = |a: V3x8, b: V3x8| (a - b).abs().max_comp().le((a + b).max_comp() * (0.5 * ALIKE));
            let same = there.share.eq(s.share) & same(other.body, all.body) & same(other.gloss, all.gloss) & there.known.eq(s.known);
            let alike = site.alike(&Sites::of(self.sites.along(at + i, y)));
            known = (alike & !same).select(known.max(Fx8::splat(ALONE)), known);
            plain &= alike.all();
        }
        out.put_along(x, j, [sent.x, sent.y, sent.z, known, Fx8::zero()]);
        plain && known.lt(Fx8::splat(ALONE)).all()
    }

    /// What is seen in the gloss of places, for all that show things.
    fn look_into(&mut self, r: &Prepared, eye: &Eye, seen: &Projection) -> Table<3> {
        let g = self.g;
        let mut out = Table::new(g, [0.0; 3]);
        let into = std::mem::take(&mut self.into);
        if into.iter().all(Wave::is_empty) {
            return out;
        }
        let work: Vec<_> = out.parts(TILE).into_iter().zip(into).collect();
        let all = &*self;
        let trace = |k: usize, (mut out, wave): (Lines<3>, Wave)| {
            let mut rough = vec![false; g.w.div_ceil(TILE)];
            if !wave.is_empty() {
                wave.blurred().for_each(|i| rough[i as usize % g.w / TILE] = true);
                let mut told = vec![V3::ZERO; out.len() * g.w];
                let pixel = |i: u32| (i as usize % g.w * STEP, (k * TILE + i as usize / g.w) * STEP);
                Brush::new(r, eye, all, seen).follow(wave, 1, &mut told, pixel);
                for (i, c) in told.into_iter().enumerate().filter(|(_, c)| *c != V3::ZERO) {
                    out.put_one((i % g.w, i / g.w), c.to_array());
                }
            }
            rough
        };
        let rough = if g.w * g.h < 2048 || par::threads() <= 1 {
            work.into_iter().enumerate().map(|(k, w)| trace(k, w)).collect()
        } else {
            par::map_into(work, trace)
        };
        // What wide lobes show has been looked at in one direction each.
        let rough = Tiles::new(&g, rough.concat());
        if rough.any() {
            let soft = smooth(&self.sites, &out, &ONCE, 1, Some(&rough));
            // The wider a lobe is the fewer looks have found what is bright in it.
            let softer = smooth(&self.sites, &soft, &ONCE, SIDE, Some(&rough));
            let mix = |k: usize, mut out: Lines<3>| {
                for (j, x) in (0..out.len()).flat_map(|j| (0..g.w).step_by(LANES).map(move |x| (j, x))).filter(|(_, x)| rough.at(*x, k * TILE)) {
                    let y = k * TILE + j;
                    let width = Sites::of(self.sites.along(x as isize, y)).width();
                    let (own, soft, softer) = (out.along(x, j), soft.along(x as isize, y), softer.along(x as isize, y));
                    let [some, all] = [ROUGH, WIDE].map(|w| width.ge(Fx8::splat(w)));
                    out.put_along(x, j, from_fn(|c| all.select(softer[c], some.select(soft[c], own[c]))));
                }
            };
            let parts = out.parts(TILE);
            if g.w * g.h < 16_384 || par::threads() <= 1 {
                parts.into_iter().enumerate().for_each(|(k, out)| mix(k, out));
            } else {
                par::map_into(parts, mix);
            }
        }
        out
    }
}

/// Directions in the gloss of surfaces that are seen from `wo` and reflect that to
/// `mirrors`; there too where they would lead into them.
fn within(wo: V3x8, mirrors: V3x8, width: Fx8, u: Fx8, v: Fx8) -> V3x8 {
    let n = (wo + mirrors).norm();
    let (t, b) = n.basis();
    let local = V3x8::new(wo.dot(t), wo.dot(b), wo.dot(n).max(Fx8::splat(1e-3)));
    let h = microfacet::sample(local, width, width, u, v);
    let d = h * (local.dot(h) * 2.0) - local;
    V3x8::select(d.z.gt(Fx8::splat(1e-3)), (t * d.x + b * d.y + n * d.z).norm(), mirrors)
}

/// Dim the light of lamps by what is in its `way`. That has been looked for once
/// from every place, so it is the mean around it that counts: by `counts`, and then
/// once more over a wider field where shares differ by less than `alike`.
fn let_through(sites: &Table<8>, way: &Table<6>, counts: &[f32], alike: f32, dim: &Tiles, light: &mut Table<6>) {
    let through = even_out(sites, &smooth(sites, way, counts, 1, Some(dim)), counts, alike, dim);
    for_all(light, |light, x, j, y| {
        if dim.at(x, y) {
            let [a, b, c, all_a, all_b, all_c] = through.along(x as isize, y);
            let share = |part: Fx8, all: Fx8| all.gt(Fx8::splat(1e-6)).select(part / all, Fx8::one());
            let by = V3x8::new(share(a, all_a), share(b, all_b), share(c, all_c));
            let own = Pair::of(light.along(x, j));
            light.put_along(x, j, Pair { body: own.body * by, gloss: own.gloss * by }.columns());
        }
    });
}

/// Add the light `more` to that of all places.
fn add(more: &Table<6>, light: &mut Table<6>) {
    for_all(light, |light, x, j, y| {
        let (own, more) = (light.along(x, j), more.along(x as isize, y));
        light.put_along(x, j, from_fn(|k| own[k] + more[k]));
    });
}

/// Do something with all of a table, eight places by eight, by parts of it: with
/// those at `x` in line `j` of the part, which is line `y` of the table.
pub fn for_all<const N: usize>(table: &mut Table<N>, each: impl Fn(&mut Lines<N>, usize, usize, usize) + Sync) {
    let (w, n) = (table.g.w, table.g.w * table.g.h);
    let run = |k: usize, mut part: Lines<N>| {
        for (j, x) in (0..part.len()).flat_map(|j| (0..w).step_by(LANES).map(move |x| (j, x))) {
            each(&mut part, x, j, k * TILE + j);
        }
    };
    let parts = table.parts(TILE);
    if n < 32_768 || par::threads() <= 1 {
        parts.into_iter().enumerate().for_each(|(k, part)| run(k, part));
    } else {
        par::map_into(parts, run);
    }
}

/// Some lines of places that are filled together; `top` is the first.
struct Part<'a> {
    r: &'a Prepared<'a>,
    eye: &'a Eye<'a>,
    lamps: &'a Lamps,
    g: Grid,
    top: usize,
    sites: Lines<'a, 8>,
    stuff: Lines<'a, 6>,
    shown: Lines<'a, 12>,
    /// Of lamps, and of windows if there are any.
    lit: Lit<'a>,
    windows: Option<Lit<'a>>,
    /// What gets to body and gloss from one of many lamps.
    one: Option<Lines<'a, 6>>,
}

/// Light as it would be with nothing in its way; and of a look at one of those that send
/// it what gets there, and all that has set out.
struct Lit<'a> {
    light: Lines<'a, 6>,
    way: Lines<'a, 6>,
}

impl Lit<'_> {
    /// Ask one of `lamps` at surfaces that are to be filled in at `place`, by three
    /// numbers: which, and where on it.
    fn ask(&mut self, r: &Prepared, lamps: (&Lamps, Which), m: &Meeting, albedo: &Pair, [pick, x, y]: [Fx8; 3], there: Mx8, place: impl Fn(usize) -> (usize, usize), ways: &mut Shadows) {
        let s = lamps.0.shine(r, m, albedo, lamps.1, Some(pick));
        self.light.put(&place, s.all.columns(), there);
        let zero = Fx8::zero();
        self.way.put(&place, [zero, zero, zero, s.sent.x, s.sent.y, s.sent.z], there);
        ways.ask(m, there, &lamps.0.at_each(r, &s.lamp, m.faces.at.p, (x, y)), [s.sent, V3x8::zero()]);
    }

    /// Is something in the way at any of eight places?
    fn is_dim(&self, x: usize, j: usize) -> bool {
        let [a, b, c, all_a, all_b, all_c] = self.way.along(x, j);
        (a + b + c).lt((all_a + all_b + all_c) * 0.999).any()
    }
}

/// What is told of tiles besides.
struct Found {
    open: Vec<(u32, Hit)>,
    into: Wave,
    simple: Vec<bool>,
    /// Something is in the way of a lamp there, or of a window.
    dim: [Vec<bool>; 2],
}

/// Rays that have met something, and the place that each of them belongs to.
#[derive(Default)]
struct Seen {
    rays: Bunch,
    of: Vec<(u16, u16)>,
}

impl Part<'_> {
    /// See what is there and ask lamps and sun for light.
    fn look(mut self) -> Found {
        let (g, high) = (self.g, self.sites.len());
        let mut found = Found { open: vec![], into: Wave::default(), simple: vec![], dim: [(); 2].map(|_| vec![false; g.w.div_ceil(TILE)]) };
        let (mut machine, mut seen) = (Machine::default(), Seen::default());
        for x in (0..g.w).step_by(TILE) {
            found.simple.push(self.fan(x, &mut seen) != Near::Several);
        }
        self.see(&seen, &mut machine, &mut found);
        for (lit, dim) in [Some(&self.lit), self.windows.as_ref()].into_iter().zip(&mut found.dim).filter_map(|(lit, dim)| Some((lit?, dim))) {
            for (j, x) in (0..high).flat_map(|j| (0..g.w).step_by(LANES).map(move |x| (j, x))) {
                dim[x / TILE] |= lit.is_dim(x, j);
            }
        }
        found
    }

    /// What do places of the tile at `x` show? Those that show the sky are filled
    /// in, the others go to `seen`. Tells what is near all of the tile.
    fn fan(&mut self, x: usize, seen: &mut Seen) -> Near {
        let (r, eye) = (self.r, self.eye);
        let pixel = |k: usize| (k * STEP) as f32 + 0.5;
        let across = Fx8::from_array(from_fn(|l| pixel(x + l)));
        let d: [V3x8; TILE] = from_fn(|j| eye.ways(across, Fx8::splat(pixel(self.top + j))));
        // Up to the next tiles, for the pixels between.
        let corner = |of: fn(usize) -> usize, from: usize| Fx8::from_array(from_fn(|l| pixel(from + of(l) * TILE)));
        let rim = eye.ways(corner(|l| l & 1, x), corner(|l| l >> 1 & 1, self.top));
        let (met, near) = r.view.fan(&r.matter.world, eye.at, &d, Some(rim), MIDDLE);
        for (j, (met, d)) in met.iter().zip(&d).enumerate().take(self.sites.len()) {
            let hits = met.hits();
            let out = (0..LANES.min(self.g.w - x)).filter(|l| hits[*l].item == Hit::NONE).fold(0u32, |out, l| out | 1 << l);
            let first = V3x8::splat(d.lane((out.trailing_zeros() as usize).min(LANES - 1)));
            let skies = (out != 0).then(|| r.lights.beyond(V3x8::splat(eye.at), V3x8::select(Mx8::from_bits(out), *d, first), eye.sky, true));
            for (l, hit) in hits.iter().enumerate().take(self.g.w - x) {
                let (at, d) = ((x + l, j), d.lane(l));
                if let (Hit::NONE, Some(skies)) = (hit.item, &skies) {
                    let sky = skies.lane(l);
                    self.sites.put_one(at, Sites::NOTHING);
                    self.shown.put_one(at, [sky.x, sky.y, sky.z, KNOWN, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                } else {
                    seen.rays.push(eye.at, d, 0.0, Inside::AIR);
                    seen.rays.hit.push(*hit);
                    seen.of.push((at.0 as u16, at.1 as u16));
                }
            }
        }
        near
    }

    /// Look up what has been met and ask for light.
    fn see(&mut self, seen: &Seen, machine: &mut Machine, found: &mut Found) {
        let (r, g, rays) = (self.r, self.g, &seen.rays);
        let at = |i: u32| (seen.of[i as usize].0 as usize, seen.of[i as usize].1 as usize);
        let (mut ways, mut windows, mut ones, mut sun) = (Shadows::default(), Shadows::default(), Shadows::default(), Shadows::default());
        rays.meet(r, machine, self.eye.spread, |m| {
            let place = |l: usize| at(m.idx[l]);
            let (body, gloss) = m.bsdf.albedo();
            let albedo = Pair { body, gloss };
            let bare = body.max_comp().lt(gloss.max_comp() * 0.1);
            let site = Sites::new(m.faces.at.p, Fx8::from_array(m.faces.item.map(|i| i as f32)), m.faces.n, m.bsdf.outline().width, bare);
            self.sites.put(place, site.columns(), m.lanes);
            self.stuff.put(place, albedo.columns(), m.lanes);
            let open = m.lanes & (!m.solid() | m.clear());
            for l in open.each() {
                let (x, j) = place(l);
                found.open.push((((self.top + j) * g.w + x) as u32, rays.hit[m.idx[l] as usize]));
            }
            let there = m.lanes & !open;
            let mut own = m.glow().unwrap_or(V3x8::zero());
            if m.faces.item.iter().any(|i| r.scene.items[*i as usize].light.is_some()) {
                own += V3x8::from_lanes(|l| {
                    let i = m.idx[l] as usize;
                    lamps::seen(r, m.faces.item[l], self.eye.at, rays.d[i], rays.hit[i].t, true)
                });
            }
            // Looks into gloss that shows things.
            let o = m.bsdf.outline();
            let shows = there & o.width.lt(Fx8::splat(NARROW)) & gloss.max_comp().gt(Fx8::splat(FAINT));
            if shows.any() {
                let clear = o.width.lt(Fx8::splat(ROUGH));
                let back = -V3x8::load_at(&rays.d, &m.idx);
                let (p, ng) = (m.faces.at.p, m.faces.ng);
                // Of dull metal hardly anything else is seen: one look would not do.
                let metal = shows & !clear & gloss.max_comp().gt(Fx8::splat(METAL));
                let skirt = m.skirt.as_ref().map(|(of, share)| (of.outline().width, *share));
                for k in 0..if metal.any() { LOOKS } else { 1 } {
                    let [which, u, v] = numbers(|l| (place(l).0, self.top + place(l).1), 6 + k);
                    let width = skirt.map_or(o.width, |(wide, share)| which.lt(share).select(wide, o.width));
                    let d = V3x8::select(clear, o.mirrors, within(back, o.mirrors, width.max(Fx8::splat(1e-3)), u, v));
                    let from = p + ng * offsets(p).copysign(d.dot(ng));
                    for l in if k == 0 { shows } else { metal }.each() {
                        let (x, j) = place(l);
                        let share = if metal.has(l) { 1.0 / LOOKS as f32 } else { 1.0 };
                        found.into.push((j * g.w + x) as u32, V3::splat(share), from.lane(l), d.lane(l), clear.has(l));
                    }
                }
            }
            let u = numbers(|l| (place(l).0, self.top + place(l).1), 0);
            if self.lamps.any(Which::Lamps) && there.any() {
                self.lit.ask(r, (self.lamps, Which::Lamps), m, &albedo, u, there, place, &mut ways);
            }
            if let (Some(lit), true) = (&mut self.windows, there.any()) {
                let u = numbers(|l| (place(l).0, self.top + place(l).1), 5);
                lit.ask(r, (self.lamps, Which::Windows), m, &albedo, u, there, place, &mut windows);
            }
            if self.lamps.many && there.any() {
                let look = lamps::at_any(r, m, u);
                let sent = lamps::shone(m, &look, &albedo);
                ones.ask(m, there, &look, [sent.body, sent.gloss]);
            }
            let (mut from_sun, mut matte) = (V3x8::zero(), V3x8::zero());
            if r.lights.sun().is_some() && there.any() {
                let (look, s) = lamps::sunlit(r, m, (u[1], u[2]), &albedo, STEP as f32);
                matte = body * s.body;
                from_sun = matte + gloss * s.gloss;
                sun.ask(m, there, &look, [from_sun, V3x8::zero()]);
            }
            let known = open.select(Fx8::splat(OPEN), Fx8::splat(KNOWN));
            let shines = shines(m.m, &m.bsdf).select(Fx8::one(), Fx8::zero());
            self.shown.put(place, Shown { own, known, sun: from_sun, share: Fx8::zero(), matte, shines }.columns(), m.lanes);
        });
        ways.resolve(r, machine, |i, light, left| self.lit.way.add(at(i), 0, light[0] * left));
        if let Some(lit) = &mut self.windows {
            windows.resolve(r, machine, |i, light, left| lit.way.add(at(i), 0, light[0] * left));
        }
        if let Some(one) = &mut self.one {
            ones.resolve(r, machine, |i, light, left| {
                one.add(at(i), 0, light[0] * left);
                one.add(at(i), 3, light[1] * left);
            });
        }
        sun.resolve(r, machine, |i, _, left| self.shown.add(at(i), 5, V3::new(0.0, 0.0, left.luma())));
    }
}
