//! Lights: the `light` statement and words for directions.

use crate::args::Cursor;
use crate::ast::{Arg, Cmd, Def, Expr, Role, Span, Unit};
use crate::build::{Builder, Names};
use crate::error::{err, Result};
use crate::eval::named_color;
use crate::group::{Group, Solid};
use crate::lamps::white;
use crate::meant::unknown;
use crate::sizes::{self, Measure};
use crate::value::Val;
use crate::view::spoken;
use em_base::{v3, Xf, V3};
use em_scene::{Env, Light, LightShape, Sky};
use std::f32::consts::PI;
use std::rc::Rc;

/// Illuminance of a light of strength 0 on the subject, lux, where neither a
/// place nor the sky suggests one. Exposure is automatic, so this only matters
/// next to practical lamps.
const KEY_LUX: f32 = 1500.0;
/// The same under a dark sky: that of a street by night.
const NIGHT_LUX: f32 = 20.0;
/// Clear daylight on level ground: (elevation of the sun in degrees, lux).
const DAYLIGHT: &[(f32, f32)] = &[(-6.0, 3.4), (-4.0, 35.0), (0.0, 730.0), (5.0, 4_800.0), (10.0, 10_900.0), (20.0, 27_300.0), (40.0, 66_700.0), (90.0, 120_000.0)];
/// The fixture that a `light` without one is, never seen by the camera.
const PLAIN: &str = "softlight";
/// Fixtures suit subjects up to this radius, cm, and grow with larger ones.
const HANDY: f32 = 40.0;

/// Direction words shared by lights and the sun: (word, azimuth).
pub(crate) const FROM: &[(&str, f32)] = &[("front", 0.0), ("left", -68.0), ("right", 68.0), ("back", 180.0)];

/// All that can be said of a light in words, but for the fixtures.
pub(crate) fn words() -> impl Iterator<Item = &'static str> {
    FROM.iter().map(|f| f.0).chain(["at", "up", "around", "on", "low", "high", "top", "soft", "hard", "warm", "cool", "near", "far"])
}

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

/// The words for the side that `d` points to, the nearest there are.
pub(crate) fn side(d: V3) -> &'static str {
    const SIDES: [&str; 8] = ["front", "front right", "right", "back right", "back", "back left", "left", "front left"];
    let az = d.x.atan2(d.z).to_degrees();
    let off = |words: &&str| {
        let mut b = Bearing { az: None };
        words.split(' ').for_each(|w| {
            b.add(w);
        });
        let turn = (b.az.unwrap_or(0.0) - az).rem_euclid(360.0);
        turn.min(360.0 - turn)
    };
    SIDES.into_iter().min_by(|a, b| off(a).total_cmp(&off(b))).expect("there are sides")
}

pub(crate) fn direction(az: f32, el: f32) -> V3 {
    let (a, e) = (az.to_radians(), el.to_radians());
    v3(a.sin() * e.cos(), e.sin(), a.cos() * e.cos())
}

/// What the lights of a shot are set up around.
#[derive(Copy, Clone)]
pub(crate) struct Subject {
    pub aim: V3,
    /// Its rough radius.
    pub reach: f32,
    /// Illuminance that a light of strength 0 gives it.
    pub lux: f32,
}

impl Subject {
    /// `lux` is the light of the place, `sky` what is above it.
    pub fn new((aim, reach): (V3, f32), lux: Option<f32>, sky: Option<&Env>) -> Subject {
        let day = |s: &Sky| if s.moon { 0.0 } else { daylight(s.sun.y.asin().to_degrees()) * (1.0 - 0.8 * s.overcast) };
        let outside = match sky {
            Some(Env::Sky(s)) => day(s).max(NIGHT_LUX),
            _ => KEY_LUX,
        };
        Subject { aim, reach, lux: lux.unwrap_or(outside) }
    }
}

fn daylight(el: f32) -> f32 {
    let next = DAYLIGHT.iter().position(|d| d.0 > el);
    match next {
        Some(0) => 0.0,
        None => DAYLIGHT[DAYLIGHT.len() - 1].1,
        Some(i) => {
            let [(a, x), (b, y)] = [DAYLIGHT[i - 1], DAYLIGHT[i]];
            x * (y / x).powf((el - a) / (b - a))
        }
    }
}

/// How a light was adjusted to its shot when the shot began: it stays where
/// it is put, and a flame flickers.
#[derive(Clone)]
pub(crate) struct Fit {
    /// What was set up.
    pub fixture: Rc<Def>,
    /// Size and distance, against what the words ask for.
    room: f32,
    gain: f32,
    /// Where it stands, as seen from the subject.
    pub from: V3,
}

/// A `light` statement in terms of its fixture.
struct Order {
    fixture: Rc<Def>,
    settings: Vec<Arg>,
    from: Bearing,
    /// Elevation in degrees.
    up: Option<f32>,
    /// Exact place.
    spot: Option<V3>,
    aim: V3,
    /// Size and distance against the usual.
    size: f32,
    far: f32,
    stops: f32,
    tint: Option<V3>,
}

