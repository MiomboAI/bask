//! The physical camera and the photographic look.

use crate::Make;
use em_base::{v3, Xf, V3};

#[derive(Clone, Debug, PartialEq)]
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
    /// How far the rim of the barrel moves across the open pupil from the
    /// middle of the picture to its side edge, in pupil radii.
    pub cat_eye: f32,
    /// Size of the lens errors relative to what its `make` has; 0 is a perfect lens.
    pub flaws: f32,
    pub make: Make,
    /// How much taller than wide an anamorphic lens makes its blur.
    pub squeeze: f32,
    /// Radial distortion coefficient (negative = barrel).
    pub distortion: f32,
    /// Look all around from `xf` instead of through a lens: a
    /// latitude-longitude picture with -z in its centre.
    pub panorama: bool,
}

/// Stop at which the iris of the ordinary lens begins to be smaller than its barrel.
const WIDE_OPEN: f32 = 2.8;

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
            cat_eye: 0.32,
            flaws: 1.0,
            make: Make::default(),
            squeeze: 1.0,
            distortion: 0.0,
            panorama: false,
        }
    }
}

impl Camera {
    /// The same with lens number `n` of all that are used at its stop (`Make::number`).
    pub fn with_lens(self, n: u32) -> Camera {
        let (make, iris) = Make::number(n, self.fstop);
        let (blades, cat_eye) = iris.unwrap_or((self.blades, self.cat_eye));
        Camera { make, blades, cat_eye, ..self }
    }
    /// Radius of the entrance pupil in cm.
    pub fn pupil(&self) -> f32 {
        self.focal / self.fstop * 0.05
    }
    /// Half-axes of the pupil in cm, across and up. An anamorphic lens keeps
    /// its area.
    pub fn pupil_axes(&self) -> (f32, f32) {
        let k = self.squeeze.sqrt();
        (self.pupil() / k, self.pupil() * k)
    }
    /// Half-width of the picture at unit distance.
    pub fn half_width(&self) -> f32 {
        self.sensor * 0.5 / self.focal
    }
    /// Whether it shows what the `other` does, but for the trembling of a
    /// camera on a tripod: things shift by less than a fortieth of the picture.
    pub fn all_but(&self, other: &Camera) -> bool {
        let ([a, _], [b, _]) = (self.xf, other.xf);
        let turned = (a.x - b.x).len() + (a.z - b.z).len();
        let moved = (a.o - b.o).len() / self.focus[0].min(other.focus[0]);
        let near = |a: f32, b: f32| (a - b).abs() <= 0.01 * a.abs();
        self == other
            || turned + moved < 0.05 * self.half_width()
            && near(self.focal, other.focal)
            && near(self.focus[0], other.focus[0])
            && Camera { xf: other.xf, focal: other.focal, focus: other.focus, ..self.clone() } == *other
    }
    /// The rim of the barrel, which cuts the pupil at `field` half-widths
    /// from the middle of the picture: its radius and how far its centre lies
    /// inwards, both in pupil radii. A lens has just the barrel that its widest stop
    /// needs: a slow one that is open as far as it goes cuts as much as a fast one.
    pub fn barrel(&self, field: f32) -> (f32, f32) {
        let r = (self.fstop / self.make.widest.unwrap_or(WIDE_OPEN)).max(1.0);
        (r, self.cat_eye * field * r)
    }
    /// Share of the pupil that the barrel leaves open at `field`.
    pub fn open_share(&self, field: f32) -> f32 {
        let (r, d) = self.barrel(field);
        if d <= r - 1.0 || d < 1e-4 {
            return 1.0;
        }
        // Overlap of two circles, of radius 1 and `r`, a distance `d` apart.
        let a = ((d * d + 1.0 - r * r) / (2.0 * d)).clamp(-1.0, 1.0).acos();
        let b = ((d * d + r * r - 1.0) / (2.0 * d * r)).clamp(-1.0, 1.0).acos();
        let kite = ((1.0 + r - d) * (d + 1.0 - r) * (d - 1.0 + r) * (d + 1.0 + r)).max(0.0).sqrt();
        (a + r * r * b - 0.5 * kite) / std::f32::consts::PI
    }
    /// Angle covered by half a pixel of a picture `w` pixels wide, radians.
    pub fn half_pixel(&self, w: usize) -> f32 {
        let half = if self.panorama { std::f32::consts::PI } else { self.half_width() };
        half / w as f32
    }
}

/// What pictures are taken on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Response {
    /// Negative film and its print: bright things pale gently, and nothing is
    /// ever quite burnt out.
    Film,
    /// The sensor of a digital camera. Red, green and blue are each full at the
    /// same light: the rim of a bright sky goes from white through yellow.
    Sensor,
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
    /// What the picture is taken on.
    pub response: Response,
    /// Film grain or the noise of a sensor by daylight, 0 none, 1 a pushed
    /// 800-speed stock.
    pub grain: f32,
    /// Veiling glare and highlight bloom.
    pub bloom: f32,
    /// Red glow around burnt highlights from light bouncing in the film base.
    pub halation: f32,
    /// Lamps seen once more, faint and upside down, by light that came back
    /// from the sensor and off the lens: 1 as in a small camera.
    pub ghost: f32,
    /// Darkening of the corners, 1 as the angle of view demands.
    pub vignette: f32,
    /// How much a camera sharpens the finished picture, 1 as those for snapshots do when they are
    /// sold and 0, as in the cinema, not at all.
    pub sharpen: f32,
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
            black: v3(0.0004, 0.00035, 0.0003),
            paper: V3::ONE,
            mono: V3::ZERO,
            response: Response::Film,
            grain: 0.35,
            bloom: 0.3,
            halation: 0.35,
            ghost: 0.0,
            vignette: 0.6,
            sharpen: 0.0,
        }
    }
}
