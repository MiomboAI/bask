//! Light sources and participating media.

use crate::Scene;
use em_base::{Aabb, Image, Xf, V3};
use em_field::{Lattice, Program};
use std::fmt;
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
    /// How much darker the edge of its face is than the middle, 0 to 1. A
    /// lamp behind cloth is brightest where it is nearest.
    pub fade: f32,
}

impl Light {
    /// One that shines evenly.
    pub fn new(shape: LightShape, emit: V3) -> Light {
        Light { shape, emit, focus: 0.0, fade: 0.0 }
    }

    /// Radiance against the mean at a point of its face, given in half-extents
    /// from the middle.
    #[inline]
    pub fn profile(&self, x: f32, y: f32) -> f32 {
        let r2 = x * x + y * y;
        match self.shape {
            LightShape::Rect { .. } => (1.0 - self.fade * 0.5 * r2) / (1.0 - self.fade / 3.0),
            LightShape::Disc { .. } => (1.0 - self.fade * r2) / (1.0 - self.fade * 0.5),
            _ => 1.0,
        }
    }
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
    /// Scenery around the subject, reduced to a picture.
    Backdrop(Arc<Backdrop>),
}

/// Scenery so far from the subject that one picture of it, taken all around
/// from `center`, can stand in for it. The renderer takes that picture once
/// per shot; keep the same `Arc` for as long as nothing in it changes.
///
/// `scene.lights` that are portals (windows) also light the subject, through
/// the picture. Lamps meant to be seen sharp or to cast near shadows belong in
/// the main scene; put a copy marked `off_camera` here so that they still
/// light the scenery.
pub struct Backdrop {
    /// The camera is ignored.
    pub scene: Scene,
    pub center: V3,
    /// Texels around the horizon. Scenery that the camera shows sharper than
    /// that does not belong in a backdrop.
    pub width: usize,
}

/// Pieces are named by where they stand and what they are made of, which is
/// enough to tell one piece of scenery from another.
impl fmt::Debug for Backdrop {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let s = &self.scene;
        let items: Vec<_> = s.items.iter().map(|i| (i.id, i.xf[0], i.shape.bounds(), &i.materials)).collect();
        f.debug_tuple("Backdrop").field(&(self.center, self.width, &s.env, &s.lights, items)).finish()
    }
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

/// How dense a cloud is from place to place, in its own space; negative counts
/// as empty.
#[derive(Clone, Debug)]
pub enum Density {
    /// An expression over position and time.
    Field(Arc<Program>),
    /// What a simulation has left at this instant.
    Lattice(Arc<Lattice>),
}

/// A bounded cloud of smoke, steam, vapour or flame.
#[derive(Clone, Debug)]
pub struct Volume {
    /// World-to-local transform; bounds and density live in local space.
    pub inv: Xf,
    pub bounds: Aabb,
    pub density: Density,
    /// Coefficients per centimetre at density 1.
    pub scatter: V3,
    pub absorb: V3,
    pub g: f32,
    /// Radiance added per centimetre at density 1 (flames), cd/m^2/cm.
    pub emit: V3,
}
