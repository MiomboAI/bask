//! Rays of a sketch: through the middle of the lens, at the middle of the time
//! that the shutter is open.

use super::places::STEP;
use super::MIDDLE;
use crate::camera::{between, Ends};
use crate::frame::Settings;
use crate::lens::Lens;
use em_base::{Fx8, V3x8, V3};
use em_scene::Camera;

pub struct Eye<'a> {
    camera: &'a Camera,
    lens: Lens<'a>,
    w: f32,
    h: f32,
    /// Where all rays begin.
    pub at: V3,
    /// Where the lens looks.
    pub ahead: V3,
    /// Growth of a pixel's footprint per cm of the way: its radius.
    pub spread: f32,
    /// How wide is what it is to see of clouds and stars, in radians: between places these
    /// are not looked up again, and what is finer costs time for nothing.
    pub sky: f32,
    /// Radius of the disc, in pixels, that a point far behind what is in focus becomes,
    /// times the distance of that; and one over it.
    wide: f32,
    focus: f32,
}

impl Eye<'_> {
    pub fn new<'a>(camera: &'a Camera, set: &Settings) -> Eye<'a> {
        let at = camera.xf[0].o.mix(camera.xf[1].o, MIDDLE);
        let ahead = -camera.xf[0].z.mix(camera.xf[1].z, MIDDLE);
        let spread = camera.half_pixel(set.w);
        let (across, up) = camera.pupil_axes();
        let wide = if camera.panorama { 0.0 } else { across.min(up) / (2.0 * spread) };
        let focus = 1.0 / (camera.focus[0] + (camera.focus[1] - camera.focus[0]) * MIDDLE);
        Eye { camera, lens: Lens::new(camera), w: set.w as f32, h: set.h as f32, at, ahead, spread, sky: 2.0 * STEP as f32 * spread, wide, focus }
    }

    /// One over how far ahead points are.
    #[inline(always)]
    pub fn near(&self, p: V3x8) -> Fx8 {
        (p - V3x8::splat(self.at)).dot(V3x8::splat(self.ahead)).recip()
    }

    /// Radius of the disc, in pixels, that a point becomes of which one over how far ahead
    /// it is is `near`: below zero if it lies before what is in focus.
    #[inline(always)]
    pub fn blur(&self, near: Fx8) -> Fx8 {
        (Fx8::splat(self.focus) - near) * self.wide
    }

    /// The direction to the middle of a pixel.
    pub fn way(&self, x: usize, y: usize) -> V3 {
        self.ways(Fx8::splat(x as f32 + 0.5), Fx8::splat(y as f32 + 0.5)).lane(0)
    }

    /// Directions to points of the picture, in pixels from its upper left corner.
    #[inline(always)]
    pub fn ways(&self, x: Fx8, y: Fx8) -> V3x8 {
        let k = 2.0 / self.w;
        let film = (x * k - 1.0, y * -k + self.h / self.w);
        let pupil = (Fx8::zero(), Fx8::zero());
        between(self.camera, &self.lens, &Ends { film, pupil }, Fx8::splat(MIDDLE), Fx8::one()).d
    }
}
