//! Follows beams from a light through clear bodies and off mirrors to the
//! first rough surface they meet.
//!
//! At every interface both ways are taken, so the light behind a glass has no
//! noise from chance reflections; branches that have become faint are thinned
//! out and the survivors widened to stand in for the rest.

use super::beam::{Beam, Curve};
use crate::media::{self, offset};
use crate::path::surface::{locate, look_up, surface, Lane, Slots};
use crate::path::GROUP;
use crate::prepare::Prepared;
use em_base::hash::{combine, unit};
use em_base::{Fx8, V3x8, V3};
use em_field::Machine;
use em_geo::{Hit, Ray};
use em_scene::{Material, Slot};
use em_shade::Bsdf;
use std::array::from_fn;

/// Interfaces a beam may cross before it is given up.
const DEPTH: u32 = 24;
/// Branches with less than this share of the light they started with are
/// thinned out.
const FAINT: f32 = 0.04;
/// Beams looked up together: each needs its point and two neighbours.
const PART: usize = GROUP / 4;

/// A beam on the rough surface it ends on.
pub struct Landing {
    pub beam: Beam,
    /// Geometric normal, on the side the light comes from.
    pub n: V3,
}

/// Follow `beams`. Only those count that meet `first` before anything else.
/// `full` is the light each started with.
pub fn follow(r: &Prepared, beams: Vec<(Beam, f32)>, first: u32) -> Vec<Landing> {
    let mut f = Follower { r, first, machine: Machine::default(), next: vec![], landed: vec![] };
    let mut live = beams;
    let mut order: Vec<(u32, u32)> = vec![];
    for _ in 0..DEPTH {
        let hits: Vec<Hit> = live
            .iter()
            .map(|(b, _)| r.matter.world.hit(Ray { o: b.o, d: b.d, tmin: 0.0, tmax: f32::INFINITY }, b.s))
            .collect();
        order.clear();
        for (i, h) in hits.iter().enumerate().filter(|(_, h)| h.item != Hit::NONE) {
            let item = &r.scene.items[h.item as usize];
            let (b, _) = &mut live[i];
            b.power = b.power * between(r, b, h.t);
            if item.light.is_some() || item.no_shadow {
                step_over(b, h.t);
                f.next.push(live[i]);
            } else if b.bends > 0 || h.item == first || f.is_sheet(h) {
                order.push((r.matter.material_at(h), i as u32));
            }
        }
        order.sort_unstable();
        for same in order.chunk_by(|a, b| a.0 == b.0) {
            for part in same.chunks(PART) {
                f.meet(&r.matter.materials[part[0].0 as usize], part, &live, &hits);
            }
        }
        live = std::mem::take(&mut f.next);
        if live.is_empty() {
            break;
        }
    }
    f.landed
}

/// Share of light left after `t` in whatever fills the space.
fn between(r: &Prepared, b: &Beam, t: f32) -> V3 {
    match b.inside.owner(&r.matter).and_then(|m| m.interior) {
        Some(m) => (m.absorb + m.scatter).map(|e| (-e * t).exp()),
        None => r.scene.haze.map_or(V3::ONE, |h| media::through_haze(&h, b.o, b.d, t)),
    }
}

/// Carry on past a hit at distance `t` as if nothing were there.
fn step_over(b: &mut Beam, t: f32) {
    b.pass(t);
    b.o += b.d * offset(b.o);
}

struct Follower<'a> {
    r: &'a Prepared<'a>,
    first: u32,
    machine: Machine,
    next: Vec<(Beam, f32)>,
    landed: Vec<Landing>,
}

