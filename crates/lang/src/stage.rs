//! Light, air and finish: `light`, `sun`, `sky`, `haze`, `look`.

use crate::args::Cursor;
use crate::ast::{Cmd, Expr, Span, Unit};
use crate::build::{Builder, Names};
use crate::error::{err, nearest, Result};
use crate::eval::named_color;
use crate::group::Group;
use crate::lamps::white;
use em_base::{v3, Xf, V3};
use em_scene::{Env, Haze, LightShape, Look, Sky};

/// Illuminance of a light of strength 0 on the subject, lux. Exposure is
/// automatic, so this only matters next to practical lamps.
const KEY_LUX: f32 = 1500.0;

/// Direction words shared by lights and the sun: (word, azimuth).
const FROM: &[(&str, f32)] = &[("front", 0.0), ("left", -68.0), ("right", 68.0), ("back", 180.0)];

/// Azimuth from words: "back left" lies between back and left.
struct Bearing {
    az: Option<f32>,
}

impl Bearing {
    fn add(&mut self, w: &str) -> bool {
        let Some((_, a)) = FROM.iter().find(|f| f.0 == w) else { return false };
        self.az = Some(match self.az {
            None => *a,
            Some(180.0) => a.signum() * 142.0,
            Some(b) if *a == 180.0 => b.signum() * 142.0,
            Some(b) => (b + a) * 0.55,
        });
        true
    }
}

fn direction(az: f32, el: f32) -> V3 {
    let (a, e) = (az.to_radians(), el.to_radians());
    v3(a.sin() * e.cos(), e.sin(), a.cos() * e.cos())
}

