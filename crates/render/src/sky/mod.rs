//! The outdoors beyond the scene: air, clouds, sun, moon and stars.

mod air;
mod canvas;
mod clouds;
mod stars;

use air::Air;
pub use air::SunDisc;
use canvas::{Canvas, Layer};
use clouds::Clouds;
use crate::env::{texel_dir, EnvMap, SUN_ANGLE};
use em_base::{par, v3, Fx8, Image, V3x8, LANES, V3};
use em_scene::Sky;
use stars::Stars;
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, RwLock};

/// Moonlight relative to sunlight: a quarter of a lux at full moon, tinted
/// towards blue the way film shows it.
const MOON: V3 = v3(1.55e-6, 1.95e-6, 2.6e-6);
/// Detail in which clouds pass before the disc, radians: a dozen cells from its
/// middle to its rim.
const DISC: f32 = SUN_ANGLE / 12.0;
/// Half-width of the cached transmittance grid around the disc, radians, and
/// corners along each side.
const DISC_SPAN: f32 = 1.2 * SUN_ANGLE;
const DISC_SIDE: usize = 29;
/// Distinct wind drifts kept per dome before old entries are dropped.
const DRIFTS: usize = 32;

/// Texels of the map of a sky once around the horizon.
const AROUND: usize = 256;
/// The same for those who only want to know how bright it is there.
const FEW: usize = 64;

/// Share of the sun or moon's light that clouds let through across its disc,
/// cached on a small grid around the disc so shadow rays neither paint fine
/// sky tiles nor look up directions on the whole dome.
pub struct DiscPass {
    sun: V3,
    a: V3,
    b: V3,
    clear: bool,
    pass: [f32; DISC_SIDE * DISC_SIDE],
}

impl DiscPass {
    fn new(clouds: &Clouds, sun: V3, low: f32, drift: V3) -> DiscPass {
        let (a, b) = sun.basis();
        let carry = |d: V3| {
            if d.y <= 1e-3 || drift == V3::ZERO { d } else { (d * (low / d.y) - drift).norm() }
        };
        let mut pass = [1.0f32; DISC_SIDE * DISC_SIDE];
        let at = |k: usize| {
            let (i, j) = (k % DISC_SIDE, k / DISC_SIDE);
            let (u, v) = (i as f32 / (DISC_SIDE - 1) as f32 * 2.0 - 1.0, j as f32 / (DISC_SIDE - 1) as f32 * 2.0 - 1.0);
            carry((sun + (a * u + b * v) * DISC_SPAN).norm())
        };
        for first in (0..pass.len()).step_by(LANES) {
            let end = (first + LANES).min(pass.len());
            let d = V3x8::from_lanes(|l| at((first + l).min(end - 1)));
            let p = clouds.pass(d, DISC).to_array();
            pass[first..end].copy_from_slice(&p[..end - first]);
        }
        let clear = pass.iter().all(|&p| p >= 1.0 - 1e-6);
        DiscPass { sun, a, b, clear, pass }
    }

    /// True when the whole disc is unobstructed by clouds.
    #[inline(always)]
    pub fn is_clear(&self) -> bool {
        self.clear
    }

    /// Share that gets through along `d`, or none if `d` lies outside the grid.
    #[inline(always)]
    pub fn at(&self, d: V3) -> Option<f32> {
        let ahead = d.dot(self.sun);
        if ahead <= 0.0 {
            return None;
        }
        let inv = 1.0 / (ahead * DISC_SPAN);
        let (u, v) = (d.dot(self.a) * inv, d.dot(self.b) * inv);
        if u.abs() > 1.0 || v.abs() > 1.0 {
            return None;
        }
        if self.clear {
            return Some(1.0);
        }
        let step = (DISC_SIDE - 1) as f32 * 0.5;
        let (x, y) = ((u + 1.0) * step, (v + 1.0) * step);
        let (ix, iy) = ((x as usize).min(DISC_SIDE - 2), (y as usize).min(DISC_SIDE - 2));
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let k = iy * DISC_SIDE + ix;
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        Some(mix(mix(self.pass[k], self.pass[k + 1], fx), mix(self.pass[k + DISC_SIDE], self.pass[k + DISC_SIDE + 1], fx), fy))
    }
}

