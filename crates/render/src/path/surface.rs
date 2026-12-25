//! From hits to surface properties: geometry at the hit, nested clear bodies,
//! and the material program, up to `GROUP` points at a time.

use super::{Paths, Tracer, LANES};
use crate::bodies::Inside;
use crate::media::offset;
use crate::prepare::Prepared;
use em_base::{Fx8, Mx8, V3x8, V3};
use em_field::{Input, Machine, CHUNK};
use em_geo::Hit;
use em_scene::{Material, Slot, SLOTS};
use em_shade::Surface;
use std::array::from_fn;
use std::cell::OnceCell;

/// Outputs of a material program for a group of points.
pub(crate) type Slots = [[Fx8; CHUNK]; SLOTS];

/// One hit, in both object and world space, seen from the side the ray came from.
#[derive(Clone)]
pub(crate) struct Lane {
    pub path: u32,
    pub item: u32,
    pub tri: u32,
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
    /// Far index of refraction over near.
    pub eta: f32,
    /// The clear bodies a ray is inside of after crossing here.
    pub far: Inside,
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
    up: [Fx8; CHUNK],
}

impl Tracer<'_> {
    /// Shade hits `idx`, which all have material `mat`.
    pub(super) fn shade(&mut self, p: &mut Paths, hits: &[Hit], mat: u32, idx: &[u32], wave: u32, next: &mut Vec<u32>) {
        let r = self.r;
        let m = &r.materials[mat as usize];
        let solid = m.drives(Slot::Clear) && !m.thin;
        // Resolve boundaries between nested clear bodies first: a lower-ranked
        // surface inside a higher-ranked body does not exist optically.
        let mut lanes: Vec<Lane> = Vec::with_capacity(idx.len());
        for &id in idx {
            let i = id as usize;
            let foot = p.foot[i] + p.spread[i] * hits[i].t;
            let mut l = locate(r, id, &hits[i], p.d[i], p.s[i], foot);
            l.far = p.inside[i];
            if solid {
                let b = p.inside[i].boundary(r, l.item, m, l.outside);
                let Some(eta) = b.eta else {
                    p.inside[i] = b.far;
                    p.o[i] = l.pw + p.d[i] * offset(l.pw);
                    next.push(id);
                    continue;
                };
                (l.eta, l.far) = (eta, b.far);
            } else {
                l.eta = m.ior / p.inside[i].owner(r).map_or(1.0, |o| o.ior);
            }
            lanes.push(l);
        }
        if lanes.is_empty() {
            return;
        }
        let slots = look_up(r, &mut self.machine, m, &mut lanes);
        for (g, lanes) in lanes.chunks(LANES).enumerate() {
            self.scatter(p, m, lanes, &slots, g, wave, next);
        }
    }
}

/// Surface geometry where a ray with direction `d` and shutter time `s` hits.
/// `foot` is the radius of the ray's footprint there.
pub(crate) fn locate(r: &Prepared, path: u32, h: &Hit, d: V3, s: f32, foot: f32) -> Lane {
    let it = &r.world.items[h.item as usize];
    let mesh = &it.shape.mesh;
    let t = mesh.tri[h.tri as usize].map(|k| k as usize);
    let w = 1.0 - h.u - h.v;
    let [a, b, c] = mesh.corners(h.tri as usize, s);
    let po = a * w + b * h.u + c * h.v;
    let no = (mesh.n[t[0]] * w + mesh.n[t[1]] * h.u + mesh.n[t[2]] * h.v).norm();
    let (ua, ub, uc) = (mesh.uv[t[0]], mesh.uv[t[1]], mesh.uv[t[2]]);
    let uv = from_fn(|k| ua[k] * w + ub[k] * h.u + uc[k] * h.v);
    let (e1, e2) = (b - a, c - a);
    let (du1, dv1, du2, dv2) = (ub[0] - ua[0], ub[1] - ua[1], uc[0] - ua[0], uc[1] - ua[1]);
    let tangent = (e1 * dv2 - e2 * dv1) * (1.0f32).copysign(du1 * dv2 - du2 * dv1);
    let xf = it.at(s);
    let inv = it.inv_at(s);
    let ng = inv.normal_by_inverse(e1.cross(e2)).norm();
    let outside = ng.dot(d) < 0.0;
    let n = inv.normal_by_inverse(no).norm();
    let flip = |v: V3| if outside { v } else { -v };
    Lane {
        path,
        item: h.item,
        tri: h.tri,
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
        id: em_base::hash::unit(em_base::hash::mix32(r.scene.items[h.item as usize].id as u32)),
        facing: n.dot(d).abs(),
        eta: 1.0,
        far: Inside::AIR,
    }
}

