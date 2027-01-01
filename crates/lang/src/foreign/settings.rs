//! What is said with the names that others give to a setting: `position=(1,2,3)`, `diameter 4`.

use super::order::is_time;
use super::{Known, Line};
use crate::arrange::ARRANGE;
use crate::ast::{Expr, Param, Unit};
use crate::eval::{named_color, FUNCTIONS};
use crate::pieces::Piece;
use crate::shades;
use crate::sizes::told;

/// What becomes of a name and its value.
enum Becomes {
    /// It goes by another name.
    Called(&'static str),
    /// The value is enough.
    Bare,
    /// A part of 1 is so many in a hundred: a bare number would be something else.
    Share,
    /// What stands before the value and behind it says what it is: `f2.8`, `3s`.
    Within(&'static str, &'static str),
}
use Becomes::{Bare, Called, Share, Within};

struct Setting {
    /// What it is said of; nothing for any thing.
    of: &'static [&'static str],
    names: &'static [&'static str],
    becomes: Becomes,
}

const fn of(of: &'static [&'static str], names: &'static [&'static str], becomes: Becomes) -> Setting {
    Setting { of, names, becomes }
}

/// Where something is.
pub(super) const POSITION: &[&str] = &["position", "pos", "location", "loc", "translate", "translation", "move", "moved", "coords", "coordinates", "xyz"];
pub(super) const RATE: &[&str] = &["fps", "rate", "framerate", "frame_rate"];
pub(super) const FORMAT: &[&str] = &["resolution", "res", "size", "format", "dimensions"];
const SHOT: &[&str] = &["shot", "camera"];

/// The first row that fits counts.
const SETTINGS: &[Setting] = &[
    of(SHOT, POSITION, Called("from")),
    of(SHOT, &["duration", "dur", "length", "time", "seconds"], Within("", "s")),
    of(SHOT, &["focal_length", "focal", "lens", "focallength"], Within("", "mm")),
    of(SHOT, &["aperture", "fstop", "f-stop", "stop", "f_stop"], Within("f", "")),
    of(&["film"], RATE, Within("", "fps")),
    of(&["film"], FORMAT, Bare),
    of(&["light"], &["color", "colour", "temperature", "temp"], Bare),
    of(&["sound", "music"], &["volume", "level", "gain", "loudness"], Share),
    of(&["music"], &["bpm"], Called("tempo")),
    of(&["sun", "moon"], &["elevation", "altitude", "angle"], Called("up")),
    of(&["box"], &["dimensions", "dims"], Bare),
    of(&["cyl"], &["r1"], Called("radius")),
    of(&["cyl"], &["r2"], Called("top")),
    of(&["ball", "cyl"], &["segments"], Called("seg")),
    of(&[], &["$fn"], Called("seg")),
    of(&[], POSITION, Called("at")),
    of(&[], &["rotation", "rot", "rotated", "rotate", "angle"], Called("turn")),
    of(&[], &["material", "mat", "texture", "finish", "surface", "fill"], Bare),
];

/// How far across it is.
const DIAMETER: &[&str] = &["diameter", "dia", "diam", "d"];
/// How many of it there are.
pub(super) const NUMBER: &[&str] = &["count", "number", "amount", "quantity", "copies", "n"];
/// How wide, how high and how deep it is.
const SIDES: [&[&str]; 3] = [&["width", "w", "wide"], &["height", "h", "tall", "high"], &["depth", "d", "deep", "length", "long"]];

/// All names that are looked for here.
pub(super) fn names() -> impl Iterator<Item = &'static str> {
    let other = [DIAMETER, NUMBER].into_iter().chain(SIDES).flatten().copied();
    SETTINGS.iter().flat_map(|s| s.names).copied().chain(other)
}

