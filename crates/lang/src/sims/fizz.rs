//! A drink that sparkles: `tumbler with soda 80%`.

use super::Order;
use crate::group::Piece;
use crate::material::Mat;
use em_geo::Shape;
use em_sim::vessel::Vessel;
use em_sim::{bubbles, fizz};
use std::sync::Arc;

/// Bubbles that rise in a liquid at rest, in the coordinates of its group.
pub struct Fizz {
    pub vessel: Arc<Vessel>,
    /// Height of the liquid over the floor.
    pub level: f32,
    /// How much it sparkles: 1 is water that was just opened.
    pub much: f32,
    pub mats: Arc<[Mat]>,
}

impl Fizz {
    /// All of them at time `t`, on their way for as long as the shutter is
    /// `open`.
    pub(super) fn at(&self, o: &Order, t: f32, open: f32) -> Piece {
        let at = |t: f32| fizz::strings(&self.vessel, self.level, self.much, o.id as u32, t);
        Piece {
            shape: Arc::new(Shape::new(bubbles::spheres(&at(t), &at(t + open)))),
            xf: o.xf,
            mats: self.mats.clone(),
            id: o.id,
            light: None,
            no_shadow: false,
            off_camera: false,
            slight: false,
        }
    }
}
