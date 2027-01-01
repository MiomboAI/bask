//! Light that comes to places from all around: from the sky, from what glows,
//! and from other surfaces. Every place looks for it once.

use super::eye::Eye;
use super::lamps::{self, Shadows, Which};
use super::meet::Bunch;
use super::pattern::{numbers, SIDE};
use super::places::{for_all, Pair, Places, NARROW, STEP};
use super::sides::Sides;
use super::smooth::{company, smooth, Sites, TWICE};
use super::table::{Lines, Table};
use super::MIDDLE;
use crate::bodies::Inside;
use crate::camera::Projection;
use crate::frame::Settings;
use crate::media::offsets;
use crate::prepare::Prepared;
use em_base::sampler::{cosine, plain};
use em_base::{par, Fx8, Ix8, Mx8, V3x8, LANES, V3};
use em_field::Machine;
use em_geo::{Hit, Rays};
use em_shade::microfacet;
use std::array::from_fn;

/// Every fourth of a line looks about the same way: these rays run side by side.
const APART: usize = SIDE;
/// How far from a place others count for what it gets.
pub const REACH: usize = TWICE.len() / 2 * APART;
/// Footprints of these rays grow by this much per cm: nobody asks for detail.
const SPREAD: f32 = 0.15;
/// Lines that are worked out together.
const LINES: usize = 2;
/// What lies as near as this share of the way to the eye gets about the same light as the
/// place from which it is seen.
const NEAR: f32 = 0.2;
/// Nothing sends on more of its light than this.
const MOST: f32 = 0.95;
/// Of surfaces that are not in the picture so many look around too, and so many together.
const HIDDEN: usize = 512;
const TOGETHER: usize = 128;

/// Looks of which a mean by `TWICE` consists if none of them is left out.
const EACH: f32 = 40.0;
/// Looks that what is usual counts as much as.
const USUAL: f32 = 4.0;

/// Times that light goes on from place to place after it has been taken for the same
/// everywhere.
const TIMES: usize = 3;
/// No place: what a ray has met is not in the picture.
const NOWHERE: u32 = u32::MAX;

/// What is kept of a ray, in this order: the light that it brings, and the share that it
/// would bring of what gets there from all around; whether that is what the place has from
/// which it comes, or rather what is usual for surfaces with a normal as it is there.
type Found = Table<10>;

/// What a surface sends along a ray that has met it.
#[derive(Clone, Copy)]
struct Sent {
    /// All but what it has from all around, and the share that it sends on of that.
    light: V3,
    on: V3,
    /// Where it is, a little before it, and its normal there.
    p: V3,
    n: V3,
}

/// The same with where it goes: to a surface that faces this side.
#[derive(Clone, Copy)]
struct Brought {
    side: usize,
    light: V3,
    on: V3,
    /// What it comes from is a place, or something else that faces some side.
    from: Result<u32, usize>,
}

/// What a ray has come to.
#[derive(Clone, Copy)]
enum End {
    /// Lamps and windows have been asked already.
    Told,
    Sky(V3),
    Place(usize, usize),
    Thing,
}

