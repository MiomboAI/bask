//! How a thick thread lies down where it lands: it buckles into loops.
//!
//! Forces along a bent thread (Ribe, Habibi and Bonn, "Liquid rope coiling",
//! 2012) set the size of the loops. In a generous pour these first loops are
//! barely wider than the thread and spin far too fast to see; together they
//! make a stout, slow rope that folds once more, and that is what an eye or a
//! camera notices. Runny liquids do not buckle at all.

use crate::liquid::Liquid;
use crate::stream::waver;
use crate::GRAVITY;
use em_base::{v3, V3};
use std::f32::consts::PI;

/// Loops being laid at some moment.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Coil {
    /// Radius of the loops, and angle reached in the present one.
    pub wide: f32,
    pub phase: f32,
    /// Radius of what is laid down.
    pub rope: f32,
}

impl Coil {
    /// Go on for `dt` with a thread of radius `r` arriving at `speed` after a
    /// fall of `high`.
    pub fn advance(&mut self, liquid: &Liquid, r: f32, speed: f32, high: f32, time: f32, dt: f32) {
        let nu = liquid.viscosity / liquid.density;
        let speed = speed.max(1.0);
        // Bending against inertia, and against weight.
        let first = (nu * r * r / speed).cbrt().min((nu * r * r * speed / GRAVITY).powf(0.25)) / r;
        let buckles = ((2.2 - speed * r / nu) / 1.4).clamp(0.0, 1.0);
        let stout = 1.55 * ((2.5 - first) / 1.5).clamp(0.0, 1.0);
        let rope = r * (1.2 + buckles * (stout - 0.2).max(0.0));
        let wide = buckles * (1.85 * rope).max(first * r) * (1.0 + 0.35 * waver(time * 1.7, 21.0));
        // Low over the ground there is no room to bend: loops shrink with it.
        let wide = wide.min(0.3 * high);
        let pace = r * r * speed / (rope * rope);
        // Radii drift, they do not jump.
        let ease = 1.0 - (-dt / 0.08).exp();
        self.rope += (rope - self.rope) * if self.rope == 0.0 { 1.0 } else { ease };
        self.wide += (wide - self.wide) * ease;
        self.phase += dt * pace / self.wide.max(rope) * (1.0 + 0.3 * waver(time * 2.3, 33.0));
    }

    /// Where on the loop the thread touches down, from its axis.
    pub fn touch(&self) -> V3 {
        v3(self.phase.cos(), 0.0, self.phase.sin()) * self.wide
    }

    /// How far the thread is off its axis `up` above that point: it leads the
    /// loop, having come down ahead of what is laid.
    pub fn lean(&self, up: f32) -> V3 {
        if self.wide < 1e-4 {
            return V3::ZERO;
        }
        let up = up.max(0.0);
        const AHEAD: f32 = 1.2;
        let a = self.phase + AHEAD * (1.0 - (-up * 1.5 / (self.wide * AHEAD)).exp());
        v3(a.cos(), 0.0, a.sin()) * (self.wide * (-(up / (2.4 * self.wide)).powi(2)).exp())
    }

    pub fn mix(&self, o: &Coil, f: f32) -> Coil {
        let m = |a: f32, b: f32| a + (b - a) * f;
        Coil { wide: m(self.wide, o.wide), phase: m(self.phase, o.phase), rope: m(self.rope, o.rope) }
    }
}

/// Speed at which `rate` cm^3/s pass through a thread of radius `r`.
pub fn pace(rate: f32, r: f32) -> f32 {
    rate / (PI * r * r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honey_coils_slowly_enough_to_see_and_syrup_does_not_coil() {
        let after = |visc: f32, rate: f32, r: f32| {
            let liquid = Liquid { density: 1.4, ..Liquid::kitchen(0.1 * visc) };
            let mut c = Coil::default();
            (0..600).for_each(|k| c.advance(&liquid, r, pace(rate, r), 14.0, k as f32 / 600.0, 1.0 / 600.0));
            c
        };
        let honey = after(50.0, 8.0, 0.15);
        let turns = honey.phase / std::f32::consts::TAU;
        assert!(honey.wide > 2.0 * 0.15 && honey.wide < 1.2, "{honey:?}");
        assert!(turns > 1.5 && turns < 8.0, "{turns} loops in a second");
        assert!(after(8.0, 8.0, 0.12).wide < 0.02);
        // It meets the ground where it touches, and hangs straight above.
        assert!((honey.lean(0.0) - honey.touch()).len() < 1e-5);
        assert!(honey.lean(6.0 * honey.wide).len() < 0.01 * honey.wide);
    }
}
