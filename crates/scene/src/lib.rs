//! The scene description that connects the language to the renderer.
//!
//! Pure data: `em-lang` produces one `Scene` per frame, `em-render` consumes
//! it, neither knows about the other. Light is photometric: radiance colours
//! are linear Rec.709 whose luma is in cd/m^2, so the sun, a candle and a
//! computer screen can be entered at their measured values.

pub mod camera;
pub mod cloud;
pub mod light;
pub mod material;
pub mod sound;
pub mod title;

pub use camera::{Camera, Look, Response};
pub use cloud::{Density, Volume};
pub use light::{Backdrop, Env, Haze, Light, LightShape, Sky};
pub use material::{Material, Medium, Slot, SLOTS};
pub use sound::Cue;
pub use title::{Free, Title};

use em_base::Xf;
use em_geo::Shape;
use std::sync::Arc;

/// One placed object.
#[derive(Clone)]
pub struct Item {
    pub shape: Arc<Shape>,
    /// Object-to-world at shutter open and close.
    pub xf: [Xf; 2],
    /// Material per mesh slot; the last entry repeats for higher slots.
    pub materials: Vec<Arc<Material>>,
    /// Identity that is stable from frame to frame, for motion tracking.
    pub id: u64,
    /// Set when this object is the visible body of `Scene::lights[i]`.
    pub light: Option<u32>,
    /// Shadow rays ignore the object.
    pub no_shadow: bool,
    /// Seen in reflections and by its light, but not by the camera itself
    /// (studio lights standing in the picture).
    pub off_camera: bool,
}

/// Everything needed to render one frame.
#[derive(Clone, Default)]
pub struct Scene {
    pub items: Vec<Item>,
    pub lights: Vec<Light>,
    pub env: Env,
    pub haze: Option<Haze>,
    pub volumes: Vec<Volume>,
    pub camera: Camera,
    pub look: Look,
    /// Seconds since the shot began, at mid-shutter.
    pub time: f32,
}

impl Scene {
    /// Its lights, and after them a lamp for every flame.
    pub fn lamps(&self) -> Vec<Light> {
        self.lights.iter().cloned().chain(self.volumes.iter().filter_map(|v| v.glow(self.time))).collect()
    }
}
