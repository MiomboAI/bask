//! Weather: what the `sun`, `moon`, `sky`, `haze` and `wind` statements add
//! up to.

use crate::args::{is_odd, Cursor};
use crate::ast::{BinOp, Cmd, Expr, Span, Unit};
use crate::build::Builder;
use crate::error::{err, Result};
use crate::meant::unknown;
use crate::sizes::{self, Measure};
use crate::stage::{direction, Bearing, FROM};
use crate::vista::Wind;
use em_base::V3;
use em_scene::{Env, Haze, Sky};

/// Words for the wind near the ground, m/s.
const WINDS: &[(&str, f32)] = &[("still", 0.0), ("calm", 0.8), ("light", 2.2), ("fresh", 6.0), ("strong", 11.0)];

/// How fast wind blows, how high the sun or the moon stands and how hazy the
/// sky is, where that is said in numbers.
const SPEED: Measure = Measure::Within(0.0, 100.0, "it is in m/s, and a storm has 25");
const UP: Measure = Measure::Within(-90.0, 90.0, "it stands so many degrees up, 90 at the most");
const MILKY: Measure = Measure::Within(0.0, 20.0, "1 is a clear day, and 5 is milky");

/// Words that set where the light stands: (word, elevation in degrees).
const HEIGHTS: &[(&str, f32)] = &[("low", 9.0), ("high", 62.0), ("golden", 6.0), ("sunset", 2.5), ("dusk", -4.0)];
/// Words that choose the clouds: (word, cumulus, broken, torn, cirrus, overcast).
const CLOUDS: &[(&str, [f32; 5])] = &[
    ("clear", [0.0, 0.0, 0.0, 0.0, 0.0]),
    ("partly", [0.4, 0.0, 0.0, 0.35, 0.0]),
    ("cumulus", [0.55, 0.0, 0.0, 0.0, 0.0]),
    ("broken", [0.0, 0.7, 0.0, 0.2, 0.0]),
    ("torn", [0.0, 0.0, 0.08, 0.0, 0.0]),
    ("cirrus", [0.0, 0.0, 0.0, 0.8, 0.0]),
    ("overcast", [0.0, 0.0, 0.0, 0.0, 1.0]),
    ("cloudy", [0.0, 0.0, 0.0, 0.0, 1.0]),
];
/// Unless told otherwise the sky is that of an ordinary fine day.
const FINE: [f32; 5] = [0.2, 0.0, 0.0, 0.4, 0.0];
/// Without a moon that is higher than this, degrees, nothing lights the clouds of a
/// night. They would cost more than all the rest of a street with its lamps, so there
/// are none unless they are asked for.
const DARK: f32 = -4.0;
/// By which share of its density haze usually differs from place to place.
const WISPS: f32 = 0.5;
/// Air carries it along like something that sinks this fast, cm/s: with the
/// wind, and where none is spoken of by a breath.
const STIRS: f32 = 40.0;
/// Distance over which `haze` takes half the light, cm.
const FOG: &[(&str, f32)] = &[("thin", 20_000.0), ("thick", 2_500.0)];
/// Height in which haze under the open sky halves. Fog that one cannot see far
/// in is no deeper than that, or no sun would get through to the ground.
const DEEP: f32 = 4_000.0;
/// Height at which mist that lies on the ground is half as dense, cm.
const MIST: f32 = 160.0;

/// Share of haze in the open that is droplets of fog, not dust, by the distance
/// over which it takes half the light: from a view of a kilometre on all of it.
fn droplets(half: f32) -> f32 {
    (1.0 - (half / 2e4).ln() / 10f32.ln()).clamp(0.0, 1.0)
}

/// The word for the clouds in a sky.
pub(crate) fn clouds(s: &Sky) -> &'static str {
    let own = [s.cumulus, s.broken, s.torn, s.cirrus, s.overcast];
    let off = |k: &[f32; 5]| k.iter().zip(own).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
    let all = CLOUDS.iter().copied().chain([("fair", FINE)]);
    all.min_by(|a, b| off(&a.1).total_cmp(&off(&b.1))).expect("there are words for it").0
}

