//! A measured quantity: its channels and how far off they may be.

use super::plane::{self, Plane};
use em_base::V3;

pub struct Signal {
    pub c: Vec<Plane>,
    /// Variance summed over the channels. Few samples tell it badly, so it is
    /// shared among neighbours.
    pub var: Plane,
}

impl Signal {
    /// Three channels computed per pixel, with their variance.
    pub fn colour(w: usize, h: usize, c: impl Fn(usize) -> V3 + Sync, var: impl Fn(usize) -> f32 + Sync) -> Signal {
        let c = (0..3).map(|k| Plane::from_fn(w, h, |i| c(i)[k])).collect();
        Signal { c, var: Plane::from_fn(w, h, var).blur(1) }
    }

    pub fn scalar(w: usize, h: usize, c: impl Fn(usize) -> f32 + Sync, var: impl Fn(usize) -> f32 + Sync) -> Signal {
        Signal { c: vec![Plane::from_fn(w, h, c)], var: Plane::from_fn(w, h, var).blur(1) }
    }

    /// Pixel `i` of a colour.
    pub fn pixel(&self, i: usize) -> V3 {
        plane::pixel(&self.c, i)
    }
}
