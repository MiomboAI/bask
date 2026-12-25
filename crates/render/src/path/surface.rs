//! From hits to surface properties: geometry at the hit, nested clear bodies,
//! and the material program, up to `GROUP` points at a time.

use super::{Paths, Tracer, LANES, NOWHERE};
use crate::media::offset;
use em_base::{Fx8, V3x8, V3};
use em_field::{Input, CHUNK};
use em_geo::Hit;
use em_scene::{Slot, SLOTS};
use std::array::from_fn;

/// Outputs of a material program for a group of points.
pub(super) type Slots = [[Fx8; CHUNK]; SLOTS];

/// One hit, in both object and world space, seen from the viewer's side.
pub(super) struct Lane {
    pub path: u32,
    pub item: u32,
    /// The ray arrived from outside the object.
    pub outside: bool,
    pub po: V3,
    pub no: V3,
    pub uv: [f32; 2],
    pub pw: V3,
    /// Geometric and shading normals, facing the viewer.
    pub ng: V3,
    pub n: V3,
    pub t: V3,
    pub inv: em_base::Xf,
    pub foot: f32,
    pub foot_o: f32,
    pub id: f32,
    pub facing: f32,
    pub eta: f32,
}

/// Geometry of up to `GROUP` hits that share a material.
struct Points {
    po: [V3x8; CHUNK],
    no: [V3x8; CHUNK],
    uv: [(Fx8, Fx8); CHUNK],
    pw: [V3x8; CHUNK],
    foot: [Fx8; CHUNK],
    id: [Fx8; CHUNK],
    facing: [Fx8; CHUNK],
}