/// Is a thing far smaller here than it ever is? Whoever writes `mug height 0.1` or `table 1.6x0.8`
/// counts in metres.
pub(super) fn dwarfed(all: &[Piece], known: &Known) -> bool {
    let Some((k, def)) = all.iter().enumerate().find_map(|(k, p)| Some((k, known.lib.defs.get(&p.text)?))) else { return false };
    let usual = |p: &Param| if let Some(Expr::Num(v, _)) = p.default { Some(v).filter(|v| *v > 0.0) } else { None };
    let small = |v: f32, usual: Option<f32>| v > 0.0 && v * 10.0 < usual.unwrap_or(10.0);
    let called = |name: &Piece| {
        let of = SIDES.iter().find(|s| s.iter().any(|n| name.is(n))).copied().unwrap_or(&[]);
        def.params.iter().find(|p| name.is(&p.name) || of.contains(&p.name.as_str())).and_then(usual)
    };
    let sizes = SIDES.into_iter().flatten().chain(DIAMETER).chain(&["r", "radius", "size"]);
    let sized = |p: &Piece| sizes.clone().any(|n| p.is(n)) && !known.names.contains(&p.text);
    let named = all.windows(2).any(|w| sized(&w[0]) && w[1].number().is_some_and(|n| n.1 == Unit::None && small(n.0, called(&w[0]))));
    // `1.6x0.8`, in the order in which the thing takes them.
    let bare = |p: &&Piece| !p.is_word() && p.text.ends_with(|c: char| c.is_ascii_digit()) && !p.text.starts_with('#');
    let first: Vec<f32> = all[k + 1..].iter().skip_while(|p| known.quality(&p.text)).take_while(|p| bare(p) || p.is(",")).flat_map(|p| p.numbers()).collect();
    named || first.len() > 1 && first.iter().zip(&def.params).any(|(v, p)| usual(p).is_some_and(|u| small(*v, Some(u))))
}

/// Between one setting and the next some put a comma. Behind half a point, or another comma,
/// something is missing.
pub(super) fn apart(all: Line, known: &Known) -> Vec<Line> {
    let word = |k: usize| all.get(k).is_some_and(|p| p.is_word() && !known.names.contains(&p.text));
    let whole = |k: usize| {
        let values = all[..k].iter().rev().take_while(|p| !p.is_word()).filter(|p| !p.is(",")).count();
        let least = |p: &Piece| if p.is("at") { 2 } else if p.is("from") || p.is("to") { 3 } else { 0 };
        !all[k - 1].is(",") && values >= all[..k].iter().rev().find(|p| p.is_word()).map_or(0, least)
    };
    let apart = |k: usize| k > 0 && all[k].is(",") && whole(k) && all.get(k + 1).is_some_and(|n| n.spaced) && (word(k + 1) || word(k - 1));
    vec![(0..all.len()).filter(|k| !apart(*k)).map(|k| all[k].clone()).collect()]
}

fn is_shot(all: &[Piece]) -> bool {
    all.first().is_some_and(|p| SHOT.iter().any(|s| p.is(s)))
}

/// `10cm tall`, `3 radius`, `4cm in diameter`: here a number stands behind what it says.
pub(super) fn turned(mut all: Line, known: &Known) -> Vec<Line> {
    if is_shot(&all) {
        return vec![all];
    }
    let mut k = 1;
    while k + 1 < all.len() {
        let inner = all[k + 1].is("in") as usize;
        let named = |p: &Piece| ["radius", "across", "bpm"].iter().chain(DIAMETER).chain(SIDES.into_iter().flatten()).any(|w| p.text.len() > 1 && p.is(w));
        let value = all[k].number().is_some() && !all[k - 1].is(",") && !known.names.contains(&all[k - 1].text) && !named(&all[k - 1]);
        // The name may have a value behind it already, and so may `row 3`.
        let word = |n: &Piece| n.is_word() && n.text.len() > 1 && !known.names.contains(&n.text) && !FUNCTIONS.contains(&n.text.as_str());
        let free = all.get(k + inner + 2).is_none_or(word) && !(k == 1 && ARRANGE.contains(&all[0].text.as_str()));
        if value && free && all.get(k + inner + 1).is_some_and(named) {
            let mut name = all[k + inner + 1].clone();
            name.text = match name.text.as_str() {
                "across" => "diameter".into(),
                "high" => "tall".into(),
                _ => name.text,
            };
            let value = all[k].clone();
            all.splice(k..k + inner + 2, [name, value]);
            k += 1;
        }
        k += 1;
    }
    vec![all]
}

/// `mug name="hero"`: here the name comes first.
pub(super) fn bound(mut all: Line, known: &Known) -> Vec<Line> {
    let word = |k: usize| all.get(k).map_or("", |p| p.text.trim_matches('"')).to_string();
    let free = |w: &str| w.starts_with(char::is_alphabetic) && w.chars().all(|c| c.is_alphanumeric() || c == '_') && !known.has(w);
    let thing = all.first().is_some_and(|p| known.thing(&p.text));
    let named = (1..all.len()).find(|k| (all[*k].is("id") || all[*k].is("name")) && free(&word(k + 1)));
    if let Some(k) = named.filter(|_| thing) {
        let name = word(k + 1);
        all.drain(k..k + 2);
        all.splice(0..0, [Piece::new(name), Piece::new("=")]);
    }
    vec![all]
}

