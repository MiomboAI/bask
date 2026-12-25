//! The physical camera and the photographic look.

use em_base::{v3, Xf, V3};

#[derive(Clone, Debug)]
pub struct Camera {
    /// Camera-to-world at shutter open and close; looks down -z, y up.
    pub xf: [Xf; 2],
    /// Focal length and sensor width in millimetres.
    pub focal: f32,
    pub sensor: f32,
    pub fstop: f32,
    /// Distance to the plane of focus in cm, at shutter open and close.
    pub focus: [f32; 2],
    /// Iris blades; 0 is a perfect circle.
    pub blades: u32,
    /// How strongly the barrel clips the pupil towards the corners, 0 to 1.
    pub cat_eye: f32,
    /// Radial distortion coefficient (negative = barrel).
    pub distortion: f32,
}

impl Default for Camera {
    fn default() -> Self {
        let xf = Xf::look_at(v3(0.0, 30.0, 100.0), V3::ZERO, V3::Y);
        Camera {
            xf: [xf; 2],
            focal: 50.0,
            sensor: 36.0,
            fstop: 2.8,
            focus: [100.0; 2],
            blades: 9,
            cat_eye: 0.4,
            distortion: 0.0,
        }
    }
}

impl Camera {
    /// Radius of the entrance pupil in cm.
    pub fn pupil(&self) -> f32 {
        self.focal / self.fstop * 0.05
    }
    /// Half-width of the picture at unit distance.
    pub fn half_width(&self) -> f32 {
        self.sensor * 0.5 / self.focal
    }
}

/// How the exposed negative becomes a picture. Exposure is automatic; these
/// are the photographer's deviations from it and the character of the stock.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Exposure compensation in stops.
    pub ev: f32,
    /// Fixed exposure (EV100); `None` meters every shot automatically.
    pub ev100: Option<f32>,
    /// Colour temperature rendered as neutral; 0 = adapt to the scene.
    pub white: f32,
    /// Leaning of the automatic balance: 1 clearly warm, -1 clearly cool.
    pub warmth: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Tints of the dark and of the bright tones; their brightness is ignored.
    pub shadows: V3,
    pub lights: V3,
    /// What unexposed and what fully exposed film look like on the screen.
    pub black: V3,
    pub paper: V3,
    /// Sensitivity of a black-and-white film to red, green and blue; zero for
    /// colour film.
    pub mono: V3,
    /// Film grain, 0 none, 1 a pushed 800-speed stock.
    pub grain: f32,
    /// Veiling glare and highlight bloom.
    pub bloom: f32,
    /// Red glow around burnt highlights from light bouncing in the film base.
    pub halation: f32,
    /// Darkening of the corners, 1 as the angle of view demands.
    pub vignette: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            ev: 0.0,
            ev100: None,
            white: 0.0,
            warmth: 0.0,
            contrast: 1.0,
            saturation: 0.95,
            shadows: V3::ONE,
            lights: V3::ONE,
            black: v3(0.0060, 0.0049, 0.0041),
            paper: v3(0.965, 0.945, 0.920),
            mono: V3::ZERO,
            grain: 0.35,
            bloom: 0.3,
            halation: 0.35,
            vignette: 0.6,
        }
    }
}