/// A solved sky. Everything in it depends on the weather and the place of
/// the sun only, so one dome serves all frames of a shot.
pub struct Dome {
    air: Arc<Air>,
    sun: V3,
    /// Spectral radiance profile over the solar or lunar disc.
    disc: SunDisc,
    clouds: Option<Canvas>,
    /// Cloud layers kept alongside the canvas for transmittance queries on the
    /// solar or lunar disc without painting full tiles.
    layers: Option<Arc<Clouds>>,
    /// Cached disc transmittance grids by wind drift bits.
    discs: RwLock<Vec<([u32; 3], Arc<DiscPass>)>>,
    /// Height of the lowest of them, km: the wind carries them all as one.
    low: f32,
    stars: Option<Canvas>,
    /// Share of the light taken by an overcast deck, and what lies below the
    /// horizon under it.
    deck: f32,
    dull: V3,
}

impl Dome {
    pub fn new(sky: &Sky) -> Dome {
        let power = if sky.moon { MOON } else { V3::ONE };
        let air = Arc::new(Air::new(sky.sun, power, sky.haze, sky.ground));
        let scale = (1.0 - sky.overcast).max(0.0) / (PI * SUN_ANGLE.sin().powi(2));
        let disc = air.sun_disc(SUN_ANGLE, !sky.moon, scale);
        let dark = sky.moon || sky.sun.y < -0.07;
        let clouds = Clouds::new(sky, air.clone()).map(Arc::new);
        Dome {
            dull: clouds.as_ref().map_or(V3::ZERO, |c| c.grey * 0.33),
            low: clouds.as_ref().map_or(1.0, |c| c.low),
            clouds: clouds.as_ref().map(|c| Canvas::new(c.clone())),
            layers: clouds,
            discs: RwLock::new(vec![]),
            stars: dark.then(|| Canvas::new(Stars::new())),
            deck: sky.overcast,
            sun: sky.sun,
            disc,
            air,
        }
    }

    /// All of it as a map, which lights things and which rough ones mirror.
    pub fn map(&self) -> EnvMap {
        let texel = TAU / AROUND as f32;
        [&self.clouds, &self.stars].into_iter().flatten().for_each(|c| c.complete(texel));
        EnvMap::paint(AROUND, AROUND / 2, |d| self.radiance(d, Fx8::splat(texel), V3::ZERO))
    }

    /// The same with few texels, for which nothing has to be painted before.
    pub fn rough_map(&self) -> EnvMap {
        let (w, h, texel) = (FEW, FEW / 2, TAU / FEW as f32);
        let eight = |x: usize, y: usize| {
            let d = V3x8::from_lanes(|l| texel_dir(x + l, y, w, h));
            let mut back = self.air.sky8(d);
            if y >= h / 2 {
                return V3x8::mix(back, V3x8::splat(self.dull), Fx8::splat(self.deck)).to_lanes();
            }
            if let Some(s) = &self.stars {
                back += s.glance(d, texel).0;
            }
            let (light, pass) = self.clouds.as_ref().map_or((V3x8::zero(), Fx8::one()), |c| c.glance(d, texel));
            (light + back * pass).to_lanes()
        };
        let rows = par::map(h, |y| (0..w).step_by(LANES).flat_map(|x| eight(x, y)).collect::<Vec<_>>());
        EnvMap::new(Image { w, h, px: rows.concat() })
    }