/// Values with the names that others give them.
pub(super) fn settings(all: Line, known: &Known) -> Vec<Line> {
    let head = all.first().map_or("", |p| &p.text);
    let mut out: Line = vec![];
    let mut i = 0;
    while let Some(p) = all.get(i) {
        let fits = |s: &&Setting| (s.of.contains(&head) || s.of.is_empty() && !is_shot(&all)) && s.names.iter().any(|n| p.is(n));
        // `rotate 45 mug`
        let free = i > 0 && !known.names.contains(&p.text) || p.is("rotate");
        let row = SETTINGS.iter().find(fits).filter(|_| free);
        let next = all.get(i + 1);
        let value = next.filter(|n| n.numbers().len() == 1);
        // Round which axis it turns is not said the same way by all.
        let several = all.get(i + 2).is_some_and(|n| n.is(","));
        i += 1;
        match (row.map(|s| &s.becomes), value) {
            (Some(Called(name)), Some(_)) if !(several && *name == "turn") => out.push(Piece::new(*name)),
            (Some(Bare), _) if next.is_some() => {}
            (Some(Share), Some(v)) => match v.number() {
                Some((n, Unit::None)) if (0.0..=1.0).contains(&n) => {
                    out.push(Piece::new(format!("{}%", told(n * 100.0))));
                    i += 1;
                }
                Some((_, Unit::None)) => out.push(p.clone()),
                _ => {}
            },
            (Some(Within(front, behind)), Some(v)) => {
                let bare = v.number().is_some_and(|n| n.1 == Unit::None);
                out.push(Piece::new(if bare { format!("{front}{}{behind}", v.text) } else { v.text.clone() }));
                i += 1;
            }
            _ => out.push(p.clone()),
        }
    }
    vec![out]
}

/// `color walnut`, which is a wood, and `color tomato`, which is a fruit. Gold is a metal here and a
/// colour elsewhere.
pub(super) fn tinted(all: Line, known: &Known) -> Vec<Line> {
    let named = |k: &usize| (all[*k].is("color") || all[*k].is("colour")) && !known.names.contains(&all[*k].text) && all.get(k + 1).is_some_and(|n| named_color(&n.text).is_none());
    let Some(k) = (1..all.len()).find(named) else { return vec![all] };
    let stuff = known.lib.mats.contains_key(&all[k + 1].text).then(|| [&all[..k], &all[k + 1..]].concat());
    let shade = shades::only(&all[k + 1].text).map(|s| [&all[..k + 1], &[Piece::new(s)], &all[k + 2..]].concat());
    let ways: Vec<Line> = stuff.into_iter().chain(shade).collect();
    if ways.is_empty() { vec![all] } else { ways }
}

/// `rotation=(0,45,0)`, `rotate y 45`, `rotation 45`: round the upright axis, but whether clockwise is
/// not said the same way by all.
pub(super) fn spun(all: Line, known: &Known) -> Vec<Line> {
    let names = ["rotation", "rot", "rotate", "rotated"];
    let naught = |k: usize| all.get(k).and_then(|p| p.number()).is_some_and(|n| n.0 == 0.0);
    let comma = |k: usize| all.get(k).is_some_and(|p| p.is(","));
    // Where the angle stands behind the name, and how many pieces belong to it.
    let value = |k: usize| match all.get(k + 1)? {
        p if p.is("y") && !known.names.contains("y") => Some((k + 2, 2)),
        _ if comma(k + 2) => (naught(k + 1) && comma(k + 4) && naught(k + 5)).then_some((k + 3, 5)),
        // `rotated 45 degrees` is plain English and means no side.
        _ => (!all[k].is("rotated")).then_some((k + 1, 1)),
    };
    let named = |k: &usize| names.iter().any(|n| all[*k].is(n)) && !known.names.contains(&all[*k].text);
    let found = (1..all.len()).filter(named).find_map(|k| {
        let (at, long) = value(k)?;
        let by = all.get(at)?;
        Some((k, k + 1 + long, Piece::new(by.text.as_str()), Piece::new(by.times(-1.0)?.text)))
    });
    let Some((k, rest, by, back)) = found else { return vec![all] };
    let turn = |by: Piece| [&all[..k], &[Piece::new("turn"), by], &all[rest..]].concat();
    match by.number().map(|n| n.0) {
        Some(0.0) => vec![[&all[..k], &all[rest..]].concat()],
        Some(much) if much % 180.0 == 0.0 => vec![turn(by)],
        _ => vec![turn(by), turn(back)],
    }
}