impl Builder<'_> {
    fn order(&mut self, c: &Cmd, aim: V3, names: &Names) -> Result<Order> {
        let fixture = self.lib.fixtures[PLAIN].clone();
        let mut o = Order { fixture, settings: vec![], from: Bearing { az: None }, up: None, spot: None, aim, size: 1.0, far: 1.0, stops: 0.0, tint: None };
        let mut args = Cursor::new(&c.args);
        let mut strong = false;
        while let Some(a) = args.next() {
            let Expr::Name(w) = &a.e else {
                let v = self.env.value(&a.e, a.span)?;
                match (v.unit(), v.num()) {
                    (Unit::Kelvin, Some(k)) => o.tint = Some(white(k)),
                    (Unit::Angle, Some(_)) => return err(a.span, "where a light stands is said by a word in front of the number: light around 45 up 30"),
                    (Unit::Length | Unit::Time | Unit::FStop | Unit::Clock | Unit::Rate, Some(_)) => {
                        return err(a.span, format!("light takes stops (-1) or a temperature (3200K), not {}", a.e));
                    }
                    (_, Some(_)) if strong => return err(a.span, "light takes one strength in stops; a place is x,y,z"),
                    (_, Some(s)) => {
                        sizes::check("light", &[s], Measure::STOPS, None, a.span, false)?;
                        (o.stops, strong) = (s, true);
                    }
                    _ => match v {
                        Val::Color(_) => o.tint = v.v3(),
                        // `light from -40,60,20`
                        Val::Vec(_) if v.v3().is_some() => o.spot = v.v3(),
                        _ => return err(a.span, "light takes stops (-1), a temperature (3200K), a colour or a place x,y,z"),
                    },
                }
                continue;
            };
            if o.from.add(w) {
                continue;
            }
            match w.as_str() {
                "at" => match args.numbers(self, "at", a.span)?[..] {
                    [x, y, z] => o.spot = Some(v3(x, y, z)),
                    _ => return err(a.span, "a light stands at x,y,z"),
                },
                "up" => o.up = Some(args.numbers(self, w, a.span)?[0]),
                "around" => o.from.az = Some(args.numbers(self, w, a.span)?[0]),
                "on" => {
                    o.aim = match args.peek().and_then(spoken).and_then(|n| names.get(&n)) {
                        Some(n) => {
                            args.next();
                            n.bounds().center()
                        }
                        None => match args.value(self, "on", a.span)?.nums().as_deref() {
                            Some(&[x, y, z]) => v3(x, y, z),
                            _ => return err(a.span, "a light shines on an object or on x,y,z"),
                        },
                    }
                }
                "low" => o.up = Some(10.0),
                "high" => o.up = Some(58.0),
                "top" => o.up = Some(84.0),
                "soft" | "big" => o.size = 2.0,
                "hard" | "small" => o.size = 0.22,
                "warm" => o.tint = Some(white(3100.0)),
                "cool" => o.tint = Some(white(7800.0)),
                "near" => o.far = 0.6,
                "far" => o.far = 2.0,
                _ if named_color(w).is_some() => o.tint = named_color(w),
                // A setting of the fixture: `light window cols 4`.
                _ if o.fixture.params.iter().any(|p| p.name == *w) => {
                    o.settings.push(a.clone());
                    o.settings.extend(args.next().cloned());
                }
                _ if self.lib.fixtures.contains_key(w) => o.fixture = self.lib.fixtures[w].clone(),
                _ if self.lib.defs.contains_key(w) => o.fixture = self.lib.defs[w].clone(),
                _ => {
                    return err(a.span, unknown("light", w, words(), self.lib.fixtures.keys()));
                }
            }
        }
        Ok(o)
    }

    /// One `light` statement. A fixture is modelled where it stands: behind a
    /// subject at the origin and facing it. The words turn it around the
    /// subject, the strength makes up for size and distance. At the start of
    /// a shot there is no `fit` yet: the light is moved in front of the
    /// `walls` and its strength measured.
    pub(crate) fn light(&mut self, c: &Cmd, at: Span, subject: &Subject, fit: Option<Fit>, walls: Option<&Solid>, names: &Names) -> Result<(Group, Fit)> {
        let mut o = self.order(c, subject.aim, names)?;
        // A setting called `up` says how high above the subject it hangs.
        let def = o.fixture.clone();
        let setting = |name: &str| def.params.iter().find(|p| p.name == name);
        if let (None, Some(e)) = (o.up, setting("up").and_then(|p| p.default.as_ref())) {
            o.up = self.env.value(e, at)?.num();
        }
        if let (Some(c), true) = (o.tint, setting("color").is_some()) {
            let arg = |e: Expr| Arg { e, span: at };
            o.settings.extend([arg(Expr::Name("color".into())), arg(Expr::Color(c))]);
        }
        let mut g = (*self.call(&def, &o.settings, at, names)?.0).clone();
        let Some(home) = middle(&g) else { return err(at, format!("{} gives no light", def.name)) };
        // An ordinary object that shines, such as a candle, is modelled around
        // the origin and has to make way for the subject.
        let back = match def.role {
            Role::Fixture => 0.0,
            _ => (3.0 * g.bounds().size().max_comp()).clamp(30.0, 200.0),
        };
        g.transform(&Xf::translate(v3(0.0, 0.0, -back)));
        let home = home - v3(0.0, 0.0, back);
        let own_up = home.y.atan2(-home.z);
        // What hangs is set up around the subject, the rest stands beside it.
        let base = if setting("up").is_some() { o.aim } else { v3(o.aim.x, 0.0, o.aim.z) };
        let (dir, away) = match o.spot.map(|p| p - base) {
            Some(d) => (d.norm(), d.len().max(0.1) / home.len()),
            None => {
                let up = o.up.unwrap_or(own_up.to_degrees());
                (direction(o.from.az.unwrap_or(-50.0), up), o.far * (subject.reach / HANDY).max(1.0))
            }
        };
        // What has no body of its own keeps its angle, whatever the distance.
        let grows = if o.spot.is_some() && def.name != PLAIN { 1.0 } else { away / o.far };
        let size = Xf::translate(home * away) * Xf::scale(V3::splat(o.size * grows)) * Xf::translate(-home);
        let (az, up) = (dir.x.atan2(dir.z), dir.y.asin());
        let turn = Xf::rotate(V3::Y, az - PI) * Xf::rotate(V3::X, up - own_up);
        let pose = |room: f32| Xf::translate(base) * turn * Xf::scale(V3::splat(room)) * size;
        let fit = fit.unwrap_or_else(|| {
            let far = home.len() * away;
            let room = walls.and_then(|w| w.cast(base, dir)).map_or(1.0, |t| (0.85 * t / far).clamp(0.3, 1.0));
            let mut trial = g.clone();
            trial.transform(&pose(room));
            Fit { room, gain: subject.lux / lit(&trial, o.aim).max(1e-9), from: dir, fixture: def.clone() }
        });
        g.transform(&pose(fit.room));
        let gain = fit.gain * 2f32.powf(o.stops);
        for l in &mut g.lights {
            l.emit = o.tint.filter(|_| setting("color").is_none()).map_or(l.emit, |c| c * (l.emit.luma() / c.luma().max(1e-6))) * gain;
        }
        g.volumes.iter_mut().for_each(|v| v.emit = v.emit * gain);
        // A setting called `unseen` marks what a photographer keeps out of the
        // picture: only mirrors show it, unless it stands behind the subject.
        // A shadow would give it away.
        if setting("unseen").is_some() && dir.z > -0.5 {
            g.pieces.iter_mut().for_each(|p| (p.off_camera, p.no_shadow) = (true, true));
        }
        g.set = true;
        Ok((g, fit))
    }
}

