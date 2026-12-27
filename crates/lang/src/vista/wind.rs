//! Wind over the land. Gusts are swells of moving air some metres across that
//! travel with the wind, so a meadow shows them as waves.

use em_base::{hash, v3, V3};
use std::f32::consts::TAU;

/// Wind near the ground.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Wind {
    /// Horizontal unit vector the air moves towards.
    pub dir: V3,
    /// Mean speed in m/s, if the film says.
    pub speed: Option<f32>,
}

impl Default for Wind {
    fn default() -> Self {
        Wind { dir: v3(0.93, 0.0, 0.36), speed: None }
    }
}

/// Smooth noise in [0, 1] over the plane, one value per unit cell.
fn swell(x: f32, z: f32, seed: u32) -> f32 {
    let (i, j) = (x.floor(), z.floor());
    let (u, v) = (x - i, z - j);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let at = |a: i32, b: i32| {
        let (x, z) = ((i as i32 + a) as u32, (j as i32 + b) as u32);
        hash::unit(hash::combine(hash::combine(seed, x), z))
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(mix(at(0, 0), at(1, 0), u), mix(at(0, 1), at(1, 1), u), v)
}

/// Over land when nothing is said, m/s: outdoors nothing is ever quite still.
const LIGHT: f32 = 2.2;
/// What a stem remembers of the wind: share of the critical damping, swings
/// until it has forgotten, and moments looked at in that time.
const DAMPED: f32 = 0.16;
const SWINGS: f32 = 1.75;
const PAST: usize = 14;

/// At the height of clouds, m/s: what blows there on the calmest day, and how
/// much more for every m/s at the ground. The drag of the ground turns the wind,
/// so up there it comes from further round the compass, radians.
const ALOFT: (f32, f32) = (6.0, 1.6);
const VEER: f32 = 0.6;

impl Wind {
    /// Velocity of the air that carries the clouds, m/s.
    pub fn aloft(&self) -> V3 {
        let (s, c) = VEER.sin_cos();
        let right = v3(-self.dir.z, 0.0, self.dir.x);
        (self.dir * c + right * s) * (ALOFT.0 + ALOFT.1 * self.over_land())
    }

    pub fn over_land(&self) -> f32 {
        self.speed.unwrap_or(LIGHT)
    }

    /// How fast it blows at `p` at time `t`, in m/s.
    pub fn gust(&self, p: V3, t: f32) -> f32 {
        let speed = self.over_land();
        if speed <= 0.0 {
            return 0.0;
        }
        // Gusts outrun the mean wind; metres.
        let q = (p * 0.01) - self.dir * (speed * 1.4 * t);
        let side = v3(-self.dir.z, 0.0, self.dir.x);
        let (a, b) = (q.dot(self.dir), q.dot(side));
        let gust = 0.55 * swell(a / 4.5, b / 9.0, 1) + 0.45 * swell(a / 1.3 + 7.3, b / 1.9, 2);
        speed * (0.35 + 0.95 * (gust * 1.9 - 0.45).clamp(0.0, 1.4))
    }

    /// Velocity, cm/s, with which air near the ground carries along what sinks
    /// through it at `speed` cm/s.
    pub fn drift(&self, speed: f32) -> V3 {
        // A breath of air at least, where nothing is said.
        self.dir * self.speed.map_or(0.25 * speed.abs(), |v| 50.0 * v)
    }

    /// How far something soft at `p` leans at time `t`, as the tangent of the
    /// angle in x and z. Each stem is a spring with a pitch of its own: gusts
    /// push it over, it swings back and past, and comes to rest.
    pub fn lean(&self, p: V3, t: f32, id: u64) -> V3 {
        let own = |k: u32| hash::unit(hash::combine(id as u32 ^ (id >> 32) as u32, k));
        let pitch = TAU * (0.8 + 1.5 * own(0));
        let step = SWINGS * TAU / pitch / PAST as f32;
        let (mut push, mut all) = (0.0, 0.0);
        for k in 0..PAST {
            let ago = (k as f32 + 0.5) * step;
            let still = (-DAMPED * pitch * ago).exp() * (pitch * ago).sin();
            push += still * self.gust(p, t - ago);
            all += still;
        }
        let side = v3(-self.dir.z, 0.0, self.dir.x);
        let along = 0.10 * (0.7 + 0.6 * own(1)) * (push / all).max(-0.5 * LIGHT);
        // Eddies behind its neighbours push it to the sides.
        let across = 0.03 * self.gust(p + side * 340.0, t) * (pitch * 0.83 * t + TAU * own(2)).sin();
        self.dir * (along / (1.0 + along.abs())) + side * across
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clouds_move_on_a_calm_day_too_and_not_quite_with_the_wind_below() {
        for speed in [0.0, 3.0, 11.0] {
            let v = Wind { dir: V3::X, speed: Some(speed) }.aloft();
            let turn = (v.z / v.x).atan();
            assert!(v.len() > (1.2 * speed).max(4.0) && (0.2..0.9).contains(&turn), "{v:?}");
        }
    }

    #[test]
    fn gusts_travel_downwind_and_never_jump() {
        let w = Wind { dir: V3::X, speed: Some(5.0) };
        let mean = |x: f32, t: f32| (0..40).map(|k| w.lean(v3(x, 0.0, k as f32 * 7.0), t, 0).x).sum::<f32>() / 40.0;
        // The pattern of now is found a second later seven metres on.
        let here: Vec<f32> = (0..60).map(|k| mean(k as f32 * 50.0, 2.0)).collect();
        let moved: Vec<f32> = (0..60).map(|k| mean(k as f32 * 50.0 + 700.0, 3.0)).collect();
        let same: f32 = here.iter().zip(&moved).map(|(a, b)| (a - b).abs()).sum::<f32>() / 60.0;
        let spread = here.iter().fold(0.0f32, |m, v| m.max(*v)) - here.iter().fold(9.0f32, |m, v| m.min(*v));
        assert!(same < 0.35 * spread, "{same} {spread}");
        for k in 0..400 {
            let (a, b) = (w.lean(V3::ZERO, k as f32 * 0.02, 5), w.lean(V3::ZERO, k as f32 * 0.02 + 0.02, 5));
            assert!((a - b).len() < 0.1);
        }
    }
}