/// `sound thunder at 3s`, `title "A" from 1s to 3s`: here the times are enough.
pub(super) fn times(mut all: Line, _: &Known) -> Vec<Line> {
    if !all.first().is_some_and(|p| ["sound", "music", "title"].iter().any(|w| p.is(w))) {
        return vec![all];
    }
    let when = |p: Option<&Piece>| p.is_some_and(is_time);
    if let Some(k) = (1..all.len()).find(|k| (all[*k].is("to") || all[*k].is("until") || all[*k].is("-")) && when(all.get(k - 1)) && when(all.get(k + 1))) {
        all[k] = Piece { text: "..".into(), spaced: false };
        all[k + 1].spaced = false;
        if all[k - 2].is("from") {
            all.remove(k - 2);
        }
    } else if let Some(k) = (1..all.len()).find(|k| all[*k].is("at") && when(all.get(k + 1))).filter(|_| all[0].is("sound")) {
        all.remove(k);
    }
    vec![all]
}

/// `ball diameter 4` is as large as `ball r 2`, if `d` is no setting of its own.
pub(super) fn across(all: Line, known: &Known) -> Vec<Line> {
    let wide = |k: &usize| DIAMETER.iter().any(|d| all[*k].is(d)) && !known.names.contains(&all[*k].text) && !all.get(k + 2).is_some_and(|n| n.is(","));
    let found: Vec<(usize, Piece)> = (1..all.len()).filter(wide).filter_map(|k| Some((k, all.get(k + 1)?.times(0.5)?))).collect();
    let [(k, half)] = &found[..] else { return vec![all] };
    if is_shot(&all) {
        return vec![all];
    }
    let mut other = all.clone();
    other.splice(k..&(k + 2), [Piece::new("r"), Piece { spaced: true, ..half.clone() }]);
    vec![all, other]
}

/// `mug x=5 z=3`
pub(super) fn axes(all: Line, known: &Known) -> Vec<Line> {
    let mut rest = all.clone();
    let mut take = |axis: &str| {
        let value = |k: usize| rest.get(k + 1).is_some_and(|v| v.numbers().len() == 1) && !rest.get(k + 2).is_some_and(|n| n.is(","));
        let k = (1..rest.len()).find(|k| rest[*k].is(axis) && !known.names.contains(axis) && value(*k))?;
        rest.drain(k..k + 2).last().map(|v| v.text)
    };
    let [x, y, z] = ["x", "y", "z"].map(&mut take);
    let at = |parts: &[&str]| [rest.clone(), vec![Piece::new("at"), Piece::new(parts.join(","))]].concat();
    let or = |v: &Option<String>| v.clone().unwrap_or("0".into());
    match (&x, &y, &z) {
        (None, None, None) => vec![all],
        // In `120 x 60` it is no axis.
        (Some(_), None, None) if all.windows(2).any(|w| !w[0].numbers().is_empty() && w[1].is("x")) => vec![],
        (_, None, _) => vec![at(&[&or(&x), &or(&z)])],
        // The second may be how high, or how far to the front.
        (_, Some(y), None) => {
            let flat = at(&[&or(&x), y]);
            if y.parse() == Ok(0.0) { vec![flat] } else { vec![at(&[&or(&x), y, "0"]), flat] }
        }
        (_, Some(y), Some(z)) => vec![at(&[&or(&x), y, z])],
    }
}

/// `translate 1,2,3 box 4`, `color red box 4`
pub(super) fn moved(all: Line, known: &Known) -> Vec<Line> {
    if all.len() > 2 && all[0].is("color") && known.begins(&all[2].text) {
        return vec![[&all[2..], &all[..2]].concat()];
    }
    if !all.first().is_some_and(|p| POSITION.iter().any(|w| p.is(w))) {
        return vec![all];
    }
    let end = 1 + all[1..].iter().take_while(|p| p.number().is_some() || p.is(",")).count();
    if !all.get(end).is_some_and(|p| known.begins(&p.text)) || end != 6 {
        return vec![all];
    }
    vec![[&all[end..], &[Piece::new("at")], &all[1..end]].concat()]
}

/// `box width 3 height 4 depth 5`
pub(super) fn sides(all: Line, _: &Known) -> Vec<Line> {
    if !all.first().is_some_and(|p| p.is("box")) {
        return vec![all];
    }
    let at = |names: &[&str]| all.iter().position(|p| names.iter().any(|n| p.is(n))).filter(|k| all.get(k + 1).is_some_and(|v| v.number().is_some()));
    let [Some(w), Some(h), Some(d)] = SIDES.map(at) else { return vec![all] };
    let size = [&all[w + 1], &all[h + 1], &all[d + 1]].map(|p| p.text.as_str()).join(",");
    let rest = all.iter().enumerate().skip(1).filter(|(k, _)| ![w, h, d].iter().any(|s| k == s || *k == s + 1)).map(|(_, p)| p.clone());
    vec![[all[0].clone(), Piece::new(size)].into_iter().chain(rest).collect()]
}