/// Look around once from every place and add what comes from there to the light of
/// all.
pub fn add(r: &Prepared, set: &Settings, eye: &Eye, seen: &Projection, all: &mut Places) {
    let g = all.g;
    let mut found: Found = Table::new(g, [0.0; 10]);
    let mut met = vec![NOWHERE; g.w * g.h];
    let thin = r.scene.items.iter().map(|i| i.materials.iter().any(|m| m.lets_light_through())).collect();
    let from = Around { r, set, eye, seen, all, thin };
    let parts: Vec<_> = found.parts(LINES).into_iter().zip(met.chunks_mut(g.w * LINES)).collect();
    let look = |k: usize, (mut out, met): (Lines<10>, &mut [u32])| {
        let (mut m, mut hidden) = (Machine::default(), vec![]);
        met.chunks_mut(g.w).enumerate().for_each(|(j, met)| from.look(&mut m, k * LINES + j, &mut out, j, met, &mut hidden));
        hidden
    };
    let hidden = if g.w * g.h < 2048 || par::threads() <= 1 {
        parts.into_iter().enumerate().map(|(k, p)| look(k, p)).collect()
    } else {
        par::map_into(parts, look)
    };
    let hidden = hidden.concat();
    let hidden: Vec<(V3, V3)> = hidden.iter().step_by(hidden.len().div_ceil(HIDDEN).max(1)).copied().collect();
    let again = |k: usize| {
        let first = k * TOGETHER;
        from.again(first, &hidden[first..(first + TOGETHER).min(hidden.len())])
    };
    let chunks = hidden.len().div_ceil(TOGETHER);
    let brought = if chunks <= 1 || par::threads() <= 1 {
        (0..chunks).map(again).collect()
    } else {
        par::map(chunks, again)
    };
    let brought = brought.concat();
    // Rays that have met nobody who is known count themselves instead.
    let links = |x: usize, y: usize| -> [(usize, usize); LANES] {
        from_fn(|l| match met.get(y * g.w + x + l) {
            Some(i) if x + l < g.w && *i != NOWHERE => (*i as usize % g.w, *i as usize / g.w),
            _ => (x + l, y),
        })
    };
    for_all(&mut found, |out, x, j, y| {
        let at = links(x, y);
        let known = Mx8::from_bits((0..LANES).fold(0, |m, l| m | ((at[l] != (x + l, y)) as u32) << l));
        if known.any() {
            let ((sent, on), zero) = (all.sent(&at), Fx8::zero());
            let there = [sent.x, sent.y, sent.z, on.x, on.y, on.z, Fx8::one(), zero, zero, zero];
            let own = out.along(x, j);
            out.put_along(x, j, from_fn(|k| known.select(there[k], own[k])));
        }
    });
    let mut usual = Sides::same(everywhere(&found, all, &brought));
    let mut around: Table<3> = Table::new(g, usual.0[0].to_array());
    for _ in 0..TIMES {
        usual = unseen(&brought, &around, &usual);
        let mut brought: Table<3> = Table::new(g, [0.0; 3]);
        for_all(&mut brought, |out, x, j, y| {
            let ([a, b, c, on_a, on_b, on_c, same, nx, ny, nz], [r, g, b_]) = (found.along(x as isize, y), around.each(&links(x, y)));
            let there = V3x8::mix(usual.at(V3x8::new(nx, ny, nz)), V3x8::new(r, g, b_), same);
            let light = V3x8::new(a, b, c) + V3x8::new(on_a, on_b, on_c) * there;
            out.put_along(x, j, [light.x, light.y, light.z]);
        });
        around = smooth(&all.sites, &smooth(&all.sites, &brought, &TWICE, 1, None), &TWICE, APART, None);
    }
    all.usual = usual;
    let sites = &all.sites;
    // A small thing has too few places for a mean without grain.
    let mixed = all.simple.others();
    let company = company(sites, &TWICE, &mixed);
    for_all(&mut around, |around, x, j, y| {
        if mixed.at(x, y) {
            let ([few], [r, g, b]) = (company.along(x as isize, y), around.along(x, j));
            let (looks, others) = (few * EACH, few.inv() * USUAL);
            let usual = usual.at(Sites::of(sites.along(x as isize, y)).n);
            let c = V3x8::mix(V3x8::new(r, g, b), usual, others / (looks + others).max(Fx8::splat(1e-6)));
            around.put_along(x, j, [c.x, c.y, c.z]);
        }
    });
    for_all(&mut all.light, |light, x, j, y| {
        let [r, g, b] = around.along(x as isize, y);
        let (c, own) = (V3x8::new(r, g, b), Pair::of(light.along(x, j)));
        // Gloss that shows things gets this by looking for it.
        let wide = Sites::of(sites.along(x as isize, y)).width().ge(Fx8::splat(NARROW));
        light.put_along(x, j, Pair { body: own.body + c, gloss: own.gloss + V3x8::select(wide, c, V3x8::zero()) }.columns());
    });
    all.around = around;
}

