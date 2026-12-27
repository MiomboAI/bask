//! Clouds: heaps with flat bases, streaks of ice high above them, and the
//! even grey deck of a dull day. Lengths are in kilometres.

mod heaps;
mod ice;
mod light;
mod march;

use super::air::Air;
use super::canvas::{Layer, Paint, Tile};
use em_base::{v3, Fx8, V3, V3x8};
use em_field::noise;
use em_scene::Sky;
use heaps::Heaps;
use ice::Ice;
use light::Lamps;
use std::f32::consts::PI;
use std::sync::Arc;

const EARTH: f32 = 6360.0;
/// Beyond this distance the air hides everything.
const FAR: f32 = 140.0;
/// Height at which rising air begins to form heaps.
pub const BASE: f32 = 1.1;

pub struct Clouds {
    air: Arc<Air>,
    sun: V3,
    heaps: Vec<(Heaps, Lamps)>,
    ice: Option<Ice>,
    deck: f32,
    /// Luminance of the deck at the zenith.
    pub grey: V3,
}

/// Distance along a ray from the ground until it is `h` above the round earth.
fn reach(sin: Fx8, h: f32) -> Fx8 {
    let b = sin * EARTH;
    (b * b + (2.0 * EARTH * h + h * h)).sqrt() - b
}

/// Position on a ray, heights measured from the curved ground.
fn at(d: V3x8, t: Fx8) -> V3x8 {
    let flat = d.x * d.x + d.z * d.z;
    V3x8::new(d.x * t, d.y * t + t * t * flat * (0.5 / EARTH), d.z * t)
}

impl Clouds {
    /// Painter for the clouds of `sky`, or none on a clear day.
    pub fn new(sky: &Sky, air: Arc<Air>) -> Option<Clouds> {
        if sky.overcast.max(sky.cumulus).max(sky.broken).max(sky.cirrus) <= 0.0 {
            return None;
        }
        let ground = sky.ground * (air.dome + air.direct * sky.sun.y.max(0.0)) * (1.0 / PI);
        let sheet = |base: f32, size: f32, tall: f32, cover: f32| {
            let h = Heaps::new(base, size, tall, cover, sky.sun, FAR);
            let lamps = Lamps::new(&air, sky.sun, base + 0.2 * size, ground);
            (h, lamps)
        };
        let mut heaps = vec![];
        if sky.cumulus > 0.0 {
            heaps.push(sheet(BASE, 1.7, 0.75, sky.cumulus));
        }
        if sky.broken > 0.0 {
            heaps.push(sheet(2.3, 1.2, 0.35, sky.broken));
        }
        // An overcast sky passes about a third of the light, as measured.
        let grey = (air.dome.luma() + air.direct.luma() * sky.sun.y.max(0.0)) * 0.35 / (PI * 7.0 / 9.0);
        let ice = (sky.cirrus > 0.0).then_some(Ice { much: sky.cirrus, to_sun: sky.sun });
        Some(Clouds { sun: sky.sun, heaps, ice, deck: sky.overcast, grey: v3(0.97, 1.0, 1.05) * grey, air })
    }

    fn deck(&self, d: V3x8, step: f32) -> V3x8 {
        let t = reach(d.y, 1.0);
        let p = d * t;
        let width = t * step / d.y.max(Fx8::splat(0.02));
        let n = noise::fbm::<false>(V3x8::new(p.x * 0.4, Fx8::splat(2.2), p.z * 0.55), width * 0.5, 5, 0.55).v;
        V3x8::splat(self.grey) * ((d.y * 2.0 + 1.0) * (1.0 / 3.0) * (n * 0.28 + 1.0))
    }