impl Follower<'_> {
    /// Can light pass straight through where `h` is?
    fn is_sheet(&self, h: &Hit) -> bool {
        self.r.matter.materials[self.r.matter.material_at(h) as usize].lets_light_by()
    }

    /// Beams `part` arrive on surfaces of `m`.
    fn meet(&mut self, m: &Material, part: &[(u32, u32)], live: &[(Beam, f32)], hits: &[Hit]) {
        let solid = m.drives(Slot::Clear) && !m.thin;
        let mut lanes: Vec<Lane> = Vec::with_capacity(part.len() * 3);
        let (mut sides, mut who): (Vec<[Lane; 2]>, Vec<(Beam, f32)>) = (vec![], vec![]);
        for &(_, i) in part {
            let ((mut b, full), h) = (live[i as usize], &hits[i as usize]);
            let mut l = locate(&self.r.matter, i, h, b.d, b.s, 0.0);
            if solid {
                let e = b.inside.boundary(&self.r.matter, h.item, m, l.outside);
                let Some(eta) = e.eta else {
                    b.inside = e.far;
                    step_over(&mut b, h.t);
                    self.next.push((b, full));
                    continue;
                };
                (l.eta, l.far) = (eta, e.far);
            }
            b.arrive(h.t, l.pw, l.ng);
            sides.push(beside(self.r, &b, h, i, &l));
            lanes.push(l);
            who.push((b, full));
        }
        let n = lanes.len();
        if n == 0 {
            return;
        }
        lanes.extend(sides.iter_mut().map(|s| s[0].clone()));
        lanes.extend(sides.iter_mut().map(|s| s[1].clone()));
        let slots = look_up(&self.r.matter, &mut self.machine, m, &mut lanes);
        for (g, at) in (0..n).step_by(8).enumerate() {
            let (mirror, back, across) = interface(m, &lanes, &slots, g, &who);
            for i in at..n.min(at + 8) {
                let (b, full) = who[i];
                let l = i - at;
                let near = [&lanes[i], &lanes[n + i], &lanes[2 * n + i]];
                self.split(m, b, full, near, mirror >> l & 1 == 1, back[l], across[l], slots[Slot::Opacity as usize][g].lane(l));
            }
        }
    }

    /// One beam goes its separate ways.
    #[allow(clippy::too_many_arguments)]
    fn split(&mut self, m: &Material, b: Beam, full: f32, near: [&Lane; 3], mirror: bool, back: V3, across: V3, solid: f32) {
        let l = near[0];
        if solid < 1.0 {
            // Cut-outs let the rest of the light by.
            let mut b = Beam { power: b.power * (1.0 - solid), ..b };
            b.o += b.d * offset(b.o);
            self.keep(b, full, 0);
        }
        let b = Beam { power: b.power * solid, ..b };
        if m.thin && mirror {
            let mut b = Beam { power: b.power * across, ..b };
            b.o += b.d * offset(b.o);
            return self.keep(b, full, 1);
        }
        // A sheet in front of the body this light is meant for, but not one
        // that lets light by here.
        if b.bends == 0 && l.item != self.first {
            return;
        }
        if !mirror {
            if b.bends > 0 {
                self.landed.push(Landing { beam: b, n: l.ng });
            }
            return;
        }
        let c = curve(near);
        let off = |mut b: Beam, side: f32| {
            b.o += l.ng * (offset(b.o) * side);
            b.bends += 1;
            // A bent normal can send light through the real surface.
            (b.d.dot(l.ng) * side > 0.0).then_some(b)
        };
        if let Some(b) = off(Beam { power: b.power * back, ..b }.reflect(&c), 1.0) {
            self.keep(b, full, 2);
        }
        let through = Beam { power: b.power * across, inside: l.far, ..b }.refract(&c, l.eta);
        if let Some(b) = through.and_then(|b| off(b, -1.0)) {
            self.keep(b, full, 3);
        }
    }

    /// Queue a branch, thinning out faint ones.
    fn keep(&mut self, mut b: Beam, full: f32, way: u32) {
        b.key = combine(b.key, way);
        let share = b.power.luma() / (full * FAINT);
        if share < 1.0 {
            if unit(b.key) >= share {
                return;
            }
            b.stand_in(share);
        }
        self.next.push((b, full));
    }
}

/// The same surface a small step away in two directions, for its curvature.
fn beside(r: &Prepared, b: &Beam, h: &Hit, i: u32, l: &Lane) -> [Lane; 2] {
    let size = b.dp.iter().map(|v| v.len2()).fold(0.0, f32::max).sqrt();
    let step = size.clamp(1e-3, 0.05);
    let (t0, t1) = l.ng.basis();
    let mesh = &r.matter.world.items[h.item as usize].shape.mesh;
    let [pa, pb, pc] = mesh.corners(h.tri as usize, b.s);
    let (e1, e2) = (pb - pa, pc - pa);
    let nn = e1.cross(e2);
    let k = 1.0 / nn.len2().max(1e-30);
    [t0, t1].map(|t| {
        let v = l.inv.vector(t * step);
        let near = Hit { u: h.u + v.cross(e2).dot(nn) * k, v: h.v + e1.cross(v).dot(nn) * k, ..*h };
        locate(&r.matter, i, &near, b.d, b.s, 0.0)
    })
}

/// Curvature of the shading normal from three nearby points.
fn curve([a, b, c]: [&Lane; 3]) -> Curve {
    let (u, v) = (b.pw - a.pw, c.pw - a.pw);
    let (lu, lv) = (u.len().max(1e-9), v.len().max(1e-9));
    Curve { n: a.n, tangents: [u / lu, v / lv], slopes: [(b.n - a.n) / lu, (c.n - a.n) / lv] }
}

/// Which of eight surfaces act as a mirror or window, and the shares of light
/// they send back and let across.
fn interface(m: &Material, lanes: &[Lane], slots: &Slots, g: usize, who: &[(Beam, f32)]) -> (u32, [V3; 8], [V3; 8]) {
    let at = |l: usize| (g * 8 + l).min(who.len() - 1);
    let n = V3x8::from_lanes(|l| lanes[at(l)].n);
    let wo = V3x8::from_lanes(|l| -who[at(l)].0.d);
    let eta = Fx8::from_array(from_fn(|l| lanes[at(l)].eta));
    let f = Bsdf::new(&surface(m, slots, g), n, V3x8::from_lanes(|l| lanes[at(l)].t), wo, eta);
    let (back, across) = f.mirror_shares();
    (f.is_pure_mirror().bits(), back.to_lanes(), across.to_lanes())
}