/// Light from all around if every surface got the same: those that are not in the picture,
/// or else places.
fn everywhere(found: &Found, all: &Places, brought: &[Brought]) -> V3 {
    let (g, mut sum, mut count) = (all.g, [0.0; 6], 0.0);
    for (y, x) in (0..g.h).flat_map(|y| (0..g.w).step_by(LANES).map(move |x| (y, x))) {
        let some = Sites::of(all.sites.along(x as isize, y)).some();
        for (s, v) in sum.iter_mut().zip(found.along(x as isize, y)) {
            *s += some.select(v, Fx8::zero()).sum();
        }
        count += some.each().count() as f32;
    }
    if brought.len() >= TOGETHER {
        let whole = brought.iter().fold((V3::ZERO, V3::ZERO), |(light, on), b| (light + b.light, on + b.on));
        (sum, count) = ([whole.0.x, whole.0.y, whole.0.z, whole.1.x, whole.1.y, whole.1.z], brought.len() as f32);
    }
    let [a, b, c, on_a, on_b, on_c] = sum.map(|s| s / f32::max(count, 1.0));
    let again = |light: f32, on: f32| light / (1.0 - on).max(0.1);
    V3::new(again(a, on_a), again(b, on_b), again(c, on_c))
}

/// Light from all around at surfaces that are not in the picture, by the side that they
/// face: what has been `brought` to some of them, if places have `around` and others what
/// was usual `before`. Where few tell of a side it is rather the same as for all.
fn unseen(brought: &[Brought], around: &Table<3>, before: &Sides) -> Sides {
    const FEW: f32 = 4.0;
    let mut sums = [(V3::ZERO, 0.0); 6];
    for b in brought {
        let there = match b.from {
            Ok(i) => {
                let [r, g, b] = around.one(i as usize % around.g.w, i as usize / around.g.w);
                V3::new(r, g, b)
            }
            Err(side) => before.0[side],
        };
        let s = &mut sums[b.side];
        *s = (s.0 + b.light + b.on * there, s.1 + 1.0);
    }
    if brought.is_empty() {
        return *before;
    }
    let mean = sums.iter().fold(V3::ZERO, |all, s| all + s.0) * (1.0 / brought.len() as f32);
    Sides(sums.map(|(light, n)| (light + mean * FEW) * (1.0 / (n + FEW))))
}

struct Around<'a> {
    r: &'a Prepared<'a>,
    set: &'a Settings,
    eye: &'a Eye<'a>,
    seen: &'a Projection,
    all: &'a Places,
    /// Items that light gets through: they look for it on both sides.
    thin: Vec<bool>,
}

