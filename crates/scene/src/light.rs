//! Light sources and participating media.

use em_base::{Aabb, Image, Xf, V3};
use em_field::Program;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum LightShape {
    /// Centre and half-extent vectors; emits towards `u x v`.
    Rect { c: V3, u: V3, v: V3 },
    /// Emits towards unit `n`.
    Disc { c: V3, n: V3, r: f32 },
    Sphere { c: V3, r: f32 },
    /// Directional source: unit vector towards it and angular radius (radians).
    Sun { dir: V3, angle: f32 },
    /// An opening through which the environment lights an interior. Same
    /// geometry as `Rect`, emission comes from `Env`.
    Portal { c: V3, u: V3, v: V3 },
}

#[derive(Clone, Debug)]
pub struct Light {
    pub shape: LightShape,
    /// Radiance in cd/m^2 (ignored for portals).
    pub emit: V3,
    /// 0 emits like a matte panel; towards 1 the beam narrows (grids, spots).
    pub focus: f32,
}

/// A sky by day or by night.
#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    /// Unit vector towards the sun, or towards the moon if `moon` is set.
    pub sun: V3,
    pub moon: bool,
    /// Aerosol load relative to a clear day (1 = clear, 5 = milky).
    pub haze: f32,
    /// Share of the light taken over by an even grey deck of cloud.
    pub overcast: f32,
    /// Share of the sky covered by heaped fair-weather clouds and by a
    /// broken sheet of lumpy cloud; strength of thin ice cloud far above.
    pub cumulus: f32,
    pub broken: f32,
    pub cirrus: f32,
    /// Albedo of the land around.
    pub ground: V3,
    /// How far the wind has carried the clouds since the shot began, km.
    pub drift: V3,
}

impl Default for Sky {
    fn default() -> Self {
        Sky {
            sun: V3::Y,
            moon: false,
            haze: 1.0,
            overcast: 0.0,
            cumulus: 0.0,
            broken: 0.0,
            cirrus: 0.0,
            ground: V3::splat(0.2),
            drift: V3::ZERO,
        }
    }
}

/// Light arriving from outside the scene.
#[derive(Clone, Debug)]
pub enum Env {
    /// Same radiance from everywhere.
    Uniform(V3),
    Sky(Sky),
    /// Latitude-longitude image, top row = straight up, centre column = -z.
    Map(Arc<Image<V3>>),
}

impl Default for Env {
    fn default() -> Self {
        Env::Uniform(V3::ZERO)
    }
}

/// Thin air-borne scattering filling the whole scene.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Haze {
    /// Scattering and absorption per centimetre at `base` height.
    pub scatter: V3,
    pub absorb: V3,
    pub g: f32,
    /// Density halves every `half_height` cm above `base`; infinite = uniform.
    pub base: f32,
    pub half_height: f32,
}

/// A bounded cloud of smoke, steam, vapour or flame.
#[derive(Clone, Debug)]
pub struct Volume {
    /// World-to-local transform; bounds and density live in local space.
    pub inv: Xf,
    pub bounds: Aabb,
    /// Density at a local position and time; negative counts as empty.
    pub density: Arc<Program>,
    /// Coefficients per centimetre at density 1.
    pub scatter: V3,
    pub absorb: V3,
    pub g: f32,
    /// Radiance added per centimetre at density 1 (flames), cd/m^2/cm.
    pub emit: V3,
}
