//! What flows.

use crate::GRAVITY;

/// g, cm and s: 1 Pa s is 10 g/(cm s), 1 mN/m is 1 g/s^2.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Liquid {
    pub density: f32,
    pub viscosity: f32,
    pub tension: f32,
    /// Slope at which its edge starts to creep over dry ground.
    pub grip: f32,
    /// Seconds a bubble lasts at its surface.
    pub foam: f32,
}

/// How long, in seconds, a layer has usually lain where it is seen.
const LIES: f32 = 0.2;

impl Liquid {
    /// One from the kitchen, by its viscosity in Pa s. The thick ones are
    /// sugar solutions and pastes, which are heavier than water, and roll on
    /// over dry ground with a steeper front.
    pub fn kitchen(pascal_seconds: f32) -> Liquid {
        let v = pascal_seconds.max(1e-3);
        let sugar = ((v / 0.01).log10() / 3.0).clamp(0.0, 1.0);
        Liquid { density: 1.0 + 0.4 * sugar, viscosity: v * 10.0, tension: 70.0 - 20.0 * sugar, grip: 0.6 + 1.2 * sugar.min(0.5), foam: 0.4 }
    }

    /// How deep it runs down a wall that so many cm^3 per second come down on
    /// every centimetre of width.
    pub fn sheet(&self, flux: f32) -> f32 {
        (3.0 * self.viscosity * flux / (self.density * GRAVITY)).cbrt()
    }

    /// Over what distance tension has evened out a layer so deep by the time
    /// it is looked at. Short waves go first, and soonest where there is much
    /// to flow (Orchard 1962).
    pub fn level(&self, depth: f32) -> f32 {
        (LIES * self.tension * depth.max(0.0).powi(3) / (3.0 * self.viscosity)).powf(0.25)
    }

    /// Capillary length: tension rules over what is smaller, weight over what
    /// is larger.
    pub fn capillary(&self) -> f32 {
        (self.tension / (self.density * GRAVITY)).sqrt()
    }

    /// The same as numbers.
    pub fn numbers(&self) -> [f32; 5] {
        [self.density, self.viscosity, self.tension, self.grip, self.foam]
    }
}
