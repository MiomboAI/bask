//! Which lines of sight meet a thing, for whoever asks where its outline runs and nothing else. There are few of them, and
//! nearly all triangles lie between them: it takes much less time to find for each triangle the lines that go through it, if
//! there are any, than to make an index for the rays.

use crate::mesh::Mesh;
use em_base::{Fx8, LANES, Xf, Xf8, V3, V3x8};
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

/// Where a corner of a triangle is in the space of the eye, and between which lines, counted along a row and down.
#[derive(Copy, Clone)]
struct Corner {
    p: V3,
    x: f32,
    y: f32,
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
        let mut at: Vec<Corner> = Vec::with_capacity(mesh.p.len() + LANES);
        for first in (0..mesh.p.len()).step_by(LANES) {
            let p = to.point(V3x8::load_at(&mesh.p, &from_fn(|l| (first + l).min(mesh.p.len() - 1) as u32)));
            let far = (p.z * Fx8::splat(-self.step)).recip();
            let (x, y) = (p.x.mul_add(far, middle[0]).to_array(), (-p.y).mul_add(far, middle[1]).to_array());
            at.extend(p.to_lanes().into_iter().zip(x.into_iter().zip(y)).map(|(p, (x, y))| Corner { p, x, y }));
        }
        let last = [self.w as f32 - 1.0, self.h as f32 - 1.0];
        for tri in &mesh.tri {
            let all = tri.map(|k| at[k as usize]);
            let some = |test: fn(&Corner) -> bool| all.iter().any(test);
            // If it reaches behind the eye it could be in the way of any line.
            let ahead = !some(|c| c.p.z > -1e-3);
            if !ahead && !some(|c| c.p.z < 0.0) {
                continue;
            }
            // A hair more, so that none is lost to rounding.
            let range = |of: fn(&Corner) -> f32, last: f32| {
                let [a, b, c] = [of(&all[0]), of(&all[1]), of(&all[2])];
                let (lo, hi) = (a.min(b).min(c) - 1e-3, a.max(b).max(c) + 1e-3);
                if ahead { (lo.max(0.0).ceil(), hi.min(last).floor()) } else { (0.0, last) }
            };
            let (x, y) = (range(|c| c.x, last[0]), range(|c| c.y, last[1]));
            if x.0 <= x.1 && y.0 <= y.1 {
                self.mark(all.map(|c| c.p), x.0 as usize..=x.1 as usize, y.0 as usize..=y.1 as usize);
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
