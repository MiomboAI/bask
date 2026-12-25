//! Weather: what the `sun`, `moon`, `sky` and `haze` statements add up to.

use crate::ast::{Cmd, Expr, Span, Unit};
use crate::build::Builder;
use crate::error::{err, nearest, Result};
use crate::stage::{direction, Bearing, FROM};
use em_base::{v3, V3};
use em_scene::{Env, Haze, Sky};

/// Wind at the height of the clouds, km/s.
const CLOUD_WIND: V3 = v3(0.011, 0.0, 0.004);

/// Words that set where the light stands: (word, elevation in degrees).
const HEIGHTS: &[(&str, f32)] = &[("low", 9.0), ("high", 62.0), ("golden", 6.0), ("sunset", 2.5), ("dusk", -4.0)];
/// Words that choose the clouds: (word, cumulus, broken, cirrus, overcast).
const CLOUDS: &[(&str, [f32; 4])] = &[
    ("clear", [0.0, 0.0, 0.0, 0.0]),
    ("partly", [0.4, 0.0, 0.35, 0.0]),
    ("cumulus", [0.55, 0.0, 0.0, 0.0]),
    ("broken", [0.0, 0.7, 0.2, 0.0]),
    ("cirrus", [0.0, 0.0, 0.8, 0.0]),
    ("overcast", [0.0, 0.0, 0.0, 1.0]),
    ("cloudy", [0.0, 0.0, 0.0, 1.0]),
];
/// Unless told otherwise the sky is that of an ordinary fine day.
const FINE: [f32; 4] = [0.2, 0.0, 0.4, 0.0];
/// Distance over which `haze` takes half the light, cm.
const FOG: &[(&str, f32)] = &[("thin", 20_000.0), ("thick", 2_500.0)];

impl Builder<'_> {
    /// Gather the statements about light and air outdoors.
    pub(crate) fn air(&mut self, cmds: &[(Cmd, Span)]) -> Result<(Env, Option<Haze>)> {
        let mut sky = Sky { haze: 1.4, ground: V3::splat(0.18), ..Sky::default() };
        let (mut outdoors, mut el, mut az, mut fog) = (false, None, None, None);
        let mut clouds = FINE;
        for (c, _) in cmds {
            let head = c.head.as_str();
            let mut from = Bearing { az: None };
            for a in &c.args {
                let word = match &a.e {
                    Expr::Name(w) => w.as_str(),
                    e => {
                        let v = self.env.value(e, a.span)?;
                        match (head, v.unit(), v.num()) {
                            ("sun" | "moon", Unit::Clock, Some(h)) => {
                                // Up from 6 to 18:30, crossing from right to left.
                                let k = (h - 6.0) / 12.5;
                                el = Some(62.0 * (std::f32::consts::PI * k).sin());
                                az = Some(95.0 - 190.0 * k);
                            }
                            ("sun" | "moon", _, Some(d)) => el = Some(d),
                            ("haze", _, Some(d)) => fog = Some(d),
                            ("sky", _, Some(d)) => sky.haze = d,
                            _ => return err(a.span, format!("{head} does not take this")),
                        }
                        continue;
                    }
                };
                if from.add(word) {
                    az = from.az;
                } else if let Some(h) = HEIGHTS.iter().find(|h| h.0 == word) {
                    el = Some(h.1);
                } else if let Some(k) = CLOUDS.iter().find(|k| k.0 == word) {
                    clouds = k.1;
                    if word == "clear" {
                        sky.haze = 1.0;
                    }
                } else if let Some(f) = FOG.iter().find(|f| f.0 == word) {
                    fog = Some(f.1);
                } else if word == "hazy" {
                    sky.haze = 4.0;
                } else if word == "night" {
                    sky.moon = true;
                } else {
                    let all = HEIGHTS.iter().map(|h| h.0).chain(CLOUDS.iter().map(|k| k.0)).chain(FOG.iter().map(|f| f.0));
                    return err(a.span, match nearest(word, all.chain(["hazy", "night"]).chain(FROM.iter().map(|f| f.0))) {
                        Some(n) => format!("{head} does not know '{word}' (did you mean {n}?)"),
                        None => format!("{head} does not know '{word}'"),
                    });
                }
            }
            match head {
                "haze" => fog = fog.or(Some(8_000.0)),
                "moon" => (outdoors, sky.moon) = (true, true),
                _ => outdoors = true,
            }
        }
        // `haze 80m` reads as the distance at which half the light is lost.
        let haze = fog.map(|d| Haze {
            scatter: V3::splat(0.693 / d),
            absorb: V3::splat(0.02 / d),
            g: 0.6,
            base: 0.0,
            half_height: if outdoors { 4_000.0 } else { f32::INFINITY },
        });
        if !outdoors {
            // Indoors without a set: a dim warm surround.
            return Ok((Env::Uniform(v3(1.12, 0.98, 0.82) * 22.0), haze));
        }
        [sky.cumulus, sky.broken, sky.cirrus, sky.overcast] = clouds;
        sky.sun = direction(az.unwrap_or(-52.0), el.unwrap_or(38.0));
        sky.drift = CLOUD_WIND * self.env.clock.t;
        Ok((Env::Sky(sky), haze))
    }
}