impl Tracer<'_> {
    /// Shade hits `idx`, which all have material `mat`.
    pub(super) fn shade(&mut self, p: &mut Paths, hits: &[Hit], mat: u32, idx: &[u32], wave: u32, next: &mut Vec<u32>) {
        let r = self.r;
        let m = &r.materials[mat as usize];
        let clear = m.drives(Slot::Clear);
        // Resolve boundaries between nested clear bodies first: a lower-ranked
        // surface inside a higher-ranked body does not exist optically.
        let mut lanes: Vec<Lane> = Vec::with_capacity(idx.len());
        for &id in idx {
            let i = id as usize;
            let mut l = self.locate(p, id, &hits[i]);
            if clear && !m.thin {
                let item = hits[i].item;
                let mut rest = p.inside[i];
                rest.iter_mut().filter(|e| **e == item).for_each(|e| *e = NOWHERE);
                let other = self.owner(&rest);
                if other.is_some_and(|o| o.rank > m.rank) {
                    p.inside[i] = if l.outside { with(rest, item) } else { rest };
                    p.o[i] = l.pw + p.d[i] * offset(l.pw);
                    next.push(id);
                    continue;
                }
                let around = other.map_or(1.0, |o| o.ior);
                l.eta = if l.outside { m.ior / around } else { around / m.ior };
            } else {
                l.eta = m.ior / self.owner(&p.inside[i]).map_or(1.0, |o| o.ior);
            }
            lanes.push(l);
        }
        if lanes.is_empty() {
            return;
        }

        let pts = Points::new(&lanes);
        let groups = lanes.len().div_ceil(LANES);
        let mut slots: Slots = from_fn(|k| [Fx8::splat(Slot::DEFAULTS[k]); CHUNK]);
        m.program.run(
            &mut self.machine,
            groups,
            |i, g| match i {
                Input::X => pts.po[g].x,
                Input::Y => pts.po[g].y,
                Input::Z => pts.po[g].z,
                Input::Nx => pts.no[g].x,
                Input::Ny => pts.no[g].y,
                Input::Nz => pts.no[g].z,
                Input::U => pts.uv[g].0,
                Input::V => pts.uv[g].1,
                Input::Wx => pts.pw[g].x,
                Input::Wy => pts.pw[g].y,
                Input::Wz => pts.pw[g].z,
                Input::Id => pts.id[g],
                Input::Foot => pts.foot[g],
                Input::Time => Fx8::splat(r.scene.time),
                Input::Facing => pts.facing[g],
            },
            |k, g, v| slots[m.slots[k] as usize][g] = v,
        );
        let relief = m.drives(Slot::ReliefX);
        for (g, lanes) in lanes.chunks_mut(LANES).enumerate() {
            if relief {
                let grad = V3x8::new(slots[Slot::ReliefX as usize][g], slots[Slot::ReliefY as usize][g], slots[Slot::ReliefZ as usize][g]);
                let n = pts.no[g];
                let bent = (n - (grad - n * grad.dot(n))).norm().to_lanes();
                for (l, b) in lanes.iter_mut().zip(bent) {
                    let n = l.inv.normal_by_inverse(b).norm();
                    l.n = if l.outside { n } else { -n };
                }
            }
            self.scatter(p, m, lanes, &slots, g, wave, next);
        }
    }

    /// Surface geometry at a hit.
    fn locate(&self, p: &Paths, id: u32, h: &Hit) -> Lane {
        let i = id as usize;
        let it = &self.r.world.items[h.item as usize];
        let mesh = &it.shape.mesh;
        let t = mesh.tri[h.tri as usize].map(|k| k as usize);
        let w = 1.0 - h.u - h.v;
        let (a, b, c) = (mesh.p[t[0]], mesh.p[t[1]], mesh.p[t[2]]);
        let po = a * w + b * h.u + c * h.v;
        let no = (mesh.n[t[0]] * w + mesh.n[t[1]] * h.u + mesh.n[t[2]] * h.v).norm();
        let (ua, ub, uc) = (mesh.uv[t[0]], mesh.uv[t[1]], mesh.uv[t[2]]);
        let uv = from_fn(|k| ua[k] * w + ub[k] * h.u + uc[k] * h.v);
        let (e1, e2) = (b - a, c - a);
        let (du1, dv1, du2, dv2) = (ub[0] - ua[0], ub[1] - ua[1], uc[0] - ua[0], uc[1] - ua[1]);
        let tangent = (e1 * dv2 - e2 * dv1) * (1.0f32).copysign(du1 * dv2 - du2 * dv1);
        let xf = it.at(p.s[i]);
        let inv = it.inv_at(p.s[i]);
        let ng = inv.normal_by_inverse(e1.cross(e2)).norm();
        let outside = ng.dot(p.d[i]) < 0.0;
        let n = inv.normal_by_inverse(no).norm();
        let flip = |v: V3| if outside { v } else { -v };
        let foot = p.foot[i] + p.spread[i] * h.t;
        Lane {
            path: id,
            item: h.item,
            outside,
            po,
            no,
            uv,
            pw: xf.point(po),
            ng: flip(ng),
            n: flip(n),
            t: xf.vector(tangent),
            inv,
            foot,
            foot_o: foot / xf.mean_scale().max(1e-9),
            id: em_base::hash::unit(em_base::hash::mix32(self.r.scene.items[h.item as usize].id as u32)),
            facing: n.dot(p.d[i]).abs(),
            eta: 1.0,
        }
    }
}

impl Points {
    fn new(lanes: &[Lane]) -> Points {
        let n = lanes.len();
        let at = |g: usize, l: usize| &lanes[(g * LANES + l).min(n - 1)];
        let v = |f: fn(&Lane) -> V3| from_fn(|g| V3x8::from_lanes(|l| f(at(g, l))));
        let s = |f: fn(&Lane) -> f32| from_fn(|g| Fx8::from_array(from_fn(|l| f(at(g, l)))));
        let (u, w): ([Fx8; CHUNK], [Fx8; CHUNK]) = (s(|l| l.uv[0]), s(|l| l.uv[1]));
        Points {
            po: v(|l| l.po),
            no: v(|l| l.no),
            uv: from_fn(|g| (u[g], w[g])),
            pw: v(|l| l.pw),
            foot: s(|l| l.foot_o),
            id: s(|l| l.id),
            facing: s(|l| l.facing),
        }
    }
}

/// Add a body to the set a path is inside of.
pub(super) fn with(mut set: [u32; 4], item: u32) -> [u32; 4] {
    if let Some(e) = set.iter_mut().find(|e| **e == NOWHERE) {
        *e = item;
    }
    set
}
