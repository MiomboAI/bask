//! From the colours of places to those of pixels.

use super::blur::{blur, softness, LEAST};
use super::brush::{Brush, Wave};
use super::edges::{Drawn, Seen};
use super::eye::Eye;
use super::grain::even_out;
use super::places::{Colours, Places, STEP, THROUGH};
use super::smooth::Sites;
use super::MIDDLE;
use crate::camera::Projection;
use crate::frame::Settings;
use crate::prepare::Prepared;
use em_base::{par, Fx8, Mx8, V3x8, LANES, V3};
use em_geo::Hit;
use std::array::from_fn;

/// Pixels that are looked up together: so many lines of as many as eight places
/// stand for. Those of a packet of rays are as far apart as these.
const HIGH: usize = 8;
const WIDE: usize = STEP * LANES;
const PACKETS: usize = HIGH * STEP;

/// The picture, which item each pixel hit first (strided by `item_step`), and
/// blur disc radii in pixels when anything is out of focus.
pub fn draw(r: &Prepared, set: &Settings, eye: &Eye, seen: &Projection, places: &Places, colours: &Colours) -> (Vec<V3>, Vec<u32>, usize, Vec<f32>) {
    let n = set.w * set.h;
    // Larger sketches keep the first-hit item map at half resolution so it fits in L2 cache.
    let item_step = if n > 100_000 { 2 } else { 1 };
    let (iw, ih) = (set.w.div_ceil(item_step), set.h.div_ceil(item_step));
    let mut px = vec![V3::ZERO; n];
    let mut item = vec![u32::MAX; iw * ih];
    let mut all = vec![Seen::UNKNOWN; n];
    let mut discs = vec![0.0; if is_blurred(eye, places) { n } else { 0 }];
    let of_each = discs.chunks_mut(set.w * HIGH).map(Some).chain(std::iter::repeat_with(|| None));
    let bands: Vec<_> = px.chunks_mut(set.w * HIGH).zip(item.chunks_mut(iw * (HIGH / item_step))).zip(all.chunks_mut(set.w * HIGH)).zip(of_each).collect();
    let band = |k: usize, (((px, item), all), mut discs): (((&mut [V3], &mut [u32]), &mut [Seen]), Option<&mut [f32]>)| {
        let mut left = Left { all: vec![], seen: all };
        Band { r, eye, places, colours, w: set.w, iw, item_step, top: k * HIGH }.fill(px, item, discs.as_deref_mut(), &mut left);
        let (wave, between) = left.shared(set.w, eye.at);
        let pixel = |i: u32| (i as usize % set.w, k * HIGH + i as usize / set.w);
        let mut brush = Brush::new(r, eye, places, seen);
        brush.keep_over = discs.is_some();
        brush.follow(wave, 0, px, pixel);
        even_out(&brush.grains, 0, px, set.w);
        let first = brush.grains.len();
        refocus(eye, &mut brush, &mut discs);
        // Where they differ there may be more to see between them.
        let mut again = Wave::default();
        for (k, ends) in between {
            let (i, d, hit) = left.all[k];
            let mean = |c: [V3; 4]| (c[0] + c[1] + c[2] + c[3]) * 0.25;
            let mirrored = ends.map(|e| brush.over.get(e as usize).copied().unwrap_or(V3::ZERO));
            let c = ends.map(|e| px[e as usize]);
            let all: [V3; 4] = from_fn(|k| c[k] + mirrored[k]);
            let (least, most) = (all[0].min(all[1]).min(all[2].min(all[3])), all[0].max(all[1]).max(all[2].max(all[3])));
            if (most - least).max_comp() > EVEN * (most + least).max_comp() {
                again.push_met(i, V3::ONE, eye.at, d, hit);
                continue;
            }
            px[i as usize] = mean(c);
            if let Some(discs) = &mut discs {
                if !brush.over.is_empty() {
                    brush.over[i as usize] = mean(mirrored);
                }
                discs[i as usize] = ends.iter().map(|e| discs[*e as usize] * 0.25).sum();
            }
        }
        brush.follow(again, 0, px, pixel);
        even_out(&brush.grains, first, px, set.w);
        refocus(eye, &mut brush, &mut discs);
        brush.over
    };
    let over = if n < 16_384 || par::threads() <= 1 {
        bands.into_iter().enumerate().map(|(k, b)| band(k, b)).collect()
    } else {
        par::map_into(bands, band)
    };
    // What panes mirror is as sharp as they are, whatever is seen through them.
    let mut over = if over.iter().any(|b| !b.is_empty()) {
        let mut flat = vec![V3::ZERO; n];
        for (k, b) in over.into_iter().enumerate() {
            if !b.is_empty() {
                flat[k * set.w * HIGH..][..b.len()].copy_from_slice(&b);
            }
        }
        flat
    } else {
        vec![]
    };
    let edges = Drawn { r, eye, places, to: seen, w: set.w, px: &px, over: &over, keep_over: !discs.is_empty(), seen: &all }.edges();
    for (i, c, mirrored) in edges.into_iter().flatten() {
        px[i as usize] = c;
        if !discs.is_empty() && (mirrored != V3::ZERO || !over.is_empty()) {
            if over.is_empty() {
                over.resize(n, V3::ZERO);
            }
            over[i as usize] = mirrored;
        }
    }
    for (i, c) in over.iter_mut().enumerate().filter(|(_, c)| **c != V3::ZERO) {
        let soft = softness(eye.blur(Fx8::splat(all[i].near)).lane(0).abs());
        px[i] += *c * soft;
        *c = *c * (1.0 - soft);
    }
    drop(all);
    if !discs.is_empty() {
        blur(&mut px, &discs, set.w);
    }
    px.iter_mut().zip(&over).for_each(|(c, over)| *c += *over);
    (px, item, item_step, discs)
}

