//! Bright spots: places that lamps light up, used as lamps themselves.
//!
//! A bulb close to a wall or the sun through a window lights a small place,
//! which then lights everything else. Paths from the camera find it only by
//! accident. So rays go out from the lamps beforehand, and every rough path
//! vertex asks one of the places where they landed for its light. Paths still
//! meet such places themselves; both ways are weighed by how likely each was
//! to come by the same light (bidirectional path tracing whose light paths
//! have one vertex), so neither has to be good everywhere.
//!
//! A place is taken to send the same light in all directions, which no real
//! surface does. Paths that meet it know better and add the difference.

use crate::emission::Emission;
use crate::frame::Settings;
use crate::lights::Looks;
use crate::matter::Sight;
use crate::media::{offset, offsets};
use crate::path::surface::{look_up, surface, Faces};
use crate::path::GROUP;
use crate::prepare::Prepared;
use crate::view::View;
use crate::walk::{walk, Body};
use em_base::hash::{combine, unit, Rng};
use em_base::{par, Fx8, Ix8, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Ray};
use em_scene::Slot;
use em_shade::Surface;
use std::array::from_fn;
use std::f32::consts::{FRAC_1_PI, PI};

/// Paths for every ray. All paths share the places, so there must be many
/// even where only a few of them shine.
const PATHS: usize = 32;
/// Things that a ray may pass that cast no shadow or let light by.
const LAYERS: usize = 8;
/// Points in the picture from which the places are judged, by eight looks each.
const POINTS: usize = 128;
/// Noise, as variance relative to brightness squared, from which on asking is
/// worth its time. The films tried lie below .07 or above .28.
const UNEVEN: f32 = 0.15;
/// Shutter time at which rays are sent.
const MIDDLE: f32 = 0.5;

#[derive(Default)]
pub struct Spots {
    places: Vec<Place8>,
    lamps: Vec<Option<Lamp>>,
}

struct Lamp {
    rays: Emission,
    /// How many of its rays there are for every `Place8`.
    sent: f32,
}

/// A lit place on a matte surface.
#[derive(Clone)]
struct Place {
    p: V3,
    n: V3,
    /// Light it sends out along its normal, times its area.
    light: V3,
    /// How often it is asked, per area, relative to how likely its lamp would
    /// have been asked from there.
    rare: f32,
}

/// Eight places asked together; spare lanes are dark.
struct Place8 {
    p: V3x8,
    n: V3x8,
    light: V3x8,
    rare: Fx8,
}

/// A place as it answers one path vertex.
#[derive(Default)]
struct Answer {
    /// Way to the place.
    to: V3,
    /// Light that arrives, radiance times solid angle.
    light: V3,
    /// How bright the place looks.
    radiance: f32,
    /// How often paths come to the place, for a density of one per solid
    /// angle, relative to how often it is asked.
    met: f32,
}

/// Places that eight path vertices asked.
pub struct Answers {
    pub looks: Looks,
    radiance: Fx8,
    met: Fx8,
}

/// Share of the light that `Spots` takes to get into the body of a surface
/// and out again, whatever the angle.
#[inline(always)]
pub fn into_body(s: &Surface) -> Fx8 {
    s.metal.inv() * s.clear.inv() * ((s.spec + s.coat) * 0.09).inv()
}

impl Answers {
    /// Share of the light that is counted here, if the vertices send out paths
    /// towards the places with density `pdf`.
    #[inline(always)]
    pub fn share(&self, pdf: Fx8) -> Fx8 {
        Fx8::one() / ((pdf * self.met).sq() + 1.0)
    }
}

