//! From ray hits to the geometry that shading needs, eight at a time.

use crate::mesh::Mesh;
use crate::world::{Hit, Placed, World};
use em_base::simd::{columns8, Normals8, LANES};
use em_base::{Fx8, V3x8, Xf, Xf8, V3};
use std::array::from_fn;

/// Position, u, normal and v of a vertex: one row that loads in one go.
pub(crate) type Vertex = [f32; 8];

pub(crate) fn vertices(m: &Mesh) -> Vec<Vertex> {
    let row = |((p, n), uv): ((&V3, &V3), &[f32; 2])| [p.x, p.y, p.z, uv[0], n.x, n.y, n.z, uv[1]];
    m.p.iter().zip(&m.n).zip(&m.uv).map(row).collect()
}

/// Where eight rays met surfaces.
#[derive(Clone)]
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
    corners: [Corner; 3],
    xf: Xf8,
    normals: Normals8,
}

/// One corner of eight triangles, in object space.
#[derive(Copy, Clone)]
struct Corner {
    p: V3x8,
    n: V3x8,
    uv: [Fx8; 2],
}

impl Contact {
    /// World direction of an object-space normal, unit length.
    #[inline(always)]
    pub fn normal(&self, n: V3x8) -> V3x8 {
        self.normals.apply(n)
    }

    /// How the shading normal turns along the surface, in the world, as two
    /// ways and two slopes: a step `v` changes it by the sum of `slope *
    /// v.dot(way)`.
    pub fn turns(&self) -> ([V3x8; 2], [V3x8; 2]) {
        let [a, b, c] = &self.corners;
        let (e1, e2) = (self.xf.vector(b.p - a.p), self.xf.vector(c.p - a.p));
        let nn = e1.cross(e2);
        let k = nn.len2().max(Fx8::splat(1e-30)).recip();
        let n = self.normal(a.n);
        ([e2.cross(nn) * k, nn.cross(e1) * k], [self.normal(b.n) - n, self.normal(c.n) - n])
    }

    /// The same surface a small `step` further in the world, as if the triangle
    /// went on beyond its edges.
    pub fn moved(&self, step: V3x8) -> Contact {
        let [a, b, c] = &self.corners;
        let (ways, _) = self.turns();
        let (x, y) = (step.dot(ways[0]), step.dot(ways[1]));
        let uv = |k: usize| (b.uv[k] - a.uv[k]) * x + (c.uv[k] - a.uv[k]) * y;
        let no = (self.no + (b.n - a.n) * x + (c.n - a.n) * y).norm();
        Contact {
            po: self.po + (b.p - a.p) * x + (c.p - a.p) * y,
            no,
            u: self.u + uv(0),
            v: self.v + uv(1),
            p: self.p + step,
            n: self.normal(no),
            ..self.clone()
        }
    }

    /// Strongest curvature along the edges of the triangles, in 1/cm of object
    /// space: how fast the normal turns. Positive where the shape bulges.
    pub fn curvature(&self) -> Fx8 {
        let stronger = |a: Fx8, b: Fx8| b.abs().gt(a.abs()).select(b, a);
        let [a, b, c] = self.curvatures();
        stronger(stronger(a, b), c)
    }

    /// Curvature in the direction in which there is least: that of a ball,
    /// but none for a pipe.
    pub fn roundness(&self) -> Fx8 {
        let weaker = |a: Fx8, b: Fx8| b.abs().lt(a.abs()).select(b, a);
        let [a, b, c] = self.curvatures();
        weaker(weaker(a, b), c)
    }

    fn curvatures(&self) -> [Fx8; 3] {
        [(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
            let (a, b) = (&self.corners[a], &self.corners[b]);
            let e = b.p - a.p;
            (b.n - a.n).dot(e) / e.len2().max(Fx8::splat(1e-12))
        })
    }

    /// Object-space gradient of a surface coordinate: 0 for u, 1 for v.
    pub fn slope(&self, c: usize) -> V3x8 {
        let [a, b, d] = &self.corners;
        let (e1, e2) = (b.p - a.p, d.p - a.p);
        let n = e1.cross(e2);
        let along = e2.cross(n) * (b.uv[c] - a.uv[c]) + n.cross(e1) * (d.uv[c] - a.uv[c]);
        along * n.len2().max(Fx8::splat(1e-20)).recip()
    }
}

impl World {
    /// Geometry at eight hits, each at its own shutter time. Every lane must
    /// hold a real hit.
    #[inline(always)]
    pub fn contact(&self, hits: [&Hit; LANES], s: Fx8) -> Contact {
        let items = hits.map(|h| &self.items[h.item as usize]);
        let corners = corners(items, hits, s);
        let [ca, cb, cc] = &corners;
        let b = Fx8::from_array(from_fn(|l| hits[l].u));
        let c = Fx8::from_array(from_fn(|l| hits[l].v));
        let a = Fx8::one() - b - c;
        let uv = |k: usize| ca.uv[k].mul_add(a, cb.uv[k].mul_add(b, cc.uv[k] * c));
        let po = ca.p * a + cb.p * b + cc.p * c;
        let no = (ca.n * a + cb.n * b + cc.n * c).norm();
        let (e1, e2) = (cb.p - ca.p, cc.p - ca.p);
        let ([du1, dv1], [du2, dv2]) = ([0, 1].map(|k| cb.uv[k] - ca.uv[k]), [0, 1].map(|k| cc.uv[k] - ca.uv[k]));
        let tangent = (e1 * dv2 - e2 * dv1) * Fx8::one().copysign(du1 * dv2 - du2 * dv1);

        let xf: [Xf; LANES] = from_fn(|l| items[l].at(s.lane(l)));
        let xf = Xf8::load(xf.each_ref());
        let normals = xf.normals();
        Contact {
            po,
            no,
            u: uv(0),
            v: uv(1),
            p: xf.point(po),
            ng: normals.apply(e1.cross(e2)),
            n: normals.apply(no),
            t: xf.vector(tangent),
            scale: Fx8::from_array(items.map(|i| i.scale)),
            corners,
            xf,
            normals,
        }
    }
}