/// What has been seen through a pane or a lens is as blurred as without it.
fn refocus(eye: &Eye, brush: &mut Brush, discs: &mut Option<&mut [f32]>) {
    let all = brush.farthest();
    if let Some(discs) = discs {
        all.into_iter().for_each(|(i, near)| discs[i as usize] = eye.blur(Fx8::splat(near)).lane(0));
    }
}

/// Is anything so far out of focus that it shows?
fn is_blurred(eye: &Eye, places: &Places) -> bool {
    let g = places.g;
    let any = |y: usize| (0..g.w).step_by(LANES).any(|x| disc(eye, &Sites::of(places.sites.along(x as isize, y))).abs().gt(Fx8::splat(LEAST)).any());
    (0..g.h).any(any)
}

/// Radii of the blur discs of places, in pixels.
#[inline(always)]
fn disc(eye: &Eye, site: &Sites) -> Fx8 {
    eye.blur(site.some().select(eye.near(site.p), Fx8::zero()))
}

/// Pixels that places do not speak for, and what is seen at all that have been looked up.
struct Left<'a> {
    /// They, the rays to them and what these have met.
    all: Vec<(u32, V3, Hit)>,
    seen: &'a mut [Seen],
}

impl Left<'_> {
    /// Every other pixel of every other line is drawn, and whatever does not lie between
    /// such on one smooth surface. Tells of the rest which pixels it lies between: four,
    /// or two that count twice.
    fn shared(&self, w: usize, eye: V3) -> (Wave, Vec<(usize, [u32; 4])>) {
        let (mut wave, mut between) = (Wave::default(), vec![]);
        let high = self.seen.len() / w;
        for (k, (i, d, hit)) in self.all.iter().enumerate() {
            let (x, y) = (*i as usize % w, *i as usize / w);
            let ends = match (x % 2, y % 2) {
                (0, 0) => None,
                (1, 0) => Some([(0, 1), (2, 1), (0, 1), (2, 1)]),
                (0, _) => Some([(1, 0), (1, 2), (1, 0), (1, 2)]),
                _ => Some([(0, 0), (2, 2), (2, 0), (0, 2)]),
            };
            let there = |(dx, dy): (usize, usize)| (x + dx > 0 && x + dx <= w && y + dy <= high).then(|| ((y + dy - 1) * w + x + dx - 1) as u32);
            let ends = ends.and_then(|e| Some([there(e[0])?, there(e[1])?, there(e[2])?, there(e[3])?]));
            match ends.filter(|e| self.is_even(*i, e)) {
                Some(e) => between.push((k, e)),
                None => wave.push_met(*i, V3::ONE, eye, *d, *hit),
            }
        }
        (wave, between)
    }

    /// Does pixel `i` lie on one smooth surface with these, two and two opposite each
    /// other? Then what is one over the way ahead changes evenly.
    fn is_even(&self, i: u32, ends: &[u32; 4]) -> bool {
        let own = self.seen[i as usize];
        let two = |a: u32, b: u32| {
            let (a, b) = (self.seen[a as usize], self.seen[b as usize]);
            own.is_same(&a) && own.is_same(&b) && (a.near + b.near - 2.0 * own.near).abs() < BENT * own.near
        };
        two(ends[0], ends[1]) && two(ends[2], ends[3])
    }
}