    fn look(&self, d: V3x8, step: f32) -> (V3x8, Fx8) {
        let mut out = V3x8::zero();
        let mut pass = Fx8::one();
        // Light of a layer at distance `t` on its way through the air, of
        // which the sun shines on the first `sunlit` km.
        let mut behind_air = |light: V3x8, share: Fx8, t: Fx8, sunlit: Fx8| {
            let (l, s, t, near, d) = (light.to_lanes(), share.to_array(), t.to_array(), sunlit.to_array(), d.to_lanes());
            out += V3x8::from_lanes(|i| {
                if s[i] <= 0.0 {
                    return l[i];
                }
                let (gain, thru) = self.air.shaded(d[i], t[i], near[i]);
                gain * s[i] + thru * l[i]
            });
        };
        for (h, lamps) in &self.heaps {
            let met = h.march(d, step, lamps);
            behind_air(met.light * pass, pass * met.pass.inv(), met.far, h.sunlit(met.far, d.dot(V3x8::splat(self.sun))));
            pass = pass * met.pass;
        }
        if let Some(ice) = &self.ice {
            let (light, thru, t) = ice.look(d, step, &self.air);
            let share = pass * (Fx8::one() - thru);
            behind_air(light * share, share, t, t);
            pass = pass * thru;
        }
        // The deck hides whatever is above it.
        let deck = self.deck(d, step) * (pass * self.deck);
        (out + deck, pass * (1.0 - self.deck))
    }
}

impl Paint for Clouds {
    fn paint(&self, tile: &Tile) -> Vec<Layer> {
        let dirs = tile.directions();
        let mut out = Vec::with_capacity(dirs.len());
        for c in dirs.chunks(8) {
            let d = V3x8::from_lanes(|i| c[i.min(c.len() - 1)]);
            let (light, pass) = self.look(d, tile.step());
            let (l, p) = (light.to_lanes(), pass.to_array());
            out.extend((0..c.len()).map(|i| Layer { light: l[i], pass: p[i] }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;

    /// Light and share of passed light of a cloudy sky with the sun `up`
    /// degrees high, `off` degrees beside it and `high` above the horizon;
    /// and the light of the clear sky there.
    fn seen(up: f32, off: f32, high: f32) -> (f32, f32, f32) {
        let turned = |up: f32, off: f32| {
            let (e, a) = (up.to_radians(), off.to_radians());
            v3(e.cos() * a.sin(), e.sin(), -e.cos() * a.cos())
        };
        let sky = Sky { sun: turned(up, 0.0), cumulus: 0.5, ..Sky::default() };
        let air = Arc::new(Air::new(sky.sun, V3::ONE, sky.haze, sky.ground));
        let d = turned(high, off);
        let clear = air.sky(d).luma();
        let (light, pass) = Clouds::new(&sky, air).expect("clouds").look(V3x8::splat(d), 0.001);
        (light.to_lanes()[0].luma(), pass.to_array()[0], clear)
    }

    /// Brightness of the thick clouds in a band of the sky, relative to the
    /// clear sky beside them.
    fn thick(up: f32, from: f32) -> f32 {
        let all = (0..60).map(|i| seen(up, from + (i % 12) as f32 * 1.5, 5.0 + (i / 12) as f32 * 2.0));
        let mut dense: Vec<f32> = all.filter(|s| s.1 < 0.02).map(|s| s.0 / s.2).collect();
        assert!(dense.len() > 8, "only {} views meet a cloud", dense.len());
        dense.sort_by(f32::total_cmp);
        dense[dense.len() / 2]
    }

    #[test]
    fn clouds_are_dark_against_a_low_sun_and_bright_opposite() {
        let (against, opposite) = (thick(4.0, 6.0), thick(8.0, 160.0));
        assert!(against < 0.6, "{against} of the sky beside them");
        assert!(opposite > 1.5, "{opposite} of the sky beside them");
    }

    #[test]
    fn the_sun_stays_clear() {
        for up in [3.0, 8.0, 20.0, 45.0, 70.0] {
            let (_, pass, _) = seen(up, 0.0, up);
            assert!(pass > 0.95, "only {pass} of the sun {up} degrees up gets through");
        }
    }
}
