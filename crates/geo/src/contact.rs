//! From ray hits to the geometry that shading needs, eight at a time.

use crate::mesh::Mesh;
use crate::world::{Hit, World};
use em_base::simd::{columns8, Normals8, LANES};
use em_base::{Fx8, V3x8, Xf8, V3};
use std::array::from_fn;

/// Position, u, normal and v of a vertex: one row that loads in one go.
pub(crate) type Vertex = [f32; 8];

pub(crate) fn vertices(m: &Mesh) -> Vec<Vertex> {
    let row = |((p, n), uv): ((&V3, &V3), &[f32; 2])| [p.x, p.y, p.z, uv[0], n.x, n.y, n.z, uv[1]];
    m.p.iter().zip(&m.n).zip(&m.uv).map(row).collect()
}

/// Where eight rays met surfaces.
pub struct Contact {
    /// Object-space position and unit shading normal.
    pub po: V3x8,
    pub no: V3x8,
    /// Surface coordinates.
    pub u: Fx8,
    pub v: Fx8,
    /// World position.
    pub p: V3x8,
    /// Unit world normals pointing out of the object: of the flat triangle,
    /// and interpolated between its corners.
    pub ng: V3x8,
    pub n: V3x8,
    /// World direction in which u grows; its length means nothing.
    pub t: V3x8,
    /// Typical length of an object unit in the world.
    pub scale: Fx8,
    normals: Normals8,
}

impl Contact {
    /// World direction of an object-space normal, unit length.
    #[inline(always)]
    pub fn normal(&self, n: V3x8) -> V3x8 {
        self.normals.apply(n)
    }
}

impl World {
    /// Geometry at eight hits, each at its own shutter time. Every lane must
    /// hold a real hit.
    #[inline(always)]
    pub fn contact(&self, hits: [&Hit; LANES], s: Fx8) -> Contact {
        let items = hits.map(|h| &self.items[h.item as usize]);
        let tri: [[u32; 3]; LANES] = from_fn(|l| items[l].shape.mesh.tri[hits[l].tri as usize]);
        // Corners, moved along when the mesh deforms.
        let deforms = items.iter().any(|i| !i.shape.mesh.motion.is_empty());
        let corner = |k: usize| {
            let [x, y, z, u, nx, ny, nz, v] = columns8(from_fn(|l| &items[l].shape.vertices[tri[l][k] as usize]));
            let mut p = V3x8::new(x, y, z);
            if deforms {
                let travel = |l: usize| items[l].shape.mesh.motion.get(tri[l][k] as usize).copied();
                p = p.madd(V3x8::from_lanes(|l| travel(l).unwrap_or(V3::ZERO)), s);
            }
            (p, V3x8::new(nx, ny, nz), u, v)
        };
        let ((pa, na, ua, va), (pb, nb, ub, vb), (pc, nc, uc, vc)) = (corner(0), corner(1), corner(2));
        let b = Fx8::from_array(from_fn(|l| hits[l].u));
        let c = Fx8::from_array(from_fn(|l| hits[l].v));
        let a = Fx8::one() - b - c;
        let blend = |x: Fx8, y: Fx8, z: Fx8| x.mul_add(a, y.mul_add(b, z * c));
        let po = pa * a + pb * b + pc * c;
        let no = (na * a + nb * b + nc * c).norm();
        let (e1, e2) = (pb - pa, pc - pa);
        let (du1, dv1, du2, dv2) = (ub - ua, vb - va, uc - ua, vc - va);
        let tangent = (e1 * dv2 - e2 * dv1) * Fx8::one().copysign(du1 * dv2 - du2 * dv1);

        let mut xf = Xf8::load(items.map(|i| &i.xf[0]));
        if items.iter().any(|i| i.moving) {
            xf = Xf8::mix(&xf, &Xf8::load(items.map(|i| &i.xf[1])), s);
        }
        let normals = xf.normals();
        Contact {
            po,
            no,
            u: blend(ua, ub, uc),
            v: blend(va, vb, vc),
            p: xf.point(po),
            ng: normals.apply(e1.cross(e2)),
            n: normals.apply(no),
            t: xf.vector(tangent),
            scale: Fx8::from_array(items.map(|i| i.scale)),
            normals,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{shapes, Hit, Placed, Ray, Shape, World};
    use em_base::{hash::Rng, v3, Fx8, Xf, V3};
    use std::sync::Arc;

    /// Every lane reports the point its ray hit and normals that belong to
    /// the surface there, for still, moving and deforming objects alike.
    #[test]
    fn contacts_lie_where_rays_hit() {
        let ball = shapes::sphere(1.0, 48);
        let mut swell = ball.clone();
        swell.motion = ball.p.iter().map(|&p| p * 0.5).collect();
        let shapes = [Arc::new(Shape::new(ball)), Arc::new(Shape::new(swell))];
        let at = |i: usize| v3(i as f32 * 4.0 - 6.0, 0.0, 0.0);
        let turn = Xf::rotate(V3::Y, 0.4) * Xf::scale(V3::splat(1.3));
        let items = (0..4)
            .map(|i| {
                let open = Xf::translate(at(i)) * turn;
                let close = if i > 1 { Xf::translate(at(i) + V3::Y) * turn } else { open };
                Placed::new(shapes[i % 2].clone(), open, close)
            })
            .collect();
        let w = World::new(items);
        let mut r = Rng::new(4);
        let mut found = vec![];
        while found.len() < 800 {
            let (o, s) = (v3(r.range(-8.0, 8.0), r.range(-3.0, 3.0), 9.0), r.f());
            let to = at(r.u32() as usize % 4) + v3(r.range(-1.0, 1.0), r.range(-1.0, 1.0), 0.0);
            let d = (to - o).norm();
            let h = w.hit(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, s);
            if h.item != Hit::NONE {
                found.push((h, s, o + d * h.t));
            }
        }
        for g in found.chunks_exact(8) {
            let c = w.contact(std::array::from_fn(|l| &g[l].0), Fx8::from_array(std::array::from_fn(|l| g[l].1)));
            for (l, (h, s, p)) in g.iter().enumerate() {
                assert!((c.p.lane(l) - *p).len() < 1e-3);
                let out = (*p - at(h.item as usize) - V3::Y * if h.item > 1 { *s } else { 0.0 }).norm();
                assert!(c.n.lane(l).dot(out) > 0.999 && c.ng.lane(l).dot(out) > 0.99);
                assert!((c.normal(c.no).lane(l) - c.n.lane(l)).len() < 1e-6 && (c.scale.lane(l) - 1.3).abs() < 1e-5);
            }
        }
    }
}
