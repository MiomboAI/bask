//! The outdoors beyond the scene: air, clouds, sun, moon and stars.

mod air;
mod canvas;
mod clouds;
mod stars;

use air::Air;
use canvas::{Canvas, Layer};
use clouds::Clouds;
use em_base::{v3, V3};
use em_scene::Sky;
use stars::Stars;
use std::sync::Arc;

/// Moonlight relative to sunlight: a quarter of a lux at full moon, tinted
/// towards blue the way film shows it.
const MOON: V3 = v3(1.55e-6, 1.95e-6, 2.6e-6);
/// Height of the cloud sheet that sets how fast the sky seems to drift, km.
const DRIFT_BASE: f32 = 1.5;

/// A solved sky. Everything in it depends on the weather and the place of
/// the sun only, so one dome serves all frames of a shot.
pub struct Dome {
    air: Arc<Air>,
    clouds: Option<Canvas>,
    stars: Option<Canvas>,
    /// Share of the light taken by an overcast deck, and what lies below the
    /// horizon under it.
    deck: f32,
    dull: V3,
}

impl Dome {
    pub fn new(sky: &Sky) -> Dome {
        let power = if sky.moon { MOON } else { V3::ONE };
        let air = Arc::new(Air::new(sky.sun, power, sky.haze, sky.ground));
        let dark = sky.moon || sky.sun.y < -0.07;
        let clouds = Clouds::new(sky, air.clone());
        Dome {
            dull: clouds.as_ref().map_or(V3::ZERO, |c| c.grey * 0.33),
            clouds: clouds.map(Canvas::new),
            stars: dark.then(|| Canvas::new(Stars::new(sky.moon.then_some(sky.sun)))),
            deck: sky.overcast,
            air,
        }
    }

    /// Radiance from direction `d` resolved to about `width` radians, without
    /// the disc of the sun. The wind has moved the clouds by `drift` km.
    pub fn radiance(&self, d: V3, width: f32, drift: V3) -> V3 {
        let cloud = self.clouds.as_ref().map_or(Layer::CLEAR, |c| c.at(carry(d, drift), width));
        let mut back = self.air.sky(d);
        if let Some(s) = &self.stars {
            back += s.at(d, width).light;
        }
        if d.y <= 0.0 {
            return back.mix(self.dull, self.deck);
        }
        cloud.light + back * cloud.pass
    }

    /// Light added and light let through by the air in front of something
    /// `dist` cm away in direction `d`.
    pub fn between(&self, d: V3, dist: f32) -> (V3, V3) {
        let (gain, pass) = self.air.between(d, dist * 1e-5);
        (gain.mix(self.dull * (V3::ONE - pass), self.deck), pass)
    }

    /// Illuminance of the direct light at the ground, lux.
    pub fn direct(&self) -> V3 {
        self.air.direct * (1.0 - self.deck).max(0.0)
    }
}

/// Where the piece of cloud now seen along `d` was before the wind moved it.
fn carry(d: V3, drift: V3) -> V3 {
    if d.y <= 1e-3 || drift == V3::ZERO {
        return d;
    }
    (d * (DRIFT_BASE / d.y) - drift).norm()
}
