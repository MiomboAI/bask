//! A measured quantity: its channels and how far off they may be.

use super::kept::{Form, Kept};
use super::plane::{self, Plane};
use em_base::{Fx8, V3};

pub struct Signal<P = Plane> {
    pub c: Vec<P>,
    /// Variance summed over the channels. Few samples tell it badly, so it is
    /// shared among neighbours, and nobody knows better than those around.
    pub var: P,
}

fn shared(var: &Plane) -> Plane {
    let near = var.blur(1);
    near.with(&near.blur(1), f32::max)
}

impl Signal {
    /// Three channels computed per pixel, with their variance.
    pub fn colour(w: usize, h: usize, c: impl Fn(usize) -> V3 + Sync, var: impl Fn(usize) -> f32 + Sync) -> Signal {
        let [r, g, b, var] = plane::each(w, h, |i| {
            let c = c(i);
            [c.x, c.y, c.z, var(i)]
        });
        Signal { c: vec![r, g, b], var: shared(&var) }
    }

    pub fn scalar(w: usize, h: usize, c: impl Fn(usize) -> f32 + Sync, var: impl Fn(usize) -> f32 + Sync) -> Signal {
        let [c, var] = plane::each(w, h, |i| [c(i), var(i)]);
        Signal { c: vec![c], var: shared(&var) }
    }

    /// Mean of the channels.
    pub fn grey(&self) -> Plane {
        let share = 1.0 / self.c.len() as f32;
        let [p] = plane::eights(self.var.w, self.var.h, |x, y| [self.c.iter().fold(Fx8::zero(), |s, c| s + c.load(x, y)) * share]);
        p
    }

    /// To wait in a window.
    pub fn keep(self, form: Form) -> Signal<Kept> {
        Signal { c: self.c.into_iter().map(|c| Kept::new(c, form)).collect(), var: Kept::new(self.var, Form::Amount) }
    }

    /// Pixel `i` of a colour.
    pub fn pixel(&self, i: usize) -> V3 {
        plane::pixel(&self.c, i)
    }
}
