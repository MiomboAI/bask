//! What small things that are no lamps send to the lens: raindrops, flakes of
//! snow, dust in a sunbeam, fireflies.
//!
//! The light of such a thing is the same all over its disc, so a handful of
//! paths is enough for all of it. They set out from the pupil and are aimed at
//! the circle around the thing: how many of them meet it tells how large it
//! looks. Each stands for a good part of the thing, and a drop bends the light
//! of any lamp that this part shows. Each thing always gets the same random
//! numbers. What is left of the noise makes it a little brighter or darker than
//! its neighbours, as flakes are, and does not flicker.

use super::spot::{Image, Spot};
use super::{passes, SMALL};
use crate::frame::Settings;
use crate::lens::Lens;
use crate::matter::Sight;
use crate::path::{sent, Aim};
use crate::prepare::Prepared;
use em_base::hash::{combine, mix32, unit};
use em_base::sampler::{disc, evenly};
use em_base::{par, v3, Fx8, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Ray};
use em_scene::{Camera, Item};
use std::array::from_fn;
use std::f32::consts::PI;
use std::ops::Range;

/// Rays that measure a thing, and how many of them also look for things in the
/// way.
const RAYS: u32 = 32;
const SIGHTS: usize = 8;
/// How many of those that meet it are followed on: so many for every pixel
/// that it covers, or would if it were sharp, but at least and at most these.
const LOOKS: f32 = 12.0;
const FEWEST: f32 = 2.0;
const MOST: f32 = 8.0;
/// Things worked on side by side.
const GROUP: usize = 64;
/// Most instants at which something fast is drawn.
const INSTANTS: f32 = 400.0;
/// Discs of more pixels than this in radius show the edges of what is in front
/// of them.
const WIDE: f32 = 4.0;
/// Discs that change a pixel by less than this share of what is usual there
/// are drawn only now and then, so much the stronger.
const FAINT: f32 = 0.004;

/// Centre and radius of the sphere around a thing at shutter time `s`.
fn around(item: &Item, s: f32) -> (V3, f32) {
    let (b, xf) = (item.shape.bounds(), item.xf[0].lerp(&item.xf[1], s));
    let half = b.size() * 0.5;
    let r2 = (xf.x * half.x).len2() + (xf.y * half.y).len2() + (xf.z * half.z).len2();
    (xf.point(b.center()), r2.sqrt())
}

/// How far the image of a thing comes while the shutter is open, half-widths
/// of the picture.
fn way(item: &Item, cam: &Camera) -> f32 {
    match [0.0, 1.0].map(|s| Image::of(cam, around(item, s).0, s)) {
        [Some(a), Some(b)] => a.way(&b),
        _ => 0.0,
    }
}

/// Is the image of a thing so small against its blur, a pixel or its way that
/// paths would miss it?
pub(super) fn is_small(item: &Item, cam: &Camera, w: usize) -> bool {
    let (c, r) = around(item, 0.5);
    let blur = |i: &Image| i.blur.0.abs().min(i.blur.1.abs()).hypot(2.0 / w as f32);
    Image::of(cam, c, 0.5).is_some_and(|i| r * i.scale < SMALL * blur(&i).hypot(0.5 * way(item, cam)))
}

/// All that can be seen of `specks` in a picture whose pixels are `usual`ly
/// that bright.
pub(super) fn spots(r: &Prepared, set: &Settings, specks: &[usize], usual: f32) -> Vec<Spot> {
    let groups: Vec<&[usize]> = specks.chunks(GROUP).collect();
    let lens = Lens::new(&r.scene.camera);
    let finder = Finder { r, set, lens: &lens, usual };
    par::map(groups.len(), |g| finder.group(groups[g])).into_iter().flatten().collect()
}

/// A thing in the picture that at least a part of the lens can see.
struct Speck {
    item: usize,
    seed: u32,
    /// Share of the light from it that things in the way let through, if they
    /// do so all over the lens.
    clear: Option<V3>,
    /// Share of the circle around it that it fills.
    filled: f32,
    /// How many paths follow it up.
    looks: usize,
}

struct Finder<'a> {
    r: &'a Prepared<'a>,
    set: &'a Settings,
    lens: &'a Lens<'a>,
    usual: f32,
}

