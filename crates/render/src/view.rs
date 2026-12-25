//! How much detail the camera can see at a point.

use crate::camera::Projection;
use crate::frame::Settings;
use em_base::V3;
use em_scene::Camera;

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

    /// Size of a pixel at `p`, cm.
    pub fn pixel(&self, p: V3) -> f32 {
        (p - self.camera.xf[0].o).len() * 2.0 * self.camera.half_pixel(self.w)
    }

    /// Is `p` in the picture, or not far outside?
    pub fn sees(&self, p: V3) -> bool {
        let (w, h) = (self.w as f32, self.h as f32);
        let near = |(x, y): (f32, f32)| (x / w - 0.5).abs() < 0.6 && (y / h - 0.5).abs() < 0.6;
        self.camera.panorama || self.projection.of(p).is_some_and(near)
    }
}
