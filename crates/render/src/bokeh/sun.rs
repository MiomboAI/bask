//! The sun itself in a picture, unless it is far out of focus.
//!
//! It outshines everything else so far that how much of its disc leaves and
//! twigs let through decides about the glare over half the picture. The few
//! samples of a pixel would guess at that, and differently in every frame. But
//! it is known where the sun stands: there every pixel gets plenty of them.

use super::spot::Image;
use em_scene::{Camera, Light, LightShape};
use std::f32::consts::PI;

/// Samples of a pixel that ought to meet the sun, were nothing in the way.
const MEET: f32 = 64.0;
/// Most samples that all these pixels get together.
const MOST: f32 = 3e5;
/// As good as infinitely far away, cm.
const AWAY: f32 = 1e7;

/// The pixels that may show the sun.
pub struct SunSeen {
    /// Where it stands when the shutter opens and when it closes.
    way: [(f32, f32); 2],
    reach: f32,
    samples: u32,
}

impl SunSeen {
    /// In a picture `w` by `h` pixels, if it is near enough to that to be seen.
    pub fn new(sun: &Light, cam: &Camera, w: usize, h: usize) -> Option<SunSeen> {
        let LightShape::Sun { dir, angle } = sun.shape else { return None };
        if cam.panorama {
            return None;
        }
        let half = 0.5 * w as f32;
        let at = |s: f32| Image::of(cam, cam.xf[0].lerp(&cam.xf[1], s).o + dir * AWAY, s);
        let ends = [at(0.0)?, at(1.0)?];
        let way = [0, 1].map(|k| (half + ends[k].x * half, 0.5 * h as f32 - ends[k].y * half));
        let radius = AWAY * angle.tan() * ends[0].scale * half;
        let blur = ends[0].blur.0.abs().max(ends[0].blur.1.abs()) * half;
        // The filter of a pixel reaches as far as the next.
        let reach = (radius + blur) * ends[0].larger + 1.5;
        let far = |k: usize, size: usize| way.iter().all(|p| [p.0, p.1][k] < -reach) || way.iter().all(|p| [p.0, p.1][k] > size as f32 + reach);
        if far(0, w) || far(1, h) {
            return None;
        }
        let trail = (way[1].0 - way[0].0).hypot(way[1].1 - way[0].1);
        let pixels = PI * reach * reach + 2.0 * reach * trail;
        // Most rays to a place in a blurred or moving image miss the sun.
        let meets = PI * radius * radius / (PI * (radius + blur).powi(2) + 2.0 * (radius + blur) * trail);
        Some(SunSeen { way, reach, samples: (MEET / meets).min(MOST / pixels) as u32 })
    }

    /// Least number of samples that a pixel needs.
    pub fn samples(&self, x: usize, y: usize) -> u32 {
        let [a, b] = self.way;
        let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let along = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        let near = (px - along * dx).hypot(py - along * dy) < self.reach;
        if near { self.samples } else { 0 }
    }
}
