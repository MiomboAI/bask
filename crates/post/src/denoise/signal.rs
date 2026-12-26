//! A measured quantity: its channels and how far off they may be.

use super::plane::{self, Plane};
use em_base::V3;

pub struct Signal {
    pub c: Vec<Plane>,
    /// Variance summed over the channels. Few samples tell it badly, so it is
    /// shared among neighbours, and nobody knows better than those around.
    pub var: Plane,
}

fn shared(var: Plane) -> Plane {
    let near = var.blur(1);
    near.with(&near.blur(1), f32::max)
}

impl Signal {
    /// Three channels computed per pixel, with their variance.
    pub fn colour(w: usize, h: usize, c: impl Fn(usize) -> V3 + Sync, var: impl Fn(usize) -> f32 + Sync) -> Signal {
        let c = (0..3).map(|k| Plane::from_fn(w, h, |i| c(i)[k])).collect();
        Signal { c, var: shared(Plane::from_fn(w, h, var)) }
    }

    pub fn scalar(w: usize, h: usize, c: impl Fn(usize) -> f32 + Sync, var: impl Fn(usize) -> f32 + Sync) -> Signal {
        Signal { c: vec![Plane::from_fn(w, h, c)], var: shared(Plane::from_fn(w, h, var)) }
    }

    /// The same at half the size, where noise is half as strong.
    pub fn half(&self) -> Signal {
        Signal { c: self.c.iter().map(Plane::half).collect(), var: self.var.half().map(|v| 0.25 * v) }
    }

    /// Mean of the channels.
    pub fn grey(&self) -> Plane {
        let mut p = Plane::new(self.var.w, self.var.h);
        let share = 1.0 / self.c.len() as f32;
        p.fill_rows(|y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = share * self.c.iter().map(|c| c.at(x as isize, y as isize)).sum::<f32>();
            }
        });
        p.pad();
        p
    }

    /// Pixel `i` of a colour.
    pub fn pixel(&self, i: usize) -> V3 {
        plane::pixel(&self.c, i)
    }
}
