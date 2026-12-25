//! What the camera can see, and how much detail.

use crate::camera::Projection;
use crate::frame::Settings;
use crate::matter::Matter;
use crate::media::offset;
use em_base::hash::Rng;
use em_base::{v3, Fx8, V3};
use em_geo::{Hit, Ray};
use em_scene::Camera;
use std::f32::consts::{PI, TAU};

pub struct View<'a> {
    camera: &'a Camera,
    projection: Projection,
    w: usize,
    h: usize,
}

impl View<'_> {
    pub fn new<'a>(camera: &'a Camera, set: &Settings) -> View<'a> {
        View { camera, projection: Projection::new(camera, set.w, set.h), w: set.w, h: set.h }
    }

    /// Random points on what the picture shows, just above the surface, and
    /// the normals there.
    pub fn surfaces(&self, matter: &Matter, n: usize) -> Vec<(V3, V3)> {
        let mut rng = Rng::new(0x5ee);
        let look = |_| {
            let (o, d) = self.ray(rng.f(), rng.f());
            let h = matter.world.hit(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
            let at = (h.item != Hit::NONE).then(|| matter.world.contact([&h; 8], Fx8::zero()))?;
            let (p, n) = (at.p.lane(0), at.ng.lane(0));
            let n = if n.dot(d) < 0.0 { n } else { -n };
            Some((p + n * offset(p), n))
        };
        (0..n).filter_map(look).collect()
    }

    /// Places in the open between the lens and what the picture shows, near
    /// and far, and the lens itself.
    pub fn midway(&self, matter: &Matter) -> Vec<V3> {
        const SIDE: usize = 3;
        let place = |k: usize| {
            let at = |k: usize| (k as f32 + 0.5) / SIDE as f32;
            let (o, d) = self.ray(at(k % SIDE), at(k / SIDE));
            let far = matter.world.hit(Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
            // The middle one stays at the lens.
            let share = (k * 2 % (SIDE * SIDE)) as f32 / (SIDE * SIDE) as f32;
            let share = if k == SIDE * SIDE / 2 { 0.0 } else { 0.1 + 0.8 * share };
            (far.item != Hit::NONE || share == 0.0).then(|| if share > 0.0 { o + d * (far.t * share) } else { o })
        };
        (0..SIDE * SIDE).filter_map(place).collect()
    }

    /// The ray through the middle of the lens to the point `(x, y)` of the
    /// picture, a unit square with y down.
    fn ray(&self, x: f32, y: f32) -> (V3, V3) {
        let m = &self.camera.xf[0];
        let d = if self.camera.panorama {
            let ((st, ct), (sp, cp)) = ((y * PI).sin_cos(), ((x - 0.5) * TAU).sin_cos());
            v3(sp * st, ct, -cp * st)
        } else {
            let k = self.camera.half_width();
            v3((2.0 * x - 1.0) * k, (1.0 - 2.0 * y) * k * self.h as f32 / self.w as f32, -1.0).norm()
        };
        (m.o, m.vector(d))
    }

    /// The middle of the lens.
    pub fn eye(&self) -> V3 {
        self.camera.xf[0].o
    }

    /// Size of a pixel at `p`, cm.
    pub fn pixel(&self, p: V3) -> f32 {
        (p - self.eye()).len() * 2.0 * self.camera.half_pixel(self.w)
    }

    /// Is `p` in the picture, or not far outside?
    pub fn sees(&self, p: V3) -> bool {
        let (w, h) = (self.w as f32, self.h as f32);
        let near = |(x, y): (f32, f32)| (x / w - 0.5).abs() < 0.6 && (y / h - 0.5).abs() < 0.6;
        self.camera.panorama || self.projection.of(p).is_some_and(near)
    }
}