/// Pixels between others that differ by less than this share get their mean.
const EVEN: f32 = 0.08;
/// If a surface comes nearer or goes away by more than this share within a pixel, against
/// how it did up to there, it has an edge.
const BENT: f32 = 3e-4;

struct Band<'a> {
    r: &'a Prepared<'a>,
    eye: &'a Eye<'a>,
    places: &'a Places,
    colours: &'a Colours,
    w: usize,
    iw: usize,
    item_step: usize,
    top: usize,
}

impl Band<'_> {
    /// Give pixels the colours of the places around them that show the same
    /// surface. Those that have none, or that these do not speak for, are `left`.
    /// First-hit item indices and, if asked for, blur `discs` are filled in too.
    fn fill(&self, px: &mut [V3], item: &mut [u32], mut discs: Option<&mut [f32]>, left: &mut Left) {
        let high = px.len() / self.w;
        for x in (0..self.w).step_by(WIDE) {
            if self.colours.plain.at(x / STEP, self.top / STEP) {
                let of = |c: [Fx8; 5]| V3x8::new(c[0], c[1], c[2]);
                self.between(x, |x, y| of(self.colours.of.along(x, y)), |i, c| px[i] = c);
                let step = self.item_step;
                for y0 in (0..high).step_by(STEP) {
                    let ids = self.places.sites.along((x / STEP) as isize, (self.top + y0) / STEP)[3].to_array();
                    let y_end = (y0 + STEP).min(high);
                    for y in (y0..y_end).step_by(step) {
                        let row = &mut item[(y / step) * self.iw..];
                        for (l, &id) in ids.iter().enumerate() {
                            let start = x + l * STEP;
                            if start >= self.w {
                                break;
                            }
                            let end = (start + STEP).min(self.w);
                            let v = if id >= 0.0 { id as u32 } else { u32::MAX };
                            row[start / step..end.div_ceil(step)].fill(v);
                        }
                    }
                }
                if let Some(discs) = &mut discs {
                    let of = |x, y| V3x8::gray(disc(self.eye, &Sites::of(self.places.sites.along(x, y))));
                    self.between(x, of, |i, r| discs[i] = r.x);
                }
            } else {
                self.search(px, item, x, discs.as_deref_mut(), left);
            }
        }
    }

    /// Eight places from the pixel `x` on and in the lines from `y` on, `i` and `j`
    /// places further: which they are.
    fn place(&self, x: usize, y: usize, i: usize, j: usize) -> (isize, usize) {
        ((x / STEP + i) as isize, (self.top + y) / STEP + j)
    }

    /// All around the pixels from `x` on is one surface: tell each of them what lies
    /// between that `of` the places around it.
    fn between(&self, x: usize, of: impl Fn(isize, usize) -> V3x8, mut tell: impl FnMut(usize, V3)) {
        for y in 0..HIGH {
            let corners = CORNERS.map(|(i, j)| {
                let (x, y) = self.place(x, y, i, j);
                of(x, y)
            });
            for by in 0..STEP {
                let c = corners.iter().zip(COUNTS[y % STEP][by]).fold(V3x8::zero(), |s, (c, w)| s + *c * w).to_lanes();
                (0..LANES).for_each(|l| tell(y * self.w + x + l * STEP + by, c[l]));
            }
        }
    }

    /// Look up what each of the pixels from `x` on shows.
    fn search(&self, px: &mut [V3], item_out: &mut [u32], x: usize, mut discs: Option<&mut [f32]>, left: &mut Left) {
        let high = px.len() / self.w;
        let pixel = |l: usize, by: usize| x + by + l * STEP;
        let d: [V3x8; PACKETS] = from_fn(|k| {
            let across = Fx8::from_array(from_fn(|l| pixel(l, k % STEP) as f32 + 0.5));
            self.eye.ways(across, Fx8::splat((self.top + k / STEP) as f32 + 0.5))
        });
        let (met, _) = self.r.view.fan(&self.r.matter.world, self.eye.at, &d, None, MIDDLE);
        for (k, (met, d)) in met.iter().zip(&d).enumerate().take(high * STEP) {
            let (y, by) = (k / STEP, k % STEP);
            let p = V3x8::select(met.some(), V3x8::splat(self.eye.at) + *d * met.t, V3x8::zero());
            let item = met.item.to_float();
            let near = met.some().select((met.t * d.dot(V3x8::splat(self.eye.ahead))).recip(), Fx8::zero());
            // Of what is far out of focus the places around show enough, whatever it is.
            let radius = if discs.is_some() { self.eye.blur(near) } else { Fx8::zero() };
            let soft = radius.abs().gt(Fx8::splat(STEP as f32));
            let (mut sum, mut n, mut sure, mut farther) = (V3x8::zero(), Fx8::zero(), Mx8::splat(true), Fx8::zero());
            let (mut through, mut least, mut most) = (Mx8::splat(false), V3x8::gray(Fx8::splat(f32::INFINITY)), V3x8::zero());
            for ((i, j), count) in CORNERS.into_iter().zip(COUNTS[y % STEP][by]) {
                let (x, y) = self.place(x, y, i, j);
                if count == 0.0 || y >= self.places.g.h {
                    continue;
                }
                let site = Sites::of(self.places.sites.along(x, y));
                let mut holds = site.holds(item, p);
                let [r, g, b, known, behind] = self.colours.of.along(x, y);
                sure &= soft | !holds | known.le(Fx8::splat(THROUGH));
                let here = holds & known.eq(Fx8::splat(THROUGH));
                through |= here;
                (least, most) = (V3x8::select(here, least.min(V3x8::new(r, g, b)), least), V3x8::select(here, most.max(V3x8::new(r, g, b)), most));
                if soft.any() {
                    holds |= soft & (disc(self.eye, &site) * radius).gt(Fx8::splat((STEP * STEP / 2) as f32));
                }
                let w = holds.select(Fx8::splat(count), Fx8::zero());
                sum += V3x8::new(r, g, b) * w;
                farther += behind * w;
                n += w;
            }
            // What a pane mirrors may be sharp where all else is not, and is not told apart
            // by places.
            let even = Mx8::splat(discs.is_none()) & (most - least).max_comp().le((most + least).max_comp() * EVEN);
            let sure = sure & n.gt(Fx8::zero()) & (soft | !through | even);
            let per = n.max(Fx8::splat(1e-3)).recip();
            let c = sum * per;
            let lanes = Mx8::first((self.w - x).saturating_sub(by).div_ceil(STEP).min(LANES));
            for l in (lanes & sure).each() {
                px[y * self.w + pixel(l, by)] = c.lane(l);
            }
            if let Some(discs) = &mut discs {
                let radius = self.eye.blur(near + farther * per).to_array();
                lanes.each().for_each(|l| discs[y * self.w + pixel(l, by)] = radius[l]);
            }
            let seen = Seen::eight(met, near);
            lanes.each().for_each(|l| left.seen[y * self.w + pixel(l, by)] = seen[l]);
            let step = self.item_step;
            if y % step == 0 && by % step == 0 {
                let met_item = met.item.to_array();
                let irow = (y / step) * self.iw;
                lanes.each().for_each(|l| item_out[irow + pixel(l, by) / step] = met_item[l] as u32);
            }
            if (lanes & !sure).any() {
                let hits = met.hits();
                for l in (lanes & !sure).each() {
                    left.all.push(((y * self.w + pixel(l, by)) as u32, d.lane(l), hits[l]));
                }
            }
        }
    }
}

/// The places around a pixel, and what each of them counts for one so many lines
/// and pixels away from the first.
const CORNERS: [(usize, usize); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];
const COUNTS: [[[f32; 4]; STEP]; STEP] = {
    let mut all = [[[0.0; 4]; STEP]; STEP];
    let mut k = 0;
    while k < STEP * STEP {
        let (x, y) = ((k % STEP) as f32 / STEP as f32, (k / STEP) as f32 / STEP as f32);
        all[k / STEP][k % STEP] = [(1.0 - x) * (1.0 - y), x * (1.0 - y), (1.0 - x) * y, x * y];
        k += 1;
    }
    all
};