/// All that can be said in words behind `head`: the sky, the sun, the moon, haze or wind.
pub(crate) fn words(head: &str) -> Vec<&'static str> {
    match head {
        "sky" => CLOUDS.iter().map(|k| k.0).chain(["hazy", "night"]).collect(),
        "haze" => FOG.iter().map(|f| f.0).chain(["low", "high"]).collect(),
        "wind" => WINDS.iter().map(|w| w.0).chain(FROM.iter().map(|f| f.0)).collect(),
        _ => HEIGHTS.iter().map(|h| h.0).chain(["dawn", "up", "around"]).chain(FROM.iter().map(|f| f.0)).collect(),
    }
}

/// The way and the time of a speed as it is written elsewhere: `5m/s`, `20km/h`, or only the `m/s` behind a number.
fn over(e: &Expr) -> Option<(&Expr, f32)> {
    let Expr::Bin(BinOp::Div, way, time) = e else { return None };
    match &**time {
        Expr::Name(t) if t == "s" => Some((way, 1.0)),
        Expr::Name(t) if t == "h" => Some((way, 3600.0)),
        _ => None,
    }
}

fn is_speed(e: &Expr) -> bool {
    over(e).is_some_and(|(way, _)| speed(e).is_some() || matches!(way, Expr::Name(w) if w == "m"))
}

/// In m/s, if there is a number in it.
fn speed(e: &Expr) -> Option<f32> {
    match over(e)? {
        (Expr::Num(v, Unit::Length), seconds) => Some(v / 100.0 / seconds),
        _ => None,
    }
}

