//! Lights: the `light` statement and words for directions.

use crate::args::Cursor;
use crate::ast::{Cmd, Expr, Span, Unit};
use crate::build::{Builder, Names};
use crate::error::{err, nearest, Result};
use crate::eval::named_color;
use crate::group::Group;
use crate::lamps::white;
use crate::value::Val;
use crate::view::spoken;
use em_base::{v3, Xf, V3};
use em_scene::LightShape;

/// Illuminance of a light of strength 0 on the subject, lux. Exposure is
/// automatic, so this only matters next to practical lamps.
const KEY_LUX: f32 = 1500.0;

/// Direction words shared by lights and the sun: (word, azimuth).
pub(crate) const FROM: &[(&str, f32)] = &[("front", 0.0), ("left", -68.0), ("right", 68.0), ("back", 180.0)];

/// Azimuth from words: "back left" lies between back and left.
pub(crate) struct Bearing {
    pub az: Option<f32>,
}

impl Bearing {
    pub fn add(&mut self, w: &str) -> bool {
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

pub(crate) fn direction(az: f32, el: f32) -> V3 {
    let (a, e) = (az.to_radians(), el.to_radians());
    v3(a.sin() * e.cos(), e.sin(), a.cos() * e.cos())
}

impl Builder<'_> {
    /// One `light` statement: a fixture aimed at `aim` from the direction the
    /// words describe or from an exact place, scaled to `reach`. A light of
    /// strength 0 matches the light of the place, `lux`.
    pub(crate) fn light(&mut self, c: &Cmd, at: Span, mut aim: V3, reach: f32, lux: Option<f32>, names: &Names) -> Result<Group> {
        let mut from = Bearing { az: None };
        let mut spot: Option<V3> = None;
        let (mut el, mut size, mut stops, mut kelvin) = (38.0, 0.55, 0.0, 5200.0);
        let mut tint = None;
        let mut fixture: Option<String> = None;
        let mut far = 1.0;
        let mut args = Cursor::new(&c.args);
        while let Some(a) = args.next() {
            let Expr::Name(w) = &a.e else {
                let v = self.env.value(&a.e, a.span)?;
                match (v.unit(), v.num()) {
                    (Unit::Kelvin, Some(k)) => kelvin = k,
                    (_, Some(s)) => stops = s,
                    _ => match v {
                        Val::Color(_) => tint = v.v3(),
                        // `light from -40,60,20`
                        Val::Vec(_) if v.v3().is_some() => spot = v.v3(),
                        _ => return err(a.span, "light takes stops (-1), a temperature (3200K), a colour or a place x,y,z"),
                    },
                }
                continue;
            };
            if from.add(w) {
                continue;
            }
            match w.as_str() {
                "at" => match args.value(self, "at", a.span)?.v3() {
                    Some(p) => spot = Some(p),
                    None => return err(a.span, "a light stands at x,y,z"),
                },
                "up" => el = args.numbers(self, w, a.span)?[0],
                "around" => from.az = Some(args.numbers(self, w, a.span)?[0]),
                "on" => {
                    aim = match args.peek().and_then(spoken).and_then(|n| names.get(&n)) {
                        Some(n) => {
                            args.next();
                            n.bounds().center()
                        }
                        None => match args.value(self, "on", a.span)?.v3() {
                            Some(p) => p,
                            None => return err(a.span, "a light shines on an object or on x,y,z"),
                        },
                    }
                }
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
                    let all = all.chain(["at", "up", "around", "on", "low", "high", "top", "soft", "hard", "strip", "warm", "cool", "near", "far"]);
                    return err(a.span, match nearest(w, all.chain(self.lib.defs.keys().map(|s| s.as_str()))) {
                        Some(n) => format!("light does not know '{w}' (did you mean {n}?)"),
                        None => format!("light does not know '{w}'"),
                    });
                }
            }
        }
        let color = tint.map_or(white(kelvin), |c| c / c.luma().max(1e-6));
        let (dir, dist) = match spot.map(|p| p - aim) {
            Some(d) => (d.norm(), d.len().max(0.1)),
            None => (direction(from.az.unwrap_or(-50.0), el), reach * 5.0 * far),
        };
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
        let now: f32 = g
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
        let k = lux.unwrap_or(KEY_LUX) * 2f32.powf(stops) / now.max(1e-9);
        for l in &mut g.lights {
            l.emit = color * (l.emit.luma() * k);
        }
        g.set = true;
        Ok(g)
    }
}