    /// Radiance from directions `d` resolved to about `width` radians, without
    /// the disc of the sun. The wind has moved the clouds by `drift` km.
    pub fn radiance(&self, d: V3x8, width: Fx8, drift: V3) -> V3x8 {
        let look = |c: &Canvas, ways: [V3; LANES]| {
            let width = width.to_array();
            let all: [Layer; LANES] = std::array::from_fn(|l| c.at(ways[l], width[l]));
            (V3x8::from_lanes(|l| all[l].light), Fx8::from_array(all.map(|l| l.pass)))
        };
        let mut back = self.air.sky8(d);
        if let Some(s) = &self.stars {
            back += look(s, d.to_lanes()).0;
        }
        let below = V3x8::mix(back, V3x8::splat(self.dull), Fx8::splat(self.deck));
        let above = self.clouds.as_ref().map_or(back, |c| {
            let (light, pass) = look(c, d.to_lanes().map(|d| self.carry(d, drift)));
            light + back * pass
        });
        V3x8::select(d.y.le(Fx8::zero()), below, above)
    }

    /// Cached transmittance across the disc of the sun or moon after wind `drift`.
    pub fn sun_pass(&self, drift: V3) -> Option<Arc<DiscPass>> {
        let layers = self.layers.as_ref()?;
        let key = [drift.x.to_bits(), drift.y.to_bits(), drift.z.to_bits()];
        if let Some((_, found)) = self.discs.read().unwrap().iter().find(|(k, _)| *k == key) {
            return Some(found.clone());
        }
        let built = Arc::new(DiscPass::new(layers, self.sun, self.low, drift));
        let mut cache = self.discs.write().unwrap();
        if let Some((_, found)) = cache.iter().find(|(k, _)| *k == key) {
            return Some(found.clone());
        }
        if cache.len() >= DRIFTS {
            cache.clear();
        }
        cache.push((key, built.clone()));
        Some(built)
    }

    /// Share of the light of the sun or the moon that the clouds let through on
    /// its way along `d`, a direction to some place on the disc.
    pub fn unclouded(&self, d: V3, drift: V3) -> f32 {
        let Some(layers) = &self.layers else { return 1.0 };
        if let Some(pass) = self.sun_pass(drift).and_then(|disc| disc.at(d)) {
            return pass;
        }
        layers.pass(V3x8::splat(self.carry(d, drift)), DISC).lane(0)
    }

    /// Light added and light let through by the air in front of something
    /// `dist` cm away in direction `d`.
    pub fn between(&self, d: V3, dist: f32) -> (V3, V3) {
        let (gain, pass) = self.air.between(d, dist * 1e-5);
        (gain.mix(self.dull * (V3::ONE - pass), self.deck), pass)
    }

    /// Illuminance of the direct light at the ground, lux.
    pub fn direct(&self) -> V3 {
        self.air.direct * (1.0 - self.deck).max(0.0)
    }

    /// Radiance profile over the disc of the sun or moon.
    pub fn sun_disc(&self) -> &SunDisc {
        &self.disc
    }

