//! What the camera can see, and how much detail.

use crate::bokeh::Bokeh;
use crate::camera::Projection;
use crate::rush::{Cast, Rush};
use crate::frame::Settings;
use crate::matter::Matter;
use crate::media::offset;
use em_base::hash::Rng;
use em_base::{v3, Fx8, V3x8, LANES, V3};
use em_geo::{Hit, Met, Near, Ray, Rays, World};
use em_scene::{Camera, Scene};
use std::f32::consts::{PI, TAU};

pub struct View<'a> {
    camera: &'a Camera,
    projection: Projection,
    w: usize,
    h: usize,
    /// Items that the camera looks through, by what it takes a picture of:
    /// those off camera, lamps that are drawn separately, and things that rush
    /// by where everything else is taken.
    through: [Vec<bool>; 2],
}

impl View<'_> {
    pub fn new<'a>(scene: &'a Scene, bokeh: &Bokeh, rush: &Rush, set: &Settings) -> View<'a> {
        let camera = &scene.camera;
        let gone = |i: usize| scene.items[i].off_camera || bokeh.draws(i as u32);
        let through = Cast::ALL.map(|cast| (0..scene.items.len()).map(|i| gone(i) || cast == Cast::Rest && rush.has(i as u32)).collect());
        View { camera, projection: Projection::new(camera, set.w, set.h), w: set.w, h: set.h, through }
    }

    /// What the camera shows along a ray.
    pub fn look(&self, cast: Cast, world: &World, ray: Ray, s: f32) -> Hit {
        self.past(cast, world, ray, s).1
    }

    /// The same for rays that run side by side, at their shutter times `s`.
    pub fn look_together(&self, cast: Cast, world: &World, rays: Rays, s: Fx8) -> [Hit; LANES] {
        let mut hits = world.hit_together(rays, s);
        for (l, h) in hits.iter_mut().enumerate() {
            if h.item != Hit::NONE && self.through[cast as usize][h.item as usize] {
                *h = self.look(cast, world, rays.each()[l], s.lane(l));
            }
        }
        hits
    }

    /// The same for rays from one point to a small part of the picture, all at the
    /// shutter time `s`, where everything is taken but what rushes by.
    /// All items are told that are seen between the directions `rim` around them.
    pub fn fan<const N: usize>(&self, world: &World, o: V3, d: &[V3x8; N], rim: Option<V3x8>, s: f32) -> ([Met; N], Near) {
        world.fan(o, d, rim, s, |i| !self.through[Cast::Rest as usize][i as usize])
    }

    /// The same, and how far from the lens the last thing is that the camera
    /// looks through on the way there, however many there are.
    fn past(&self, cast: Cast, world: &World, mut ray: Ray, s: f32) -> (f32, Hit) {
        loop {
            let hit = world.hit(ray, s);
            if hit.item == Hit::NONE || !self.through[cast as usize][hit.item as usize] {
                return (ray.tmin, hit);
            }
            // The next number there is: a larger step would skip what lies
            // right behind, a smaller one could stay in place for ever.
            ray.tmin = hit.t.next_up();
        }
    }

    /// Random points on what the picture shows, just above the surface, and
    /// the normals there.
    pub fn surfaces(&self, matter: &Matter, n: usize) -> Vec<(V3, V3)> {
        let mut rng = Rng::new(0x5ee);
        let look = |_| {
            let (o, d) = self.ray(rng.f(), rng.f());
            let h = self.look(Cast::Rest, &matter.world, Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
            let at = (h.item != Hit::NONE).then(|| matter.world.contact([&h; 8], Fx8::zero()))?;
            let (p, n) = (at.p.lane(0), at.ng.lane(0));
            let n = if n.dot(d) < 0.0 { n } else { -n };
            Some((p + n * offset(p), n))
        };
        (0..n).filter_map(look).collect()
    }

    /// The lens, and places in the open between it and what the picture shows,
    /// near and far. If the camera looks through something, the place behind
    /// that stands for the lens.
    pub fn midway(&self, matter: &Matter) -> Vec<V3> {
        const SIDE: usize = 3;
        let lens = SIDE * SIDE / 2;
        let place = |k: usize| {
            let at = |k: usize| (k as f32 + 0.5) / SIDE as f32;
            let (o, d) = self.ray(at(k % SIDE), at(k / SIDE));
            let (near, far) = self.past(Cast::Rest, &matter.world, Ray { o, d, tmin: 0.0, tmax: f32::INFINITY }, 0.0);
            let near = near + offset(o + d * near);
            // The middle one stays at the lens.
            let share = (k * 2 % (SIDE * SIDE)) as f32 / (SIDE * SIDE) as f32;
            let share = if k == lens { 0.0 } else { 0.1 + 0.8 * share };
            let way = if share > 0.0 { (far.t - near) * share } else { 0.0 };
            (far.item != Hit::NONE || share == 0.0).then(|| o + d * (near + way))
        };
        std::iter::once(lens).chain((0..SIDE * SIDE).filter(|k| *k != lens)).filter_map(place).collect()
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

    /// Radius of the smallest blur disc, in pixels, that anything has which
    /// lies between two distances from the lens in the direction `d`.
    pub fn disc(&self, d: V3, near: f32, far: f32) -> f32 {
        let c = self.camera;
        if c.panorama {
            return 0.0;
        }
        let ahead = -d.dot(c.xf[0].z);
        let (across, up) = c.pupil_axes();
        let blur = |focus: f32| (1.0 / focus - 1.0 / (ahead * (focus / ahead).clamp(near, far))).abs();
        across.min(up) * blur(c.focus[0]).min(blur(c.focus[1])) / (2.0 * c.half_pixel(self.w))
    }

    /// Size of a pixel at `p`, cm.
    pub fn pixel(&self, p: V3) -> f32 {
        (p - self.eye()).len() * 2.0 * self.camera.half_pixel(self.w)
    }

    /// How much the picture shows across at the distance of `p`, cm.
    pub fn width(&self, p: V3) -> f32 {
        self.pixel(p) * self.w as f32
    }

    /// Is `p` in the picture, or not far outside?
    pub fn sees(&self, p: V3) -> bool {
        let (w, h) = (self.w as f32, self.h as f32);
        let near = |(x, y): (f32, f32)| (x / w - 0.5).abs() < 0.6 && (y / h - 0.5).abs() < 0.6;
        self.camera.panorama || self.projection.of(p).is_some_and(near)
    }
}
