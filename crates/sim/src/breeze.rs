//! Moving air as something light that hangs in it feels it: a mean flow, the
//! eddies that drift along with it, and how it pushes a surface.

use crate::RATE;
use em_base::{v3, Fx8, V3x8, V3};
use em_field::noise;
use std::f32::consts::PI;
use std::sync::Arc;

/// g/cm^3.
const DENSITY: f32 = 0.0012;
/// Force on a plate that stands square in the flow, as a share of the
/// pressure of the air stopping.
const SQUARE: f32 = 1.2;
/// Eddies: their size in cm and their share of the unrest.
const EDDIES: [(f32, f32); 2] = [(75.0, 0.62), (24.0, 0.34)];

/// Mean flow in cm/s at a time.
pub type Flow = Arc<dyn Fn(f32) -> V3 + Send + Sync>;

#[derive(Clone)]
pub struct Breeze {
    flow: Flow,
    /// Speed of the eddies as a share of that of the flow.
    unrest: f32,
    now: V3,
    /// How far the air has come since the beginning.
    gone: V3,
    /// Air that has to move along with a cloth, g/cm^2.
    pub load: f32,
}

impl Breeze {
    /// `waves` is how long those are in cm that it makes in a cloth. On both
    /// sides the air gives way as deep as they are long over two pi. Without
    /// that weight a light cloth would flap like a much smaller one.
    pub fn new(flow: Flow, unrest: f32, waves: f32) -> Breeze {
        Breeze { now: flow(0.0), flow, unrest, gone: V3::ZERO, load: DENSITY * waves / PI }
    }

    /// Still air, for a cloth that comes to rest: only its wrinkles move any.
    pub fn still() -> Breeze {
        Breeze::new(Arc::new(|_| V3::ZERO), 0.0, 8.0)
    }

    /// Go on by a tick, to `time`.
    pub fn tick(&mut self, time: f32) {
        self.now = (self.flow)(time);
        self.gone += self.now / RATE;
    }

    pub fn speed(&self) -> f32 {
        self.now.len()
    }

    /// Velocity of the air at `p`.
    #[inline(always)]
    pub fn at(&self, p: V3x8) -> V3x8 {
        let speed = self.now.len() * self.unrest;
        let mut all = V3x8::splat(self.now);
        if speed > 0.0 {
            let p = p - V3x8::splat(self.gone);
            for (size, share) in EDDIES {
                let swirl = noise::gradient::<true>(p / size + V3x8::splat(v3(3.1, 7.7, size))).1;
                all = all + swirl * (speed * share);
            }
        }
        all
    }
}

/// How firmly air that flows past a surface with normal `n` takes hold of it:
/// the push along `n` per area and per speed at which the two meet, in
/// g/(cm^2 s). Air that glides along it lifts it like a thin wing, air that
/// meets it squarely is stopped.
#[inline(always)]
pub fn grip(flow: V3x8, n: V3x8) -> Fx8 {
    let (speed, meets) = (flow.len(), flow.dot(n).abs());
    speed * speed / (speed + meets * (2.0 * PI / SQUARE - 1.0) + 1e-6) * (PI * DENSITY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plate_is_pushed_and_a_wing_is_lifted() {
        let n = V3x8::splat(V3::Z);
        let push = |v: V3| (grip(V3x8::splat(v), n) * v.z).lane(0) / (0.5 * DENSITY * v.len2());
        assert!((push(v3(0.0, 0.0, 300.0)) - SQUARE).abs() < 0.01);
        // Two pi times the angle while it is small.
        assert!((push(v3(300.0, 0.0, 3.0)) - 0.0603).abs() < 0.003, "{}", push(v3(300.0, 0.0, 3.0)));
    }

    #[test]
    fn eddies_come_along_with_the_flow() {
        let mut b = Breeze::new(Arc::new(|_| v3(120.0, 0.0, 0.0)), 0.3, 50.0);
        let at = |b: &Breeze, x: f32| b.at(V3x8::splat(v3(x, 40.0, 5.0))).lane(0);
        let before = at(&b, 10.0);
        (0..30).for_each(|k| b.tick(k as f32 / RATE));
        assert!((at(&b, 70.0) - before).len() < 0.5 && (at(&b, 10.0) - before).len() > 3.0);
        assert_eq!(Breeze::still().at(V3x8::splat(V3::ONE)).lane(3), V3::ZERO);
    }
}