    /// Where the piece of cloud now seen along `d` was before the wind moved it.
    fn carry(&self, d: V3, drift: V3) -> V3 {
        if d.y <= 1e-3 || drift == V3::ZERO {
            return d;
        }
        (d * (self.low / d.y) - drift).norm()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dome(sky: Sky) -> Dome {
        Dome::new(&Sky { sun: v3(0.0, 0.2, -1.0).norm(), moon: true, ..sky })
    }

    /// Share of the light of the disc that gets through.
    fn share(d: &Dome, drift: V3) -> f32 {
        let sun = v3(0.0, 0.2, -1.0).norm();
        let (a, b) = sun.basis();
        let on = |k: usize| {
            let (r, (s, c)) = (((k as f32 + 0.5) / 64.0).sqrt() * SUN_ANGLE, (k as f32 * 2.4).sin_cos());
            d.unclouded((sun + (a * c + b * s) * r).norm(), drift)
        };
        (0..64).map(on).sum::<f32>() / 64.0
    }

    /// The veil before the moon takes from its light, on the ground as well as in
    /// the picture, and passes on with the wind.
    #[test]
    fn clouds_dim_the_disc() {
        let (clear, torn) = (dome(Sky::default()), dome(Sky { torn: 0.5, ..Sky::default() }));
        assert_eq!(share(&clear, V3::ZERO), 1.0);
        let (now, later) = (share(&torn, V3::ZERO), share(&torn, v3(1.0, 0.0, 1.0)));
        assert!((0.1..0.9).contains(&now) && (now - later).abs() > 0.05, "{now} {later}");
    }

    /// Above the horizon and below it, through clouds and at stars, each as wide as
    /// it is.
    #[test]
    fn eight_looks_at_once_see_what_each_sees_alone() {
        let d = dome(Sky { torn: 0.5, overcast: 0.3, ..Sky::default() });
        let ways = V3x8::from_lanes(|l| v3(0.1 * l as f32, 0.12 * l as f32 - 0.2, -1.0).norm());
        let (widths, drift) = (Fx8::from_array(std::array::from_fn(|l| 0.004 * (l + 1) as f32)), v3(1.0, 0.0, 1.0));
        let all = d.radiance(ways, widths, drift).to_lanes();
        let each = std::array::from_fn(|l| d.radiance(V3x8::splat(ways.lane(l)), Fx8::splat(widths.lane(l)), drift).lane(0));
        assert_eq!(all, each);
        // Below the horizon there are no clouds, but it is dull under them.
        let (below, clear) = (all[0], d.air.sky(ways.lane(0)));
        assert!((below - clear.mix(d.dull, 0.3)).len() < 1e-5 * below.len() && below != clear, "{below:?} {clear:?}");
        // Above it stars and air shine through clouds that have gone with the wind.
        let (way, width) = (ways.lane(7), widths.lane(7));
        let [stars, clouds] = [(&d.stars, way), (&d.clouds, d.carry(way, drift))].map(|(c, way)| c.as_ref().expect("both are there").at(way, width));
        let want = clouds.light + (d.air.sky(way) + stars.light) * clouds.pass;
        assert!((all[7] - want).len() < 1e-5 * want.len(), "{:?} {want:?}", all[7]);
    }

    /// Asking how much of the disc clouds let through agrees with the cloud
    /// canvas without painting any tiles on the dome.
    #[test]
    fn unclouded_matches_clouds_without_painting_tiles() {
        let sun = v3(0.0, 0.2, -1.0).norm();
        let (a, b) = sun.basis();
        for sky in [
            Sky { sun, moon: true, torn: 0.5, ..Sky::default() },
            Sky { sun, cumulus: 0.3, cirrus: 0.5, ..Sky::default() },
            Sky { sun, broken: 0.4, overcast: 0.3, ..Sky::default() },
        ] {
            let d = Dome::new(&sky);
            for drift in [V3::ZERO, v3(0.6, 0.0, -0.4)] {
                let mut got = vec![];
                for k in 0..32 {
                    let (r, (s, c)) = (((k as f32 + 0.5) / 32.0).sqrt() * SUN_ANGLE, (k as f32 * 2.4).sin_cos());
                    let way = (sun + (a * c + b * s) * r).norm();
                    got.push((way, d.unclouded(way, drift)));
                }
                assert_eq!(d.clouds.as_ref().unwrap().painted(), 0);
                for (way, pass) in got {
                    let direct = d.layers.as_ref().unwrap().pass(V3x8::splat(d.carry(way, drift)), DISC).lane(0);
                    assert!((pass - direct).abs() < 0.03, "{pass} vs {direct}");
                }
            }
        }
    }

    /// The same wind takes ice at nine kilometres past the eye more slowly than
    /// heaps at one.
    #[test]
    fn high_clouds_seem_slow() {
        let moved = |sky: Sky| {
            let d = v3(0.3, 0.5, -0.8).norm();
            (dome(sky).carry(d, v3(0.1, 0.0, 0.0)) - d).len()
        };
        let (heaps, ice) = (moved(Sky { cumulus: 0.5, ..Sky::default() }), moved(Sky { cirrus: 0.8, ..Sky::default() }));
        assert!(heaps > 6.0 * ice && ice > 0.0, "{heaps} {ice}");
    }
}