impl Spots {
    /// None if paths find second-hand light well enough by themselves.
    pub fn new(r: &Prepared, view: &View, set: &Settings) -> Spots {
        let aim = |l| Emission::new(l, r.lights.openings());
        let lamps: Vec<Option<Emission>> = r.lights.list().iter().map(aim).collect();
        let total: f32 = lamps.iter().flatten().map(|l| l.power).sum();
        if set.exact || total <= 0.0 {
            return Spots::default();
        }
        let rays = (set.w * set.h * set.spp as usize / PATHS).clamp(4096, 262_144);
        let send = |b: usize| Sender { r, lamps: &lamps, total, rays }.send(b * GROUP..rays.min((b + 1) * GROUP));
        let mut places = par::map(rays.div_ceil(GROUP), send).concat();
        // Neighbours in the list come from all over the lamps.
        places.sort_by(|a, b| b.light.luma().total_cmp(&a.light.luma()));
        places.truncate(places.iter().take_while(|p| p.light.luma() > 0.0).count());
        let n = places.len().div_ceil(8);
        let groups: Vec<Place8> = (0..n).map(|k| Place8::new(&from_fn(|i| places.get(k + i * n)), n)).collect();
        let sent = |l: Emission| Lamp { sent: rays as f32 * l.power / total / n as f32, rays: l };
        let spots = Spots { places: groups, lamps: lamps.into_iter().map(|l| l.map(sent)).collect() };
        if spots.is_empty() || spots.uneven(r, view) < UNEVEN { Spots::default() } else { spots }
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// How much noise paths would have from meeting the places by accident:
    /// the variance of what one path brings to a surface in the picture,
    /// relative to all light there. A third of the picture has more.
    fn uneven(&self, r: &Prepared, view: &View) -> f32 {
        let mut rng = Rng::new(0x57a1);
        let (mut sights, mut lit) = (vec![], vec![]);
        for (o, n) in view.surfaces(&r.matter, POINTS) {
            let mut u = || Fx8::from_array(from_fn(|_| rng.f()));
            let (at, side) = (V3x8::splat(o), V3x8::splat(n));
            let straight = r.lights.at(at, side).sample(u(), (u(), u()));
            let second = self.ask(at, side, Mx8::splat(true), (u(), u()));
            for (looks, radiance) in [(straight, Fx8::zero()), (second.looks, second.radiance)] {
                let share = looks.d.dot(side).max(Fx8::zero()) / looks.pdf / LANES as f32;
                let lux = looks.pdf.gt(Fx8::zero()).select(looks.radiance.luma() * share, Fx8::zero());
                for l in 0..LANES {
                    let (sun, seed) = (looks.sun.bits() >> l & 1 == 1, sights.len() as u32);
                    let sight = Sight::to_light(o, looks.d.lane(l), looks.dist.lane(l), sun, MIDDLE, seed);
                    sights.push(Sight { place: looks.at_place().has(l), ..sight });
                    lit.push((lux.lane(l), radiance.lane(l)));
                }
            }
        }
        r.dim(&mut Machine::default(), &mut sights.iter_mut().collect::<Vec<_>>());
        // By point: all light, second-hand light, and the mean of its square
        // over the paths that a matte surface sends out.
        let each = lit.chunks(2 * LANES).zip(sights.chunks(2 * LANES)).map(|(lit, sights)| {
            let (mut all, mut mean, mut square) = (0.0, 0.0, 0.0);
            for (k, (&(lux, radiance), s)) in lit.iter().zip(sights).enumerate() {
                let lux = lux * s.left.luma();
                all += lux;
                mean += if k < LANES { 0.0 } else { lux };
                square += lux * radiance * PI;
            }
            (all, mean, square)
        });
        let each: Vec<(f32, f32, f32)> = each.collect();
        let whole = each.iter().map(|e| e.0).sum::<f32>() / each.len().max(1) as f32;
        let noise = |&(all, mean, square): &(f32, f32, f32)| (square - mean * mean) / (all.powi(2) + (0.1 * whole).powi(2)).max(1e-12);
        let mut noise: Vec<f32> = each.iter().map(noise).collect();
        noise.sort_by(f32::total_cmp);
        noise.get(noise.len() * 7 / 10).copied().unwrap_or(0.0)
    }

    /// Ask places for their light at `x`, where the normals are `n`; `u`
    /// decides which.
    pub fn ask(&self, x: V3x8, n: V3x8, lanes: Mx8, (u, v): (Fx8, Fx8)) -> Answers {
        let (x, n, u, v, lanes) = (x.to_lanes(), n.to_lanes(), u.to_array(), v.to_array(), lanes.bits());
        let one = |l: usize| (lanes >> l & 1 == 1).then(|| self.one(x[l], n[l], (u[l], v[l]))).flatten().unwrap_or_default();
        let found: [Answer; LANES] = from_fn(one);
        let to = V3x8::from_lanes(|l| found[l].to);
        let dist = to.len();
        Answers {
            looks: Looks::at_places(to / dist.max(Fx8::splat(1e-6)), dist, V3x8::from_lanes(|l| found[l].light)),
            radiance: Fx8::from_array(from_fn(|l| found[l].radiance)),
            met: Fx8::from_array(from_fn(|l| found[l].met)),
        }
    }

    /// One of eight places.
    #[inline(always)]
    fn one(&self, x: V3, n: V3, (u, mut v): (f32, f32)) -> Option<Answer> {
        let count = self.places.len();
        let g = &self.places[((u * count as f32) as usize).min(count - 1)];
        let to = g.p - V3x8::splat(x);
        let near = to.len2().max(Fx8::splat(1e-4)).recip();
        let form = (-to.dot(g.n)).max(Fx8::zero()) * near * near.sqrt();
        let here = to.dot(V3x8::splat(n)).max(Fx8::zero()) * near.sqrt();
        // Those that would light `x` best if nothing were in between.
        let worth = (g.light.luma() * form * here).to_array();
        let sum: f32 = worth.iter().sum();
        if sum <= 0.0 {
            return None;
        }
        v *= sum;
        let mut k = 0;
        for (i, w) in worth.iter().enumerate().filter(|w| *w.1 > 0.0) {
            k = i;
            if v < *w {
                break;
            }
            v -= w;
        }
        let (to, light, form, rare) = (to.lane(k), g.light.lane(k), form.lane(k), g.rare.lane(k));
        let gain = count as f32 * sum / worth[k];
        // Light per place times places per area.
        let radiance = light.luma() * rare * count as f32;
        Some(Answer { to, light: light * (form * gain), radiance, met: form / rare })
    }

    /// Share of the light from `lamp` that is left to paths which look along
    /// `d` from lit places `p`, where that lamp is sampled with density `pdf`.
    /// `found` is the density per area with which such paths have met `p`,
    /// over the cosine of `d` there; infinite if `ask` cannot stand in.
    pub fn left(&self, lamp: Ix8, p: V3x8, d: V3x8, pdf: Fx8, found: Fx8) -> Fx8 {
        if self.is_empty() {
            return Fx8::one();
        }
        let (lamp, p, d) = (lamp.to_array(), p.to_lanes(), d.to_lanes());
        let sent = |l: usize| {
            let lamp = self.lamps.get(usize::try_from(lamp[l]).ok()?)?.as_ref()?;
            Some(lamp.sent * lamp.rays.density(p[l], d[l]))
        };
        let other = Fx8::from_array(from_fn(|l| sent(l).unwrap_or(0.0))) / (pdf * found);
        let asked = other.gt(Fx8::zero()) & pdf.gt(Fx8::zero());
        asked.select(Fx8::one() / (other.sq() + 1.0), Fx8::one())
    }
}

struct Sender<'a> {
    r: &'a Prepared<'a>,
    lamps: &'a [Option<Emission>],
    /// Power of all lamps.
    total: f32,
    rays: usize,
}