impl Builder<'_> {
    /// Gather the statements about light and air outdoors; no `Env` if none
    /// of them speaks of a sky. Between walls haze is dust and hangs evenly,
    /// even if the sun shines in.
    pub(crate) fn air(&mut self, cmds: &[(Cmd, Span)], indoors: bool) -> Result<(Option<Env>, Option<Haze>)> {
        let mut sky = Sky { haze: 1.4, ground: V3::splat(0.18), ..Sky::default() };
        let (mut outdoors, mut el, mut az, mut fog, mut lies) = (false, None, None, None, None);
        let mut clouds = None;
        for (c, _) in cmds.iter().filter(|c| c.0.head != "wind") {
            let head = c.head.as_str();
            let mut from = Bearing { az: None };
            let mut args = Cursor::new(&c.args);
            while let Some(a) = args.next() {
                let word = match &a.e {
                    Expr::Name(w) => w.as_str(),
                    e => {
                        let v = self.env.value(e, a.span)?;
                        let (unit, takes) = match head {
                            "sun" | "moon" => (Unit::Angle, "its height in degrees or a time of day: sun 30, sun 17:30"),
                            "haze" => (Unit::Length, "how far one can see: haze 80m"),
                            _ => (Unit::None, "how milky it is: sky 3"),
                        };
                        if is_odd(e, unit) && !(unit == Unit::Angle && v.unit() == Unit::Clock) {
                            return err(a.span, format!("{head} takes {takes}, not {e}"));
                        }
                        match (head, v.unit(), v.num()) {
                            ("sun" | "moon", Unit::Clock, Some(h)) => {
                                // Up from 6 to 18:30, crossing from right to left.
                                let k = (h - 6.0) / 12.5;
                                el = Some(62.0 * (std::f32::consts::PI * k).sin());
                                az = Some(95.0 - 190.0 * k);
                            }
                            ("sun" | "moon", _, Some(d)) => {
                                sizes::check(head, &[d], UP, None, a.span, false)?;
                                el = Some(d);
                            }
                            ("haze", _, Some(d)) => {
                                sizes::check(head, &[d], Measure::Length, Some("80m".into()), a.span, false)?;
                                fog = Some(d);
                            }
                            ("sky", _, Some(d)) => {
                                sizes::check(head, &[d], MILKY, None, a.span, false)?;
                                sky.haze = d;
                            }
                            _ => return err(a.span, format!("{head} does not take this")),
                        }
                        continue;
                    }
                };
                if let ("sun" | "moon", "up" | "around") = (head, word) {
                    if let Some(e) = args.peek().filter(|e| is_odd(e, Unit::Angle)) {
                        return err(a.span, format!("{word} takes degrees, not {e}"));
                    }
                    let v = args.numbers(self, word, a.span)?[0];
                    if word == "up" {
                        sizes::check(word, &[v], UP, None, a.span, false)?;
                        el = Some(v);
                    } else {
                        az = Some(v);
                    }
                } else if (head, word) == ("haze", "low") {
                    lies = Some(MIST);
                } else if (head, word) == ("haze", "high") {
                    lies = Some(args.numbers(self, word, a.span)?[0].max(1.0));
                } else if from.add(word) {
                    az = from.az;
                } else if let Some(h) = HEIGHTS.iter().find(|h| h.0 == word) {
                    el = Some(h.1);
                } else if let Some(k) = CLOUDS.iter().find(|k| k.0 == word) {
                    clouds = Some(k.1);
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
                    return err(a.span, unknown(head, word, words(head), std::iter::empty()));
                }
            }
            match head {
                "haze" => fog = fog.or(Some(8_000.0)),
                "moon" => (outdoors, sky.moon) = (true, true),
                _ => outdoors = true,
            }
        }
        let open = outdoors && !indoors;
        let wind = self.wind(cmds)?;
        let drift = wind.drift(STIRS) * self.env.clock.t;
        // `haze 80m` reads as the distance at which half the light is lost.
        let haze = fog.map(|d| Haze {
            scatter: V3::splat(0.693 / d),
            absorb: V3::splat(0.02 / d),
            g: 0.6,
            round: if open { 0.5 * droplets(d) } else { 0.0 },
            through: if open { 0.5 * droplets(d) } else { 0.0 },
            base: 0.0,
            half_height: if let Some(h) = lies { h } else if open { DEEP.min(0.5 * d) } else { f32::INFINITY },
            wisps: WISPS,
            drift,
        });
        if !outdoors {
            return Ok((None, haze));
        }
        let el = el.unwrap_or(38.0);
        [sky.cumulus, sky.broken, sky.torn, sky.cirrus, sky.overcast] = clouds.unwrap_or(if sky.moon && el < DARK { [0.0; 5] } else { FINE });
        sky.sun = direction(az.unwrap_or(-52.0), el);
        sky.drift = wind.aloft() * (1e-3 * self.env.clock.t);
        Ok((Some(Env::Sky(sky)), haze))
    }

    /// `wind fresh left`: the last such statement, or a light breeze.
    pub(crate) fn wind(&mut self, cmds: &[(Cmd, Span)]) -> Result<Wind> {
        let mut wind = Wind::default();
        for (c, _) in cmds.iter().filter(|c| c.0.head == "wind") {
            let mut from = Bearing { az: None };
            for a in &c.args {
                match &a.e {
                    Expr::Name(w) if from.add(w) => {}
                    Expr::Name(w) => match WINDS.iter().find(|k| k.0 == w) {
                        Some(k) => wind.speed = Some(k.1),
                        None => return err(a.span, format!("wind takes a speed in m/s or one of {}, and the side it comes from", WINDS.iter().map(|k| k.0).collect::<Vec<_>>().join(" "))),
                    },
                    e if is_speed(e) => {
                        let Some(v) = speed(e) else { continue };
                        sizes::check("wind", &[v], SPEED, None, a.span, false)?;
                        wind.speed = Some(v);
                    }
                    e if is_odd(e, Unit::None) => return err(a.span, format!("wind takes a speed in m/s, a number alone: wind 3, not {e}")),
                    e => match self.env.value(e, a.span)?.num() {
                        Some(v) => {
                            sizes::check("wind", &[v], SPEED, None, a.span, false)?;
                            wind.speed = Some(v);
                        }
                        None => return err(a.span, "wind takes a speed in m/s"),
                    },
                }
            }
            if let Some(az) = from.az {
                wind.dir = -direction(az, 0.0);
            }
        }
        Ok(wind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_is_read_as_it_is_usually_written() {
        let name = |n: &str| Box::new(Expr::Name(n.into()));
        let long = |cm: f32| Box::new(Expr::Num(cm, Unit::Length));
        let of = |way, time| speed(&Expr::Bin(BinOp::Div, way, time));
        assert_eq!(of(long(500.0), name("s")), Some(5.0));
        assert!((of(long(36e5), name("h")).unwrap() - 10.0).abs() < 1e-4);
        assert_eq!(of(name("m"), name("s")), None, "the unit behind a number says nothing new");
        assert!(is_speed(&Expr::Bin(BinOp::Div, name("m"), name("s"))) && !is_speed(&Expr::Bin(BinOp::Div, name("x"), name("s"))));
        assert!(!is_speed(&Expr::Num(5.0, Unit::None)));
    }
}