/// Centre, normal (none for bulbs) and area of what a light shows.
fn face(l: &Light) -> Option<(V3, Option<V3>, f32)> {
    match l.shape {
        LightShape::Rect { c, u, v } => Some((c, Some(u.cross(v).norm()), 4.0 * u.cross(v).len())),
        LightShape::Disc { c, n, r } => Some((c, Some(n), PI * r * r)),
        LightShape::Sphere { c, r } => Some((c, None, PI * r * r)),
        LightShape::Sun { .. } => None,
    }
}

/// Where the light of a fixture comes from.
fn middle(g: &Group) -> Option<V3> {
    let lights = g.shining();
    let parts = || lights.iter().filter_map(|l| face(l).map(|(c, _, a)| (c, a * l.emit.luma())));
    let all: f32 = parts().map(|p| p.1).sum();
    (all > 0.0).then(|| parts().fold(V3::ZERO, |s, (c, k)| s + c * (k / all)))
}

/// Illuminance at `p` from a fixture with nothing in the way.
fn lit(g: &Group, p: V3) -> f32 {
    let from = |l: &Light| {
        let Some((c, n, area)) = face(l) else { return 0.0 };
        let d = p - c;
        l.emit.luma() * area * n.map_or(1.0, |n| d.norm().dot(n).max(0.0)) / d.len2()
    };
    g.shining().iter().map(from).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gear_is_kept_out_of_the_picture_and_lamps_are_not() {
        let seen = |light: &str| {
            let film = crate::Film::compile(&format!("ball 3\nlight {light}\nvoid")).unwrap();
            let scene = film.stage(0, crate::Cache::default()).unwrap().scene(0).unwrap();
            // All but the ball.
            scene.items.iter().filter(|i| !i.off_camera).count() - 1
        };
        assert_eq!((seen("window left"), seen("softbox front right")), (0, 0));
        assert!(seen("window back") > 0 && seen("candles left") > 0);
    }

    #[test]
    fn daylight_rises_with_the_sun() {
        assert_eq!((daylight(-10.0), daylight(0.0), daylight(90.0)), (0.0, 730.0, 120_000.0));
        assert!((daylight(7.5) / 7_233.0 - 1.0).abs() < 0.01);
    }
}