/// Corners of the triangles hit, moved along where a mesh deforms.
#[inline(always)]
fn corners(items: [&Placed; LANES], hits: [&Hit; LANES], s: Fx8) -> [Corner; 3] {
    let tri: [[u32; 3]; LANES] = from_fn(|l| items[l].shape.mesh.tri[hits[l].tri as usize]);
    let deforms = items.iter().any(|i| !i.shape.mesh.motion.is_empty());
    [0, 1, 2].map(|k| {
        let [x, y, z, u, nx, ny, nz, v] = columns8(from_fn(|l| &items[l].shape.vertices()[tri[l][k] as usize]));
        let mut p = V3x8::new(x, y, z);
        if deforms {
            let travel = |l: usize| items[l].shape.mesh.motion.get(tri[l][k] as usize).copied();
            p = p.madd(V3x8::from_lanes(|l| travel(l).unwrap_or(V3::ZERO)), s);
        }
        Corner { p, n: V3x8::new(nx, ny, nz), uv: [u, v] }
    })
}

#[cfg(test)]
mod tests {
    use crate::{shapes, Hit, Placed, Ray, Shape, World};
    use em_base::{hash::Rng, v3, Fx8, V3x8, Xf, V3};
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
                // The swelling ball is flatter by the end.
                let r = if h.item % 2 == 1 { 1.0 + 0.5 * s } else { 1.0 };
                assert!([c.curvature(), c.roundness()].iter().all(|k| (k.lane(l) * r - 1.0).abs() < 0.01));
            }
        }
    }

    /// A step along a triangle leads to what a ray meets there.
    #[test]
    fn steps_lead_to_what_is_there() {
        let mut ball = shapes::sphere(1.0, 24);
        ball.motion = ball.p.iter().map(|&p| p * 0.2).collect();
        let turn = Xf::rotate(V3::Y, 0.4) * Xf::rotate(V3::X, 0.3) * Xf::scale(v3(1.3, 0.8, 1.0));
        let w = World::new(vec![Placed::new(Arc::new(Shape::new(ball)), turn, Xf::translate(V3::X * 0.1) * turn)]);
        let hit = |x: f32, y: f32| w.hit(Ray { o: v3(x, y, 9.0), d: -V3::Z, tmin: 0.0, tmax: f32::INFINITY }, 0.5);
        let mut met = 0;
        for i in 0..400 {
            let (x, y) = ((i % 20) as f32 * 0.06 - 0.6, (i / 20) as f32 * 0.05 - 0.5);
            let (from, to) = (hit(x, y), hit(x + 0.01, y - 0.02));
            if from.item == Hit::NONE || to.item == Hit::NONE || from.tri != to.tri {
                continue;
            }
            met += 1;
            let [from, to] = [&from, &to].map(|h| w.contact([h; 8], Fx8::splat(0.5)));
            let step = to.p - from.p;
            let there = from.moved(step);
            let off = |a: V3x8, b: V3x8| (a - b).lane(5).len();
            assert!(off(there.p, to.p) < 1e-5 && off(there.po, to.po) < 1e-4, "{}", off(there.po, to.po));
            assert!(off(there.n, to.n) < 1e-3 && off(there.no, to.no) < 1e-3, "{}", off(there.n, to.n));
            assert!((there.u - to.u).lane(5).abs() < 1e-4 && (there.v - to.v).lane(5).abs() < 1e-4);
        }
        assert!(met > 200, "{met}");
    }

    /// Along the slope of a coordinate the coordinate grows as it says.
    #[test]
    fn slopes_follow_the_surface_coordinates() {
        let sheet = |p: V3| [3.0 * p.x + 0.5 * p.z, -2.0 * p.z];
        let mut m = shapes::plane(4.0, 4.0);
        m.uv = m.p.iter().map(|&p| sheet(p)).collect();
        let w = World::new(vec![Placed::new(Arc::new(Shape::new(m)), Xf::ID, Xf::ID)]);
        let h = w.hit(Ray { o: v3(0.3, 5.0, -0.9), d: -V3::Y, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
        let c = w.contact([&h; 8], Fx8::zero());
        assert!((c.slope(0).lane(3) - v3(3.0, 0.0, 0.5)).len() < 1e-4 && (c.slope(1).lane(3) - v3(0.0, 0.0, -2.0)).len() < 1e-4);
    }
}