impl Builder<'_> {
    /// One `light` statement: a fixture aimed at `aim` from the direction the
    /// words describe, scaled to `reach`.
    pub(crate) fn light(&mut self, c: &Cmd, at: Span, aim: V3, reach: f32, names: &Names) -> Result<Group> {
        let mut from = Bearing { az: None };
        let (mut el, mut size, mut stops, mut kelvin) = (38.0, 0.55, 0.0, 5200.0);
        let mut tint = None;
        let mut fixture: Option<String> = None;
        let mut far = 1.0;
        for a in &c.args {
            let Expr::Name(w) = &a.e else {
                let v = self.env.value(&a.e, a.span)?;
                match (v.unit(), v.num()) {
                    (Unit::Kelvin, Some(k)) => kelvin = k,
                    (_, Some(s)) => stops = s,
                    _ => match v {
                        crate::value::Val::Color(_) => tint = v.v3(),
                        _ => return err(a.span, "light takes stops (-1), a temperature (3200K) or a colour"),
                    },
                }
                continue;
            };
            if from.add(w) {
                continue;
            }
            match w.as_str() {
                "low" => el = 10.0,
                "high" => el = 58.0,
                "top" => el = 84.0,
                "soft" | "big" => size = 1.1,
                "hard" | "small" => size = 0.12,
                "strip" => size = -0.9,
                "warm" => kelvin = 3100.0,
                "cool" => kelvin = 7800.0,
                "near" => far = 0.6,
                "far" => far = 2.0,
                _ if named_color(w).is_some() => tint = named_color(w),
                _ if self.lib.defs.contains_key(w) => fixture = Some(w.clone()),
                _ => {
                    let all = FROM.iter().map(|f| f.0);
                    let all = all.chain(["low", "high", "top", "soft", "hard", "strip", "warm", "cool", "near", "far"]);
                    return err(a.span, match nearest(w, all.chain(self.lib.defs.keys().map(|s| s.as_str()))) {
                        Some(n) => format!("light does not know '{w}' (did you mean {n}?)"),
                        None => format!("light does not know '{w}'"),
                    });
                }
            }
        }
        let color = tint.map_or(white(kelvin), |c| c / c.luma().max(1e-6));
        let dir = direction(from.az.unwrap_or(-50.0), el);
        let dist = reach * 5.0 * far;
        let (mut g, upright) = match fixture {
            Some(name) => {
                let cmd = Cmd { head: name, args: vec![], body: vec![], bind: None };
                (self.placed(&cmd, at, None, names)?.all, true)
            }
            None => {
                let (w, h) = if size < 0.0 { (dist * 0.1, dist * -size) } else { (dist * size, dist * size * 1.2) };
                let e = |v: f32| Expr::Num(v, Unit::Length);
                let arg = |e: Expr| crate::ast::Arg { e, span: at };
                let args = vec![arg(Expr::Tuple(vec![e(w), e(h)])), arg(Expr::Name("hidden".into()))];
                let cmd = Cmd { head: "panel".into(), args, body: vec![], bind: None };
                (self.placed(&cmd, at, None, names)?.all, false)
            }
        };
        // Fixtures are modelled facing +z; turn them towards the subject.
        let b = g.bounds();
        if upright {
            // Windows and lamps keep their size relative to the subject.
            let k = dist * 0.62 / b.size().x.max(b.size().y).max(1e-3);
            g.transform(&Xf::scale(V3::splat(k)));
        }
        let c0 = g.bounds().center();
        let back = if upright { v3(dir.x, 0.0, dir.z).norm() } else { dir };
        let frame = Xf::look_at(V3::ZERO, -back, V3::Y);
        // `look_at` points -z at the target, fixtures shine along +z.
        let turn = Xf { x: frame.x * -1.0, y: frame.y, z: frame.z * -1.0, o: V3::ZERO };
        g.transform(&(Xf::translate(aim + dir * dist) * turn * Xf::translate(-c0)));
        // Same illuminance whatever the size and distance.
        let lux: f32 = g
            .lights
            .iter()
            .map(|l| {
                let (c, n, area) = match l.shape {
                    LightShape::Rect { c, u, v } => (c, u.cross(v).norm(), 4.0 * u.cross(v).len()),
                    LightShape::Disc { c, n, r } => (c, n, std::f32::consts::PI * r * r),
                    LightShape::Sphere { c, r } => (c, (aim - c).norm(), std::f32::consts::PI * r * r),
                    _ => return 0.0,
                };
                let d = aim - c;
                l.emit.luma() * area * d.norm().dot(n).max(0.0) / d.len2()
            })
            .sum();
        let k = KEY_LUX * 2f32.powf(stops) / lux.max(1e-9);
        for l in &mut g.lights {
            l.emit = color * (l.emit.luma() * k);
        }
        g.set = true;
        Ok(g)
    }

    /// `sun`, `sky` and `haze` statements, gathered into the environment.
    pub(crate) fn air(&mut self, cmds: &[(Cmd, Span)]) -> Result<(Env, Option<Haze>)> {
        let mut sun: Option<V3> = None;
        let (mut haze_load, mut overcast) = (1.4, 0.0);
        let mut ground = V3::splat(0.18);
        let mut sky = false;
        let mut fog = None;
        let mut night = false;
        for (c, _) in cmds {
            let mut from = Bearing { az: None };
            let (mut el, mut clock) = (None, None);
            for a in &c.args {
                let word = match &a.e {
                    Expr::Name(w) => w.as_str(),
                    e => {
                        let v = self.env.value(e, a.span)?;
                        match (c.head.as_str(), v.unit(), v.num()) {
                            ("sun", Unit::Clock, Some(h)) => clock = Some(h),
                            ("sun", _, Some(d)) => el = Some(d),
                            ("haze", _, Some(d)) => fog = Some(d),
                            ("sky", _, Some(d)) => haze_load = d,
                            _ => return err(a.span, format!("{} does not take this", c.head)),
                        }
                        continue;
                    }
                };
                if from.add(word) {
                    continue;
                }
                match word {
                    "low" => el = Some(9.0),
                    "high" => el = Some(62.0),
                    "clear" => haze_load = 1.2,
                    "hazy" => haze_load = 4.0,
                    "overcast" | "cloudy" => overcast = 1.0,
                    "partly" => overcast = 0.45,
                    "sunset" | "golden" => el = Some(5.0),
                    "dusk" => el = Some(-3.0),
                    "night" => night = true,
                    "thin" => fog = Some(20_000.0),
                    "thick" => fog = Some(2_500.0),
                    _ => {
                        let all = ["low", "high", "clear", "hazy", "overcast", "partly", "sunset", "dusk", "night", "thin", "thick"];
                        return err(a.span, match nearest(word, all.into_iter().chain(FROM.iter().map(|f| f.0))) {
                            Some(n) => format!("{} does not know '{word}' (did you mean {n}?)", c.head),
                            None => format!("{} does not know '{word}'", c.head),
                        });
                    }
                }
            }
            match c.head.as_str() {
                "haze" => {
                    fog = fog.or(Some(8_000.0));
                    continue;
                }
                _ => sky = true,
            }
            if let Some(h) = clock {
                // Day from 6 to 18:30, the sun crossing from right to left.
                let k = (h - 6.0) / 12.5;
                el = Some(62.0 * (std::f32::consts::PI * k).sin());
                from.az = from.az.or(Some(95.0 - 190.0 * k));
            }
            if c.head == "sun" || el.is_some() {
                sun = Some(direction(from.az.unwrap_or(-52.0), el.unwrap_or(36.0)));
            }
            if c.head == "sun" {
                ground = V3::splat(0.2);
            }
        }
        let env = if night {
            Env::Uniform(v3(0.5, 0.75, 1.3) * 0.012)
        } else if sky {
            Env::Sky(Sky { sun: sun.unwrap_or(direction(-52.0, 40.0)), haze: haze_load, overcast, ground })
        } else {
            // Indoors without a set: a dim warm surround.
            Env::Uniform(v3(1.12, 0.98, 0.82) * 22.0)
        };
        // `haze 80m` reads as the distance at which half the light is lost.
        let haze = fog.map(|d| Haze {
            scatter: V3::splat(0.693 / d),
            absorb: V3::splat(0.02 / d),
            g: 0.6,
            base: 0.0,
            half_height: if sky { 4_000.0 } else { f32::INFINITY },
        });
        Ok((env, haze))
    }

    pub(crate) fn look(&mut self, c: &Cmd, look: &mut Look) -> Result<()> {
        let mut args = Cursor::new(&c.args);
        while let Some(a) = args.next() {
            let Expr::Name(w) = &a.e else {
                return err(a.span, "look takes words, or a setting and its value");
            };
            let mut value = |b: &mut Self| args.numbers(b, w, a.span).map(|n| n[0]);
            match w.as_str() {
                "ev" => look.ev = value(self)?,
                "ev100" => look.ev100 = Some(value(self)?),
                "contrast" => look.contrast = value(self)?,
                "saturation" => look.saturation = value(self)?,
                "grain" => look.grain = value(self)?,
                "bloom" => look.bloom = value(self)?,
                "halation" => look.halation = value(self)?,
                "vignette" => look.vignette = value(self)?,
                "white" => look.white = value(self)?,
                "warm" => look.white = 6800.0,
                "cool" => look.white = 4600.0,
                "bright" => look.ev = 0.6,
                "dark" | "moody" => {
                    look.ev = -0.7;
                    look.contrast = 1.12;
                }
                "soft" => {
                    look.contrast = 0.88;
                    look.bloom = 0.6;
                }
                "punchy" => {
                    look.contrast = 1.15;
                    look.saturation = 1.1;
                }
                "faded" => {
                    look.contrast = 0.85;
                    look.saturation = 0.8;
                }
                "mono" => look.saturation = 0.0,
                "clean" => {
                    look.grain = 0.0;
                    look.halation = 0.0;
                    look.bloom = 0.1;
                    look.vignette = 0.0;
                }
                _ => {
                    let all = [
                        "ev", "contrast", "saturation", "grain", "bloom", "halation", "vignette", "white", "warm", "cool",
                        "bright", "dark", "moody", "soft", "punchy", "faded", "mono", "clean",
                    ];
                    return err(a.span, match nearest(w, all.into_iter()) {
                        Some(n) => format!("look does not know '{w}' (did you mean {n}?)"),
                        None => format!("look does not know '{w}'"),
                    });
                }
            }
        }
        Ok(())
    }
}
