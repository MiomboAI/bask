//! Wind over the land. Gusts are swells of moving air some metres across that
//! travel with the wind, so a meadow shows them as waves.

use em_base::{hash, v3, V3};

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
pub(super) const LIGHT: f32 = 2.2;
/// Gusts and the smaller ones they carry: metres along the wind and across it,
/// and their share.
const GUSTS: [(f32, f32, f32); 2] = [(7.0, 5.0, 0.7), (2.1, 1.6, 0.3)];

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

    /// How fast gusts travel over the ground, m/s: they come from higher up,
    /// where it blows harder.
    fn travels(&self) -> f32 {
        1.0 + 1.2 * self.over_land()
    }

    /// How fast it blows at `p` at time `t`, in m/s. It nearly calms down
    /// between gusts.
    pub fn gust(&self, p: V3, t: f32) -> f32 {
        let speed = self.over_land();
        if speed <= 0.0 {
            return 0.0;
        }
        let q = (p * 0.01) - self.dir * (self.travels() * t);
        let side = v3(-self.dir.z, 0.0, self.dir.x);
        let (a, b) = (q.dot(self.dir), q.dot(side));
        let gust: f32 = (0..).zip(GUSTS).map(|(k, (long, wide, share))| share * swell(a / long + 7.3 * k as f32, b / wide, k + 1)).sum();
        speed * (0.25 + (2.5 * gust - 0.5).clamp(0.0, 1.6))
    }

    /// How much harder it blows `high` cm above the ground than near it.
    pub fn stronger_at(high: f32) -> f32 {
        (high / 200.0).max(1.0).powf(0.3)
    }

    /// Velocity, cm/s, with which air near the ground carries along what sinks
    /// through it at `speed` cm/s.
    pub fn drift(&self, speed: f32) -> V3 {
        // A breath of air at least, where nothing is said.
        self.dir * self.speed.map_or(0.25 * speed.abs(), |v| 50.0 * v)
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
    fn gusts_travel_downwind_with_calms_between_them() {
        let w = Wind { dir: V3::X, speed: Some(5.0) };
        let mean = |x: f32, t: f32| (0..40).map(|k| w.gust(v3(x, 0.0, k as f32 * 7.0), t)).sum::<f32>() / 40.0;
        // The pattern of now is found a second later seven metres on.
        let here: Vec<f32> = (0..60).map(|k| mean(k as f32 * 50.0, 2.0)).collect();
        let moved: Vec<f32> = (0..60).map(|k| mean(k as f32 * 50.0 + 700.0, 3.0)).collect();
        assert!(here.iter().zip(&moved).all(|(a, b)| (a - b).abs() < 0.02), "{here:?} {moved:?}");
        // In one place it blows now half as hard as usual and now half as hard
        // again, but on the whole as hard as the film says.
        let there: Vec<f32> = (0..4000).map(|k| w.gust(V3::ZERO, k as f32 * 0.05)).collect();
        let share = |hit: fn(f32) -> bool| there.iter().filter(|v| hit(**v)).count() as f32 / there.len() as f32;
        let (calm, strong) = (share(|v| v < 2.5), share(|v| v > 7.5));
        let usual = there.iter().sum::<f32>() / there.len() as f32;
        assert!(calm > 0.08 && strong > 0.08 && (usual / 5.0 - 1.0).abs() < 0.15, "{calm} {strong} {usual}");
    }
}