/// Where a ray has met something, `far` from its lamp.
struct Landing {
    hit: Hit,
    key: u32,
    lamp: u32,
    d: V3,
    far: f32,
}

impl Sender<'_> {
    /// Send some of the rays and collect the places they light.
    fn send(&self, which: std::ops::Range<usize>) -> Vec<Place> {
        let mut machine = Machine::default();
        let mut met: Vec<(u32, Landing)> = which.flat_map(|i| self.ray(i as u32)).map(|l| (self.r.matter.material_at(&l.hit), l)).collect();
        met.sort_by_key(|m| (m.0, m.1.key));
        let mut out = vec![];
        for same in met.chunk_by(|a, b| a.0 == b.0).flat_map(|s| s.chunks(GROUP)) {
            out.extend(self.light(&mut machine, same));
        }
        out
    }

    /// Everything that ray `i` lights.
    fn ray(&self, i: u32) -> Vec<Landing> {
        let key = combine(0x5b07, i);
        let u = |k: u32| unit(combine(key, k));
        // Lamps and directions in turn, evenly spread together.
        let turn = |step: f64| (i as f64 * step).fract() as f32;
        let mut pick = turn(0.819_172_513_4) * self.total;
        let mut lamp = 0;
        for (k, l) in self.lamps.iter().enumerate().filter_map(|(k, l)| Some((k, l.as_ref()?))) {
            lamp = k;
            if pick < l.power {
                break;
            }
            pick -= l.power;
        }
        let Some(l) = &self.lamps[lamp] else { return vec![] };
        let (mut o, d) = l.ray([u(1), u(2), turn(0.671_043_606_7), turn(0.549_700_477_9)]);
        let start = o;
        let mut out = vec![];
        for _ in 0..LAYERS {
            o += d * offset(o);
            let hit = self.r.matter.world.hit(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, MIDDLE);
            if hit.item == Hit::NONE {
                break;
            }
            o += d * hit.t;
            let far = if self.r.lights.sun() == Some(lamp as u32) { f32::INFINITY } else { (o - start).len() };
            if self.r.scene.items[hit.item as usize].light.is_none() {
                out.push(Landing { hit, key, lamp: lamp as u32, d, far });
            }
            if !self.r.matter.world.items[hit.item as usize].no_shadow {
                break;
            }
        }
        out
    }

    /// Light that places of one material send on.
    fn light(&self, machine: &mut Machine, met: &[(u32, Landing)]) -> Vec<Place> {
        let matter = &self.r.matter;
        let m = &matter.materials[met[0].0 as usize];
        let seen = |part: &[(u32, Landing)]| {
            let at = |l: usize| &part[l.min(part.len() - 1)].1;
            Faces::new(matter, from_fn(|l| &at(l).hit), V3x8::from_lanes(|l| at(l).d), Fx8::splat(MIDDLE), Fx8::zero())
        };
        let mut faces: Vec<Faces> = met.chunks(LANES).map(seen).collect();
        let slots = look_up(matter, machine, m, &mut faces);
        let mut sights = vec![];
        let mut out = vec![];
        for (g, (f, part)) in faces.iter().zip(met.chunks(LANES)).enumerate() {
            let surf = surface(m, &slots, g);
            let pass = into_body(&surf);
            let solid = slots[Slot::Opacity as usize][g];
            let u = |l: usize, k: u32| unit(combine(part[l.min(part.len() - 1)].1.key, k));
            let sss = slots[Slot::Sss as usize][g].to_array();
            let inside: [bool; LANES] = from_fn(|l| u(l, 5) < sss[l]);
            let (p, up) = (f.at.p, f.ng);
            let o = p + up * offsets(p);
            // Paths ask for the lamp from the same side.
            let both = Mx8::splat(m.lets_light_through()) & !Mx8::from_bits((0..LANES).fold(0, |b, l| b | (inside[l] as u32) << l));
            let lit = self.r.lights.at(o, V3x8::select(both, V3x8::zero(), up));
            let (p, up, o) = (p.to_lanes(), up.to_lanes(), o.to_lanes());
            for (l, (_, from)) in part.iter().enumerate() {
                let (to, o, p, up) = (-from.d, o[l], p[l], up[l]);
                let (radiance, pdf) = lit.hit(l, from.lamp, to, from.far);
                let Some(Some(lamp)) = self.lamps.get(from.lamp as usize) else { continue };
                let density = lamp.density(o, to) * self.rays as f32 * lamp.power / self.total;
                if density <= 0.0 || pdf <= 0.0 {
                    continue;
                }
                let light = radiance * (solid.lane(l) * pass.lane(l) * FRAC_1_PI / density);
                let color = surf.color.lane(l);
                let mut place = Place { p: o, n: up, light: light * color, rare: density * to.dot(up) / pdf };
                if inside[l] {
                    let body = Body::new(color, m.sss_radius);
                    let (exit, _) = walk(&matter.world, f.item[l], MIDDLE, (p, up), &body, light, &mut Rng::new(combine(from.key, 6)));
                    // What comes out farther away is known to `Glow`.
                    let Some(e) = exit.filter(|e| !self.r.glow.is_far(f.item[l], (e.p - p).len())) else { continue };
                    (place.p, place.n) = (e.p + e.n * offset(e.p), e.n);
                    place.light = light * e.weight;
                } else if u(l, 7) < surf.through.lane(l) {
                    (place.p, place.n) = (p - up * offset(p), -up);
                }
                if place.light.max_comp() > 0.0 {
                    let ray = Ray { o, d: to, tmin: 0.0, tmax: from.far * 0.9999 };
                    sights.push(Sight { sun: self.r.lights.sun() == Some(from.lamp), seed: from.key, ..Sight::new(ray, MIDDLE) });
                    out.push(place);
                }
            }
        }
        self.r.dim(machine, &mut sights.iter_mut().collect::<Vec<_>>());
        out.iter_mut().zip(&sights).for_each(|(p, s)| p.light = p.light * s.left);
        out
    }
}

impl Place8 {
    /// One of `n` groups.
    fn new(p: &[Option<&Place>; 8], n: usize) -> Place8 {
        let v = |f: fn(&Place) -> V3| V3x8::from_lanes(|i| p[i].map_or(V3::ZERO, f));
        let rare = Fx8::from_array(from_fn(|i| p[i].map_or(0.0, |p| p.rare / n as f32)));
        Place8 { p: v(|p| p.p), n: v(|p| p.n), light: v(|p| p.light), rare }
    }
}