impl Around<'_> {
    /// One ray from each place of line `y`: what it brings goes into line `j` of `out`, or
    /// into `met` which place it has come to. Some of what they meet that no place shows
    /// goes into `hidden`, with its normal.
    fn look(&self, machine: &mut Machine, y: usize, out: &mut Lines<10>, j: usize, met: &mut [u32], hidden: &mut Vec<(V3, V3)>) {
        let g = self.all.g;
        let mut rays = Bunch::default();
        let mut from: Vec<u32> = vec![];
        for start in (0..g.w).step_by(APART * LANES) {
            for phase in 0..APART {
                let x = |l: usize| start + phase + l * APART;
                let site = Sites::of(self.all.sites.each(&from_fn(|l| (x(l).min(g.w), y))));
                let lanes = site.some();
                if !lanes.any() {
                    continue;
                }
                let (d, lanes, o) = self.directions(&site, numbers(|l| (x(l), y), 1), lanes);
                let (hits, ends) = self.ends(o, d, lanes);
                for l in lanes.each() {
                    match ends[l] {
                        End::Told => (),
                        End::Sky(c) => out.put_one((x(l), j), [c.x, c.y, c.z, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
                        End::Place(at, line) => met[x(l)] = (line * g.w + at) as u32,
                        End::Thing => {
                            rays.push(o.lane(l), d.lane(l), 0.0, Inside::AIR);
                            rays.hit.push(hits[l]);
                            from.push(x(l) as u32);
                        }
                    }
                }
            }
        }
        let sent = self.sent(machine, &rays, |i| numbers(|l| (from[i[l] as usize] as usize, y), 2));
        for (i, (s, x)) in sent.iter().zip(&from).enumerate() {
            // How far has it come, against how far off all this is?
            let far = rays.hit[i].t / ((s.p - self.eye.at).len() * NEAR);
            out.put_one((*x as usize, j), [s.light.x, s.light.y, s.light.z, s.on.x, s.on.y, s.on.z, 1.0 / (far * far + 1.0), s.n.x, s.n.y, s.n.z]);
        }
        // What stands outside has all of its light, and would tell wrong of a room.
        hidden.extend(sent.iter().skip(y % SIDE).step_by(SIDE).filter(|s| s.on != V3::ZERO).map(|s| (s.p, s.n)));
    }

    /// One ray from each of some surfaces that are not in the picture, `first` being the
    /// number of the first of them.
    fn again(&self, first: usize, from: &[(V3, V3)]) -> Vec<Brought> {
        let nothing = |n: &V3| Brought { side: Sides::of(*n), light: V3::ZERO, on: V3::ZERO, from: Err(0) };
        let mut all: Vec<Brought> = from.iter().map(|(_, n)| nothing(n)).collect();
        let (mut rays, mut of) = (Bunch::default(), vec![]);
        let number = |i: [usize; LANES]| Ix8::from_array(i.map(|i| (first + i) as i32));
        for k in (0..from.len()).step_by(LANES) {
            let of_all = |l: usize| from[(k + l).min(from.len() - 1)];
            let (o, n) = (V3x8::from_lanes(|l| of_all(l).0), V3x8::from_lanes(|l| of_all(l).1));
            let [u, v, _] = plain(number(from_fn(|l| k + l)), 12);
            let ((t, b), d) = (n.basis(), cosine(u, v));
            let d = t * d.x + b * d.y + n * d.z;
            let lanes = Mx8::first(from.len() - k);
            let (hits, ends) = self.ends(o, d, lanes);
            for l in lanes.each() {
                let to = &mut all[k + l];
                match ends[l] {
                    End::Told => (),
                    End::Sky(c) => to.light = c,
                    End::Place(x, y) => {
                        let (sent, on) = self.all.sent(&[(x, y); LANES]);
                        *to = Brought { light: sent.lane(0), on: on.lane(0), from: Ok((y * self.all.g.w + x) as u32), ..*to };
                    }
                    End::Thing => {
                        rays.push(o.lane(l), d.lane(l), 0.0, Inside::AIR);
                        rays.hit.push(hits[l]);
                        of.push(k + l);
                    }
                }
            }
        }
        let sent = self.sent(&mut Machine::default(), &rays, |i| plain(number(i.map(|i| of[i as usize])), 13));
        for (s, of) in sent.iter().zip(&of) {
            all[*of] = Brought { light: s.light, on: s.on, from: Err(Sides::of(s.n)), ..all[*of] };
        }
        all
    }

    /// What rays from the points `o` along `d` have met, and what that is.
    fn ends(&self, o: V3x8, d: V3x8, lanes: Mx8) -> ([Hit; LANES], [End; LANES]) {
        let r = self.r;
        let eight = Rays { o, d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) }.only(lanes);
        let hits = r.matter.meet(eight, Fx8::splat(MIDDLE));
        let sky = r.lights.glance(d);
        // What is in the picture has its light already.
        let known = self.known(&hits, o + d * Fx8::from_array(hits.map(|h| h.t)));
        let end = |l: usize| {
            let nothing = hits[l].item == Hit::NONE;
            if !lanes.has(l) || r.lights.lead_out(o.lane(l), d.lane(l), if nothing { f32::INFINITY } else { hits[l].t }) {
                End::Told
            } else if nothing {
                End::Sky(sky.lane(l))
            } else if r.scene.items[hits[l].item as usize].light.is_some() {
                End::Told
            } else {
                known[l].map_or(End::Thing, |(x, y)| End::Place(x, y))
            }
        };
        (hits, from_fn(end))
    }

    /// What surfaces send where rays have met them; `numbers` are three of each ray.
    fn sent(&self, machine: &mut Machine, rays: &Bunch, numbers: impl Fn(&[u32; LANES]) -> [Fx8; 3]) -> Vec<Sent> {
        let (r, lamps) = (self.r, &self.all.lamps);
        let mut all = vec![Sent { light: V3::ZERO, on: V3::ZERO, p: V3::ZERO, n: V3::ZERO }; rays.len()];
        let mut shadows = Shadows::default();
        rays.meet(r, machine, SPREAD, |m| {
            let there = m.solid();
            let (body, gloss) = m.bsdf.albedo();
            let whole = body + gloss;
            // For all but what is seen itself, gloss is as good as a body.
            let dull = Pair { body: whole, gloss: V3x8::zero() };
            let mut on = whole.min(V3x8::gray(Fx8::splat(MOST)));
            let mut light = m.glow().unwrap_or(V3x8::zero());
            if let Some(sky) = &self.all.sky {
                let outside = Mx8::from_bits((0..LANES).fold(0, |all, l| all | (self.is_outside(rays.o[m.idx[l] as usize]) as u32) << l));
                if outside.any() {
                    light = V3x8::select(outside, light + on * sky.at(m.faces.n), light);
                    on = V3x8::select(outside, V3x8::zero(), on);
                }
            }
            let u = numbers(&m.idx);
            if lamps.any(Which::Both) {
                let s = lamps.shine(r, m, &dull, Which::Both, Some(u[0]));
                let all = whole * s.all.body;
                shadows.ask(m, there, &lamps.at_each(r, &s.lamp, m.faces.at.p, (u[1], u[2])), [s.sent * all.luma(), V3x8::zero()]);
            }
            if lamps.many {
                let look = lamps::at_any(r, m, u);
                shadows.ask(m, there, &look, [whole * lamps::shone(m, &look, &dull).body, V3x8::zero()]);
            }
            if r.lights.sun().is_some() {
                let look = lamps::at_sun(r, m, (u[1], u[2]));
                shadows.ask(m, there, &look, [whole * lamps::shone(m, &look, &dull).body, V3x8::zero()]);
            }
            let (p, n) = (m.faces.at.p + m.faces.ng * offsets(m.faces.at.p), m.faces.n);
            there.each().for_each(|l| all[m.idx[l] as usize] = Sent { light: light.lane(l), on: on.lane(l), p: p.lane(l), n: n.lane(l) });
        });
        shadows.resolve(r, machine, |i, light, left| all[i as usize].light += light[0] * left);
        all
    }

    /// Where to look, and from where: all around for the sake of a body, into the lobe
    /// of what is nothing but gloss.
    fn directions(&self, site: &Sites, [side, u, v]: [Fx8; 3], lanes: Mx8) -> (V3x8, Mx8, V3x8) {
        let item = site.item.to_array();
        let thin = Mx8::from_bits(lanes.each().fold(0, |m, l| m | (self.thin[item[l] as usize] as u32) << l));
        let shiny = site.bare();
        let out = V3x8::select(thin & !shiny & side.lt(Fx8::splat(0.5)), -site.n, site.n);
        let from = site.p + out * offsets(site.p);
        let (t, b) = site.n.basis();
        let world = |v: V3x8| t * v.x + b * v.y + site.n * v.z;
        let around = cosine(u, v);
        let body = t * around.x + b * around.y + out * around.z;
        if !(shiny & lanes).any() {
            return (body, lanes, from);
        }
        let wo = (V3x8::splat(self.eye.at) - site.p).norm();
        let wo = V3x8::new(wo.dot(t), wo.dot(b), wo.dot(site.n).max(Fx8::splat(1e-3)));
        let width = site.width().max(Fx8::splat(1e-3));
        let h = microfacet::sample(wo, width, width, u, v);
        let d = h * (wo.dot(h) * 2.0) - wo;
        (V3x8::select(shiny, world(d).norm(), body), lanes & (!shiny | d.z.gt(Fx8::zero())), from)
    }

    /// Is a point seen through a window?
    fn is_outside(&self, p: V3) -> bool {
        let way = p - self.eye.at;
        let far = way.len();
        self.r.lights.lead_out(self.eye.at, way / far, far)
    }

    /// The places at which points on things are seen, if they are.
    fn known(&self, hits: &[Hit; LANES], p: V3x8) -> [Option<(usize, usize)>; LANES] {
        let (front, x, y) = self.seen.eight(p);
        let (x, y, g) = (x.to_array(), y.to_array(), self.all.g);
        from_fn(|l| {
            let (w, h) = (self.set.w as f32, self.set.h as f32);
            let inside = front.has(l) && (0.0..w).contains(&x[l]) && (0.0..h).contains(&y[l]) && hits[l].item != Hit::NONE;
            let near = |v: f32, n: usize| ((v / STEP as f32 + 0.25) as usize).min(n - 1);
            let at = inside.then(|| (near(x[l], g.w), near(y[l], g.h)))?;
            let [px, py, pz, item, ..] = self.all.sites.one(at.0, at.1);
            let p = p.lane(l);
            let near = (V3::new(px, py, pz) - p).len() < 0.02 * hits[l].t + 0.01 * (p - self.eye.at).len();
            (item == hits[l].item as f32 && near).then_some(at)
        })
    }
}
