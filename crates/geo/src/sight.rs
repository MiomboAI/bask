//! Which lines of sight meet a thing, for whoever asks where its outline runs and nothing else. There are few of them, and
//! nearly all triangles lie between them: it takes much less time to find for each triangle the lines that go through it, if
//! there are any, than to make an index for the rays.

use crate::mesh::Mesh;
use em_base::{Fx8, Mx8, LANES, Xf, Xf8, V3, V3x8};
use std::array::from_fn;
use std::ops::RangeInclusive;

/// Lines of sight through the middles of all points of a small picture.
pub struct Sight {
    /// Into the space of the eye, which looks along -z.
    eye: Xf,
    /// How far apart they are at unit distance.
    step: f32,
    w: usize,
    h: usize,
    met: Vec<bool>,
}

impl Sight {
    /// From where `eye` puts it, `w` lines to a row. The picture is twice `half` wide at unit distance.
    pub fn new(eye: &Xf, half: f32, w: usize, h: usize) -> Sight {
        Sight { eye: eye.inverse(), step: 2.0 * half / w as f32, w, h, met: vec![false; w * h] }
    }

    /// Note those that meet `mesh` where `place` puts it.
    pub fn add(&mut self, mesh: &Mesh, place: &Xf) {
        let to = Xf8::load([&(self.eye * *place); LANES]);
        let middle = [self.w, self.h].map(|n| Fx8::splat(n as f32 * 0.5 - 0.5));
        // Where the corners are in the space of the eye, and between which lines, counted along a row and down.
        let (mut at, mut lines) = (Vec::with_capacity(mesh.p.len() + LANES), Vec::with_capacity(mesh.p.len() + LANES));
        for first in (0..mesh.p.len()).step_by(LANES) {
            let p = to.point(V3x8::load_at(&mesh.p, &from_fn(|l| (first + l).min(mesh.p.len() - 1) as u32)));
            let far = (p.z * Fx8::splat(-self.step)).recip();
            at.extend(p.to_lanes());
            lines.extend(V3x8 { x: p.x.mul_add(far, middle[0]), y: (-p.y).mul_add(far, middle[1]), z: p.z }.to_lanes());
        }
        let last = [self.w, self.h].map(|n| Fx8::splat(n as f32 - 1.0));
        for some in mesh.tri.chunks(LANES) {
            let [a, b, c] = from_fn(|k| V3x8::load_at(&lines, &from_fn(|l| some[l.min(some.len() - 1)][k])));
            let (least, most) = (a.min(b).min(c), a.max(b).max(c));
            // If it reaches behind the eye it could be in the way of any line.
            let ahead = most.z.le(Fx8::splat(-1e-3));
            // A hair more, so that none is lost to rounding.
            let range = |least: Fx8, most: Fx8, last: Fx8| {
                let (from, to) = (least - 1e-3, (most + 1e-3).min(last).floor());
                (ahead.select(-(-from.max(Fx8::zero())).floor(), Fx8::zero()), ahead.select(to, last))
            };
            let (x, y) = (range(least.x, most.x, last[0]), range(least.y, most.y, last[1]));
            for l in (x.0.le(x.1) & y.0.le(y.1) & least.z.lt(Fx8::zero()) & Mx8::first(some.len())).each() {
                let of = |(from, to): (Fx8, Fx8)| from.lane(l) as usize..=to.lane(l) as usize;
                self.mark(some[l].map(|k| at[k as usize]), of(x), of(y));
            }
        }
    }

    /// Note those of some rows and columns that go through a triangle.
    fn mark(&mut self, [a, b, c]: [V3; 3], columns: RangeInclusive<usize>, rows: RangeInclusive<usize>) {
        // On which side of the planes through the eye and each of its sides, and through the triangle, one has to be.
        let turn = a.dot(b.cross(c)).signum();
        let planes = [a.cross(b) * turn, b.cross(c) * turn, c.cross(a) * turn];
        for y in rows {
            for x in columns.clone() {
                let d = V3::new((x as f32 + 0.5 - self.w as f32 * 0.5) * self.step, (self.h as f32 * 0.5 - y as f32 - 0.5) * self.step, -1.0);
                self.met[y * self.w + x] |= planes.iter().all(|n| n.dot(d) >= 0.0);
            }
        }
    }

    /// For each line, row by row, whether anything was in its way.
    pub fn met(self) -> Vec<bool> {
        self.met
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{shapes, Hit, Placed, Ray, Shape, World};
    use em_base::v3;
    use std::sync::Arc;

    #[test]
    fn lines_of_sight_meet_what_rays_do() {
        let (w, h) = (96, 54);
        let eye = Xf::translate(v3(1.0, 3.0, 20.0)) * Xf::rotate(V3::X, -0.1);
        let things = [
            (shapes::sphere(3.0, 40), Xf::translate(v3(-4.0, 1.0, 0.0)) * Xf::scale(v3(1.0, 1.4, 1.0))),
            // Thinner than the lines are apart, and one that reaches from far away to behind the eye.
            (shapes::rounded_box(v3(0.05, 9.0, 1.0), 0.0, 1), Xf::translate(v3(4.0, -4.0, 0.0)) * Xf::rotate(V3::Z, 0.3)),
            (shapes::rounded_box(v3(2.0, 1.0, 90.0), 0.0, 1), Xf::translate(v3(3.0, -3.0, 0.0))),
            (shapes::sphere(1.0, 12), Xf::translate(v3(0.0, 3.0, 25.0))),
        ];
        for (mesh, place) in things {
            let mut sight = Sight::new(&eye, 0.4, w, h);
            sight.add(&mesh, &place);
            let world = World::new(vec![Placed::new(Arc::new(Shape::new(mesh)), place, place)]);
            let ray = |k: usize| {
                let (x, y) = ((k % w) as f32 + 0.5 - w as f32 * 0.5, h as f32 * 0.5 - (k / w) as f32 - 0.5);
                let d = eye.vector(v3(x, y, 0.0) * (0.8 / w as f32) - V3::Z);
                world.hit(Ray { o: eye.o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0).item != Hit::NONE
            };
            let met = sight.met();
            let other = (0..w * h).filter(|&k| met[k] != ray(k)).count();
            assert!(other < 3, "{other} of {}", met.iter().filter(|m| **m).count());
        }
    }
}
