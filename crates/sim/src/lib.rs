//! Things that move by physics.
//!
//! A simulation is given meshes, where they are over time, and a few numbers.
//! It advances in fixed ticks from its own beginning and remembers every one,
//! so its state at any moment depends only on its set-up, never on which
//! frames were asked for or how many threads helped.
//!
//! Units are centimetres, grams and seconds: densities are g/cm^3, dynamic
//! viscosities g/(cm s) (1 Pa s = 10), surface tensions g/s^2 (= mN/m).

pub mod air;
pub mod bake;
pub mod banks;
pub mod breeze;
pub mod bubbles;
pub mod cloth;
pub mod coil;
pub mod crown;
pub mod drips;
pub mod eddies;
pub mod edge;
pub mod fall;
pub mod film;
pub mod fizz;
pub mod fog;
pub mod form;
pub mod froth;
pub mod grid;
pub mod ground;
pub mod layers;
pub mod liquid;
pub mod nets;
pub mod plume;
pub mod points;
pub mod pool;
pub mod pour;
pub mod quat;
pub mod rigid;
pub mod sdf;
pub mod sheet;
pub mod shell;
pub mod skin;
pub mod soak;
pub mod specks;
pub mod spray;
pub mod strand;
pub mod stream;
pub mod swim;
pub mod swirl;
pub mod thread;
pub mod vessel;
pub mod waves;
pub mod weave;
pub mod world;

pub use bake::{Bake, Process, RATE};
pub use grid::Grid;
pub use quat::Quat;

/// Free fall, cm/s^2.
pub const GRAVITY: f32 = 981.0;

use em_base::Xf;
use em_geo::Shape;
use std::sync::Arc;

/// Something in the way of a simulation.
#[derive(Clone)]
pub struct Obstacle {
    pub shape: Arc<Shape>,
    /// Object-to-world at tick 0, 1, 2 and so on; the last one stays.
    pub path: Vec<Xf>,
    /// Depth of liquid that goes into it, cm.
    pub soaks: f32,
}

impl Obstacle {
    pub fn still(shape: Arc<Shape>, xf: Xf) -> Obstacle {
        Obstacle { shape, path: vec![xf], soaks: 0.0 }
    }
    pub fn moves(&self) -> bool {
        self.path.len() > 1
    }
    /// Pose `t` seconds after the beginning.
    pub fn at(&self, t: f32) -> Xf {
        let x = (t * RATE).max(0.0);
        let (k, last) = (x as usize, self.path.len() - 1);
        self.path[k.min(last)].lerp(&self.path[(k + 1).min(last)], x.fract())
    }
}