/// Run a material's program at up to `GROUP` points on it, and bend their
/// normals by its relief.
pub(crate) fn look_up(r: &Prepared, machine: &mut Machine, m: &Material, lanes: &mut [Lane]) -> Slots {
    let pts = Points::new(lanes);
    let mut slots: Slots = from_fn(|k| [Fx8::splat(Slot::DEFAULTS[k]); CHUNK]);
    let uv: [[OnceCell<V3x8>; CHUNK]; 2] = Default::default();
    let slope = |c: usize, g: usize| *uv[c][g].get_or_init(|| uv_slope(r, lanes, g, c));
    m.program.run(
        machine,
        lanes.len().div_ceil(LANES),
        |i, g| match i {
            Input::X => pts.po[g].x,
            Input::Y => pts.po[g].y,
            Input::Z => pts.po[g].z,
            Input::Nx => pts.no[g].x,
            Input::Ny => pts.no[g].y,
            Input::Nz => pts.no[g].z,
            Input::U => pts.uv[g].0,
            Input::V => pts.uv[g].1,
            Input::Ux => slope(0, g).x,
            Input::Uy => slope(0, g).y,
            Input::Uz => slope(0, g).z,
            Input::Vx => slope(1, g).x,
            Input::Vy => slope(1, g).y,
            Input::Vz => slope(1, g).z,
            Input::Wx => pts.pw[g].x,
            Input::Wy => pts.pw[g].y,
            Input::Wz => pts.pw[g].z,
            Input::Id => pts.id[g],
            Input::Foot => pts.foot[g],
            Input::Time => Fx8::splat(r.scene.time),
            Input::Facing => pts.facing[g],
            Input::Up => pts.up[g],
            Input::Curve => curvature(r, lanes, g),
        },
        |k, g, v| {
            let (least, most) = m.slots[k].range();
            slots[m.slots[k] as usize][g] = v.clamp(least, most);
        },
    );
    if m.drives(Slot::ReliefX) {
        for (g, lanes) in lanes.chunks_mut(LANES).enumerate() {
            let grad = V3x8::new(slots[Slot::ReliefX as usize][g], slots[Slot::ReliefY as usize][g], slots[Slot::ReliefZ as usize][g]);
            let n = pts.no[g];
            let bent = (n - (grad - n * grad.dot(n))).norm().to_lanes();
            for (l, b) in lanes.iter_mut().zip(bent) {
                let n = l.inv.normal_by_inverse(b).norm();
                l.n = if l.outside { n } else { -n };
            }
        }
    }
    slots
}

/// Strongest curvature along the edges of the triangles hit, in 1/cm of
/// object space: how fast the normal turns. Positive where the shape bulges.
fn curvature(r: &Prepared, lanes: &[Lane], g: usize) -> Fx8 {
    Fx8::from_array(from_fn(|l| {
        let l = &lanes[(g * LANES + l).min(lanes.len() - 1)];
        let mesh = &r.world.items[l.item as usize].shape.mesh;
        let t = mesh.tri[l.tri as usize].map(|k| k as usize);
        [(0, 1), (1, 2), (2, 0)].into_iter().fold(0.0f32, |most, (a, b)| {
            let (a, b) = (t[a], t[b]);
            let e = mesh.p[b] - mesh.p[a];
            let k = (mesh.n[b] - mesh.n[a]).dot(e) / e.len2().max(1e-12);
            if k.abs() > most.abs() { k } else { most }
        })
    }))
}

/// Object-space gradient of surface coordinate `c`. Worked out on demand:
/// only patterns that follow the surface coordinates ask for it.
fn uv_slope(r: &Prepared, lanes: &[Lane], g: usize, c: usize) -> V3x8 {
    V3x8::from_lanes(|l| {
        let l = &lanes[(g * LANES + l).min(lanes.len() - 1)];
        let mesh = &r.world.items[l.item as usize].shape.mesh;
        let t = mesh.tri[l.tri as usize].map(|k| k as usize);
        let (e1, e2) = (mesh.p[t[1]] - mesh.p[t[0]], mesh.p[t[2]] - mesh.p[t[0]]);
        let (d1, d2) = (mesh.uv[t[1]][c] - mesh.uv[t[0]][c], mesh.uv[t[2]][c] - mesh.uv[t[0]][c]);
        let n = e1.cross(e2);
        (e2.cross(n) * d1 + n.cross(e1) * d2) / n.len2().max(1e-20)
    })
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
            up: s(|l| if l.outside { l.n.y } else { -l.n.y }),
        }
    }
}

/// Inputs of the surface model for group `g` of a look-up.
pub(crate) fn surface(m: &Material, slots: &Slots, g: usize) -> Surface {
    let slot = |s: Slot| slots[s as usize][g];
    Surface {
        color: V3x8::new(slot(Slot::ColorR), slot(Slot::ColorG), slot(Slot::ColorB)),
        rough: slot(Slot::Rough),
        body_rough: slot(Slot::Rough),
        haze: slot(Slot::Haze),
        metal: slot(Slot::Metal),
        rim: V3x8::splat(m.rim),
        spec: slot(Slot::Spec),
        aniso: slot(Slot::Aniso),
        coat: slot(Slot::Coat),
        coat_rough: slot(Slot::CoatRough),
        sheen: slot(Slot::Sheen),
        clear: slot(Slot::Clear),
        through: slot(Slot::Through),
        film: slot(Slot::Film),
        thin: Mx8::splat(m.thin),
    }
}
