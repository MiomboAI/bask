//! Sunlight on its way through haze.
//!
//! Shafts of light are seen by asking of countless places in the air whether
//! the sun shines there. Its rays are parallel, so pictures of the scene as
//! the sun sees it answer that without a ray for each: a fine one of what is
//! near the lens, and wider ones around it.

use crate::env::SUN_ANGLE;
use crate::sunshine::first_blocker;
use em_base::hash::{combine, Rng};
use em_base::{par, V3};
use em_geo::World;
use em_scene::Camera;
use std::f32::consts::TAU;

/// Half the width of the finest picture, cm, and how much wider the next is.
const NEAREST: f32 = 600.0;
const WIDER: f32 = 3.0;
const PICTURES: i32 = 4;
/// Texels along each side of a picture at most.
const FINEST: usize = 512;

struct Picture {
    /// Corner and size of a texel.
    lo: (f32, f32),
    cell: f32,
    /// Height towards the sun of the topmost thing.
    roof: Vec<f32>,
}

pub struct Shafts {
    /// Across the rays, and towards the sun.
    a: V3,
    b: V3,
    dir: V3,
    side: usize,
    pictures: Vec<Picture>,
}

impl Shafts {
    /// For a frame made from `paths` paths; `seed` decides which part of the
    /// sun each texel looks from.
    pub fn new(dir: V3, camera: &Camera, world: &World, paths: usize, seed: u32) -> Shafts {
        let (a, b) = dir.basis();
        let side = ((paths as f32 / 6.0).sqrt() as usize).clamp(48, FINEST);
        let bounds = world.bounds();
        let eye = &camera.xf[0];
        let picture = |k: i32| {
            let half = NEAREST * WIDER.powi(k);
            // What is behind the lens does not show.
            let c = eye.o - eye.z.norm() * (0.8 * half);
            let lo = (c.dot(a) - half, c.dot(b) - half);
            let cell = 2.0 * half / side as f32;
            let row = |y: usize| {
                let mut r = Rng::new(combine(seed ^ (k as u32) << 16, y as u32));
                let mut texel = |x: usize| {
                    let p = a * (lo.0 + (x as f32 + r.f()) * cell) + b * (lo.1 + (y as f32 + r.f()) * cell) + dir * c.dot(dir);
                    // The sun is a disc: its rays cross where the lens looks.
                    let (turn, off) = (r.f() * TAU, r.f().sqrt() * SUN_ANGLE.tan());
                    let d = (dir + (a * turn.cos() + b * turn.sin()) * off).norm();
                    let top = bounds.corners().iter().map(|q| (*q - p).dot(dir)).fold(0.0, f32::max) + 1.0;
                    (p + d * top).dot(dir) - first_blocker(world, p + d * top, -d, |_| true) * d.dot(dir)
                };
                (0..side).map(&mut texel).collect::<Vec<_>>()
            };
            Picture { lo, cell, roof: par::map(side, row).concat() }
        };
        Shafts { a, b, dir, side, pictures: (0..PICTURES).map(picture).collect() }
    }

    /// Does the sun shine on `p`, a place in the air? Unknown far away.
    pub fn lit(&self, p: V3, rng: &mut Rng) -> Option<bool> {
        let (x, y) = (p.dot(self.a), p.dot(self.b));
        self.pictures.iter().find_map(|q| {
            // Texels run into one another.
            let (i, j) = ((x - q.lo.0) / q.cell + rng.f() - 0.5, (y - q.lo.1) / q.cell + rng.f() - 0.5);
            let inside = |k: f32| k >= 0.0 && k < self.side as f32;
            (inside(i) && inside(j)).then(|| p.dot(self.dir) > q.roof[j as usize * self.side + i as usize])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf};
    use em_geo::{shapes, Placed, Ray, Shape};
    use std::sync::Arc;

    #[test]
    fn shadows_in_the_air_are_where_the_rays_say() {
        let ball = Arc::new(Shape::new(shapes::sphere(40.0, 32)));
        let at = |p: V3| Placed::new(ball.clone(), Xf::translate(p), Xf::translate(p));
        let world = World::new((0..60).map(|i| at(v3((i % 8) as f32 * 130.0 - 500.0, 300.0, (i / 8) as f32 * 140.0 - 800.0))).collect());
        let camera = Camera { xf: [Xf::translate(v3(0.0, 100.0, 300.0)); 2], ..Camera::default() };
        let dir = v3(0.5, 0.7, -0.3).norm();
        let m = Shafts::new(dir, &camera, &world, 4_000_000, 1);
        let mut r = Rng::new(3);
        let (mut agree, mut dark) = (0, 0);
        for _ in 0..4000 {
            let p = v3(r.range(-400.0, 400.0), r.range(0.0, 250.0), r.range(-600.0, 200.0));
            let clear = !world.blocked(Ray { o: p, d: dir, tmin: 1e-3, tmax: f32::INFINITY }, 0.5);
            agree += (m.lit(p, &mut r) == Some(clear)) as u32;
            dark += !clear as u32;
        }
        assert!(agree > 3800 && dark > 400, "{agree} agree, {dark} dark");
        assert_eq!(m.lit(v3(9e5, 0.0, 9e5), &mut r), None);
    }
}