impl Finder<'_> {
    fn group(&self, items: &[usize]) -> Vec<Spot> {
        let mut machine = Machine::default();
        let mut aims = vec![];
        let specks: Vec<Speck> = items.iter().filter_map(|&i| self.speck(i, &mut machine, &mut aims)).collect();
        let light = sent(self.r, self.set, &aims);
        let mut first = 0;
        let mut out = vec![];
        for s in &specks {
            let own = &light[first..first + s.looks];
            first += s.looks;
            self.place(s, mean(own), &mut machine, &mut out);
        }
        out
    }

    /// Look at a thing. The rays that are to be followed on go to `aims`.
    fn speck(&self, item: usize, m: &mut Machine, aims: &mut Vec<Aim>) -> Option<Speck> {
        let it = &self.r.scene.items[item];
        let seed = combine(mix32(it.id as u32), 0x5bec);
        let pixels = self.shows(it)?;
        let rays: Vec<(Ray, f32)> = (0..RAYS).step_by(LANES).flat_map(|k| self.rays(it, seed, k, 0.0..1.0)).collect();
        let left = self.left(&rays[..SIGHTS], seed, m);
        let dark = left.iter().filter(|l| l.max_comp() <= 0.0).count();
        if dark == SIGHTS {
            return None;
        }
        let meets = |&(ray, s): &(Ray, f32)| self.r.matter.world.hit_item(Ray { tmax: f32::INFINITY, ..ray }, s, item as u32);
        let hits: Vec<(usize, Hit)> = rays.iter().map(meets).enumerate().filter(|(_, h)| h.item != Hit::NONE).collect();
        let filled = hits.len() as f32 / RAYS as f32;
        let looks = hits.len().min((LOOKS * filled * pixels).clamp(FEWEST, MOST) as usize);
        // Along one axis points of a disc are half its radius from the middle.
        let each = 0.5 * around(it, 0.5).1 * (filled / looks as f32).sqrt();
        aims.extend(hits[..looks].iter().map(|&(k, hit)| Aim { ray: rays[k].0, hit, around: each, s: rays[k].1, seed, index: k as u32 }));
        let clear = (dark == 0).then(|| mean(&left));
        (looks > 0).then_some(Speck { item, seed, clear, filled, looks })
    }

    /// Pixels that the circle around it would cover if it were sharp; none if
    /// it is never in the picture.
    fn shows(&self, it: &Item) -> Option<f32> {
        let (high, pixel) = (self.set.h as f32 / self.set.w as f32, 2.0 / self.set.w as f32);
        let covers = |s: f32| {
            let (c, r) = around(it, s);
            let i = Image::of(&self.r.scene.camera, c, s)?;
            let size = r * i.scale;
            let far = (size + i.blur.0.abs().max(i.blur.1.abs()) + self.lens.worst()) * i.larger;
            (i.x.abs() < 1.0 + far && i.y.abs() < high + far).then_some(PI * (size / pixel).powi(2))
        };
        [0.5, 0.0, 1.0].into_iter().find_map(covers)
    }

    /// Share of the light that gets through to the lens along each ray.
    fn left(&self, rays: &[(Ray, f32)], seed: u32, m: &mut Machine) -> Vec<V3> {
        let sight = |(k, &(ray, s)): (u32, &(Ray, f32))| Sight { lens: true, seed: combine(seed, k), ..Sight::new(ray, s) };
        let mut sights: Vec<Sight> = (0..).zip(rays).map(sight).collect();
        self.r.matter.dim(m, &mut sights.iter_mut().collect::<Vec<_>>());
        sights.iter_mut().for_each(|s| self.r.clouds.dim(s));
        sights.into_iter().map(|s| s.left).collect()
    }

    /// Rays number `k` and on, from the pupil to the circle around a thing,
    /// and their shutter times, which are all in `during`.
    fn rays(&self, it: &Item, seed: u32, k: u32, during: Range<f32>) -> [(Ray, f32); LANES] {
        let cam = &self.r.scene.camera;
        let u: [[f32; 5]; LANES] = from_fn(|l| evenly(seed, k + l as u32));
        let lane = |d: usize| Fx8::from_array(u.map(|u| u[d]));
        let at = Image::of(cam, around(it, 0.5).0, 0.5).map_or((0.0, 0.0), |i| (i.x, i.y));
        let (px, py, _) = self.lens.pupil((lane(1), lane(2)), Fx8::splat(at.0), Fx8::splat(at.1));
        let (tx, ty) = disc(lane(3), lane(4));
        let [px, py, tx, ty] = [px, py, tx, ty].map(|v| v.to_array());
        let (rx, ry) = cam.pupil_axes();
        from_fn(|l| {
            let s = during.start + (during.end - during.start) * u[l][0];
            let (c, r) = around(it, s);
            let o = cam.xf[0].lerp(&cam.xf[1], s).point(v3(px[l] * rx, py[l] * ry, 0.0));
            let (a, b) = (c - o).norm().basis();
            let to = c + (a * tx[l] + b * ty[l]) * r - o;
            (Ray { o, d: to.norm(), tmin: 0.0, tmax: (to.len() - r).max(0.0) }, s)
        })
    }

    /// Put a thing that sends out `light` in the picture, often enough for the
    /// way that it comes while the shutter is open.
    fn place(&self, speck: &Speck, light: V3, m: &mut Machine, out: &mut Vec<Spot>) {
        let it = &self.r.scene.items[speck.item];
        let pixel = 2.0 / self.set.w as f32;
        let at = |s: f32| {
            let (c, r) = around(it, s);
            let image = Image::of(&self.r.scene.camera, c, s)?;
            Some(Spot::of_speck(image, c, PI * r * r * speck.filled).eased(self.lens, pixel))
        };
        let Some(mid) = at(0.5) else { return };
        let chance = (mid.density() * (light.luma() / self.usual).max(1.0) / FAINT).min(1.0);
        if unit(combine(speck.seed, 1)) >= chance {
            return;
        }
        let times = (way(it, &self.r.scene.camera) / mid.stride(pixel)).ceil().clamp(1.0, INSTANTS);
        let (eye, d, dist) = mid.sight();
        // What haze takes of its light it hides by its own, that from in front
        // of the thing being as bright as that from behind it.
        let air = passes(self.r, eye, d, dist) / (times * chance);
        for k in 0..times as u32 {
            let during = k as f32 / times..(k + 1) as f32 / times;
            let Some(mut spot) = at(0.5 * (during.start + during.end)) else { continue };
            let clear = match speck.clear {
                None if mid.reach() < WIDE * pixel => Some(mean(&self.left(&self.rays(it, speck.seed, 0, during), speck.seed, m))),
                known => known,
            };
            let left = air * clear.unwrap_or(V3::ONE);
            (spot.light, spot.cover) = (light * left, left.luma());
            (spot.instant, spot.open) = (combine(speck.seed, k), clear.is_some());
            if spot.cover > 0.0 {
                out.push(spot);
            }
        }
    }
}

fn mean(v: &[V3]) -> V3 {
    v.iter().fold(V3::ZERO, |a, l| a + *l) / v.len() as f32
}
