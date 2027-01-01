//! What is written with other signs: brackets, units, clocks, quotes and mixed colours.

use super::{Known, Line, WAYS};
use crate::ast::Unit;
use crate::eval::FUNCTIONS;
use crate::instead;
use crate::lexer;
use crate::pieces::{line, pieces, Piece};
use crate::{shades, title};

/// `rgb(255,0,0)`, `0xff0000` and `#ff0000ff` are `#ff0000`.
pub(super) fn colours(all: Line) -> Line {
    let mut out: Line = vec![];
    let mut i = 0;
    while let Some(p) = all.get(i) {
        let end = if p.is("rgb") || p.is("rgba") { all.get(i + 1).filter(|n| n.is("(")).map(|_| closes(&all, i + 1)) } else { None };
        let mixed = end.and_then(|end| shades::mixed(&all.get(i + 2..end)?.iter().flat_map(|p| p.numbers()).collect::<Vec<_>>()));
        let digits = p.text.strip_prefix("0x").or(p.text.strip_prefix("0X")).filter(|d| d.len() == 6).or(p.text.strip_prefix('#').filter(|d| d.len() == 8 && d[6..].eq_ignore_ascii_case("ff")).map(|d| &d[..6]));
        let digits = digits.filter(|d| d.chars().all(|c| c.is_ascii_hexdigit())).map(|d| format!("#{d}"));
        let (text, next) = match (mixed, end) {
            (Some(colour), Some(end)) => (colour, end + 1),
            _ => (digits.unwrap_or_else(|| p.text.clone()), i + 1),
        };
        out.push(Piece { text, spaced: p.spaced });
        i = next;
    }
    out
}

/// What a line of a list begins with: `- mug`, `* mug`.
pub(super) fn listed(all: Line) -> Line {
    all.into_iter().skip_while(|p| ["-", "*", "•", "@", "+"].iter().any(|m| p.is(m))).collect()
}

/// What stands around a line elsewhere. One that ends in the middle of a value was to say more, and
/// nobody knows what.
pub(super) fn edges(mut all: Line, _: &Known) -> Vec<Line> {
    all.retain(|p| !p.is(";"));
    let marks = |p: Option<&Piece>, marks: &[&str]| p.is_some_and(|p| marks.contains(&p.text.as_str()));
    if marks(all.first(), &["<"]) && marks(all.last(), &[">"]) {
        all.pop();
        all.truncate(all.len() - marks(all.last(), &["/"]) as usize);
        all.remove(0);
    }
    while marks(all.last(), &[",", ".", "{"]) {
        all.pop();
        let in_list = all.last().is_some_and(|p| p.number().is_some()) && !marks(all.iter().rev().nth(1), &["=", ":"]);
        if in_list {
            return vec![];
        }
    }
    if marks(all.last(), &["(", "[", "+", "-", "*", "/", "^", "..", "="]) { vec![] } else { vec![all] }
}

/// `lamp.color = "yellow"` and `lamp.move(1,0)` are said of a lamp that is there already, and a line of
/// ours would make another one. Of some things there is only one.
pub(super) fn owned(all: Line, known: &Known) -> Vec<Line> {
    let single = all.first().is_some_and(|p| ["camera", "film", "sky", "sun", "moon"].iter().any(|w| p.is(w)));
    let named = all.iter().skip(1).step_by(2).take_while(|p| p.is(".")).count();
    let owner = |p: &Piece| known.names.contains(&p.text) || known.thing(&p.text.to_lowercase());
    let sets = all.get(1 + 2 * named).is_some_and(|p| p.is("=") || p.is("(") && owner(&all[0]));
    if named > 0 && sets && !single { vec![] } else { vec![all] }
}

/// A bracket that is never closed, or never opened. Around a point it says nothing, but in a formula
/// it matters where it ends: there may be several places. Between two values something else is amiss.
pub(super) fn closed(mut all: Line, _: &Known) -> Vec<Line> {
    let open: Vec<usize> = (0..all.len()).filter(|k| depth(&all[*k]) > 0 && closes(&all, *k) == all.len()).collect();
    let [from] = open[..] else {
        let ends = all.iter().scan(0, |deep, p| { *deep += depth(p); Some(*deep) }).position(|deep| deep < 0);
        if ends.is_some_and(|k| k + 1 == all.len()) && !all.iter().any(is_formula) {
            all.pop();
        } else if ends.is_some() || !open.is_empty() {
            return vec![];
        }
        return vec![all];
    };
    let before = from.checked_sub(1).map(|k| &all[k]);
    if before.is_some_and(|p| p.number().is_some()) {
        return vec![];
    }
    if !(before.is_some_and(is_formula) || all[from..].iter().any(is_formula)) {
        return if before.is_some_and(|p| p.is(",")) { vec![] } else { vec![all] };
    }
    let mut deep = 0;
    let mut ways = vec![];
    for k in from + 1..=all.len() {
        let ends = all.get(k).is_none_or(|p| p.spaced || is_sign(p) || p.is(","));
        if deep == 0 && ends && k > from + 1 {
            let mut way = all.clone();
            way.insert(k, Piece { text: ")".into(), spaced: false });
            ways.push(way);
        }
        deep += all.get(k).map_or(0, depth);
    }
    if ways.len() > WAYS { vec![] } else { ways }
}

fn is_sign(p: &Piece) -> bool {
    ["+", "-", "*", "/", "^", "%"].contains(&p.text.as_str())
}

fn is_formula(p: &Piece) -> bool {
    is_sign(p) || FUNCTIONS.contains(&p.text.as_str())
}

/// Does it open a bracket, or close one?
fn depth(p: &Piece) -> i32 {
    match p.text.as_str() {
        "(" | "[" | "{" => 1,
        ")" | "]" | "}" => -1,
        _ => 0,
    }
}

/// Units and what they are called in full.
pub(super) const UNITS: &[(&str, &str)] = &[
    ("millimeters", "mm"), ("millimetres", "mm"), ("millimeter", "mm"), ("mm", "mm"),
    ("centimeters", "cm"), ("centimetres", "cm"), ("centimeter", "cm"), ("cm", "cm"), ("cms", "cm"),
    ("meters", "m"), ("metres", "m"), ("meter", "m"), ("metre", "m"), ("m", "m"),
    ("kilometers", "km"), ("kilometres", "km"), ("km", "km"),
    ("inches", "inch"), ("inch", "inch"), ("in", "inch"), ("\"", "inch"), ("″", "inch"), ("feet", "foot"), ("foot", "foot"), ("ft", "foot"),
    ("degrees", "deg"), ("degree", "deg"), ("deg", "deg"), ("°", "deg"),
    ("seconds", "s"), ("second", "s"), ("secs", "s"), ("sec", "s"), ("s", "s"), ("ms", "ms"),
    ("percent", "%"), ("pct", "%"), ("%", "%"), ("kelvin", "K"), ("K", "K"), ("k", "K"), ("fps", "fps"),
];

/// Sizes of a film that have names.
pub(super) const FORMATS: &[(&str, &str)] = &[("720p", "1280x720"), ("1080p", "1920x1080"), ("1440p", "2560x1440"), ("4k", "3840x2160"), ("uhd", "3840x2160"), ("2160p", "3840x2160")];

/// `10 cm`, `10centimeters`, `f/2.8`, `1920 x 1080`.
pub(super) fn units(all: Line, known: &Known) -> Vec<Line> {
    // `mug x 3` may be three of them, or one at 3.
    let whole = |p: &Piece| p.text.len() < 4 && p.text.chars().all(|c| c.is_ascii_digit());
    let axes = all.iter().any(|p| p.is("y") || p.is("z"));
    let times = all.windows(3).position(|w| ["x", "*", "×"].iter().any(|s| w[1].is(s)) && w[0].numbers().is_empty() && w[1].spaced && w[2].spaced && whole(&w[2]) && !axes);
    if let Some(k) = times.filter(|_| !known.names.contains("x")) {
        let mut many = all.clone();
        many.splice(k + 1..k + 3, [Piece::new(format!("x{}", all[k + 2].text))]);
        return [Some(many), all[k + 1].is("x").then(|| all.clone())].into_iter().flatten().flat_map(|w| united(w, known)).collect();
    }
    united(all, known)
}

fn united(all: Line, known: &Known) -> Vec<Line> {
    let film = all.first().is_some_and(|p| p.is("film"));
    let mut out: Line = vec![];
    let mut i = 0;
    while let Some(p) = all.get(i) {
        let next = |k: usize| all.get(i + k);
        let bare = |p: &Piece| p.text.ends_with(|c: char| c.is_ascii_digit()) && !p.is_word();
        let digits = p.text.len() - p.text.trim_start_matches(|c: char| "-.0123456789x".contains(c)).len();
        let suffix = &p.text[digits..];
        // `1280x720 fps` lacks a number.
        let counts = p.numbers().len() == 1;
        let in_list = out.last().is_some_and(|l: &Piece| l.is(","));
        // Only a camera has a stop.
        let films = all[0].is("shot") || all[0].is("camera") || !known.begins(&all[0].text);
        let named = |unit: &str| UNITS.iter().filter(|u| (u.1 != "fps" || counts) && !(u.1 == "s" && in_list)).find(|u| u.0 == unit || u.0.eq_ignore_ascii_case(unit) && unit.len() > 2).map(|u| u.1);
        // `tree 560 s` is not as tall as that.
        let lasts = ["shot", "film", "camera", "sound", "music", "title"].iter().any(|w| all[0].is(w)) || i > 0 && ["over", "after", "for", ".."].iter().any(|w| all[i - 1].is(w));
        let format = FORMATS.iter().find(|f| film && p.is(f.0));
        let clock = clock(p, next(1)).filter(|_| all[0].is("sun") || all[0].is("moon"));
        let (text, used) = if let Some(clock) = clock {
            clock
        } else if let Some((_, size)) = format {
            (size.to_string(), 1)
        } else if p.is("f") && next(1).is_some_and(|n| n.is("/")) && next(2).is_some_and(bare) {
            (format!("f{}", all[i + 2].text), 3)
        } else if p.is("f") && films && next(1).is_some_and(|n| n.spaced && bare(n)) && !known.names.contains("f") {
            (format!("f{}", all[i + 1].text), 2)
        } else if p.text.starts_with('F') && p.text.len() > 1 && bare(&Piece::new(&p.text[1..])) {
            (p.text.to_lowercase(), 1)
        } else if bare(p) && !in_list && next(1).is_some_and(|n| n.is("x") || n.is("by") || n.is("×")) && next(2).is_some_and(|n| n.numbers().len() == 1) {
            // The unit behind the last holds for all of them, and there may be a third.
            (format!("{}x{}", p.text, all[i + 2].text), 3)
        } else if let Some(unit) = named(suffix).filter(|_| digits > 0 && lexer::unit(suffix).is_none()) {
            (format!("{}{unit}", &p.text[..digits]), 1)
        } else if let Some((n, unit)) = next(1).filter(|_| bare(p)).and_then(|n| Some((n, named(&n.text).filter(|unit| !(in_list && n.spaced && *unit != "cm" || n.is("\"") && (n.spaced || all[0].is("shot")) || *unit == "s" && n.spaced && !lasts))?))) {
            // `5 in bowl` says where, not how much. In `30,2 mm` both may be meant.
            let where_to = n.is("in") && next(2).is_some_and(|w| w.is_word());
            if where_to || known.names.contains(&n.text) { (p.text.clone(), 1) } else { (format!("{}{unit}", p.text), 2) }
        } else {
            (p.text.clone(), 1)
        };
        let whole = used == 1 || !text.contains('x') || film;
        if used > 1 && !whole {
            // Three of them come in two steps.
            let mut rest = all[..i].to_vec();
            rest.push(Piece { text, spaced: p.spaced });
            rest.extend_from_slice(&all[i + used..]);
            return united(rest, known);
        }
        out.push(Piece { text, spaced: p.spaced });
        i += used;
    }
    // `1.6m x 0.9m`
    let unit = |p: &Piece| p.text.trim_start_matches(|c: char| "-.0123456789x".contains(c)).to_string();
    let same = |w: &[Piece]| !w[0].is_word() && w[2].number().is_some() && !unit(&w[2]).is_empty() && unit(&w[0]) == unit(&w[2]);
    while let Some(k) = out.windows(3).position(|w| ["x", "by", "×"].iter().any(|s| w[1].is(s)) && same(w)) {
        let size = format!("{}x{}", out[k].text.trim_end_matches(char::is_alphabetic), out[k + 2].text);
        out.splice(k..k + 3, [Piece { text: size, spaced: out[k].spaced }]);
    }
    vec![out]
}

/// `6pm`, `6 pm`, `6:30 am` and `18h` as the clock has it, and how many pieces that are.
pub(super) fn clock(p: &Piece, next: Option<&Piece>) -> Option<(String, usize)> {
    let digits = p.text.trim_end_matches(|c: char| c.is_alphabetic());
    let (half, used) = match &p.text[digits.len()..] {
        "" => (next.map_or("", |n| &n.text), 2),
        own => (own, 1),
    };
    let (hour, minute) = digits.split_once(':').unwrap_or((digits, "00"));
    let hour: usize = hour.parse().ok()?;
    let hour = match half.to_lowercase().as_str() {
        "am" if (1..=12).contains(&hour) => hour % 12,
        "pm" if (1..=12).contains(&hour) => hour % 12 + 12,
        "h" | "o'clock" if hour < 24 => hour,
        _ => return None,
    };
    Some((format!("{hour}:{minute}"), used))
}

/// Behind these a text stays in its quotes.
const LETTERS: &[&str] = &["title", "text", "say", "caption", "subtitle", "label", "content"];

/// Brackets, colons, equals signs and quotes: `cube(4)`, `size: 3`, `pos=[1,2,3]`, `"red"`. A
/// formula keeps all it has.
pub(super) fn brackets(all: Line, known: &Known) -> Vec<Line> {
    vec![opened(&all, known, all.first().map_or("", |p| &p.text))]
}

fn opened(all: &[Piece], known: &Known, head: &str) -> Line {
    let mut out: Line = vec![];
    let mut i = 0;
    let mut apart = false;
    while let Some(p) = all.get(i) {
        let spaced = p.spaced || apart;
        apart = false;
        let last = out.last().filter(|_| !spaced).map(|l| l.text.clone());
        match p.text.as_str() {
            "(" | "[" | "{" => {
                let end = closes(all, i);
                let inner = &all[i + 1..end.min(all.len())];
                // A formula keeps its brackets, and so does what goes on with a sign behind them.
                let goes_on = all.get(end + 1).is_some_and(|n| !n.spaced && is_sign(n));
                let ours = goes_on || last.is_some_and(|l| FUNCTIONS.contains(&l.as_str()));
                if ours || p.is("(") && inner.iter().any(is_formula) {
                    out.push(Piece { text: "(".into(), spaced });
                    out.extend(inner.iter().cloned());
                    out.push(Piece { text: ")".into(), spaced: false });
                } else {
                    out.extend(told(inner, known, head));
                }
                i = end;
                apart = !goes_on && !all.get(end + 1).is_some_and(|n| n.is(","));
            }
            // Whose value it is stands before the sign.
            "=" | ":" if all[..i].last().is_some_and(|b| b.is_word() || b.is_text()) && !(i > 1 && is_sign(&all[i - 2])) && all.get(i + 1).is_none_or(is_value) => apart = true,
            ")" | "]" | "}" => apart = true,
            // A part of a thing has a name, what is done to it stands before a bracket.
            "." if all.get(i + 2).is_some_and(|n| n.is("(") || n.is("=")) || i > 0 && depth(&all[i - 1]) < 0 => {
                let owner = out.last().map(|l| l.text.to_lowercase());
                if all.get(i + 2).is_some_and(|n| n.is("(")) && i > 0 && all[i - 1].is_word() && owner.is_some_and(|w| !known.has(&w)) {
                    out.pop();
                }
                apart = true;
            }
            text if p.is_text() && !out.last().is_some_and(|l| LETTERS.contains(&l.text.as_str())) && !LETTERS.contains(&head) => {
                let inner = text.trim_matches('"');
                let word = pieces(inner).0;
                let says = |w: &Piece| w.text.starts_with('#') || w.number().is_some() || known.has(&w.text.to_lowercase()) || shades::any(&w.text).is_some();
                // What begins with several words in quotes is no thing but a title.
                let plain = !word.is_empty() && word.iter().all(says) && (i > 0 || word.len() == 1);
                out.push(Piece { text: if plain { inner.into() } else { text.into() }, spaced });
            }
            _ => out.push(Piece { text: p.text.clone(), spaced }),
        }
        i += 1;
    }
    out
}

/// Where the bracket at `i` closes, or the end of the line.
fn closes(all: &[Piece], i: usize) -> usize {
    let mut deep = 0;
    for (k, p) in all.iter().enumerate().skip(i) {
        deep += depth(p);
        if deep == 0 {
            return k;
        }
    }
    all.len()
}

/// Can a value begin with it?
fn is_value(p: &Piece) -> bool {
    p.is_word() || p.is_text() || !p.numbers().is_empty() || p.text.starts_with('#') || p.is("-") || depth(p) > 0
}

/// What stands in a bracket, one after the other; nothing but numbers is a point or a size.
fn told(inner: &[Piece], known: &Known, head: &str) -> Line {
    let mut each: Vec<Vec<Piece>> = vec![vec![]];
    let mut deep = 0;
    for p in inner {
        deep += depth(p);
        if p.is(",") && deep == 0 { each.push(vec![]) } else { each.last_mut().expect("begins with one").push(p.clone()) }
    }
    // Only behind the last one a comma may stand for nothing.
    if each.len() > 1 && each[..each.len() - 1].iter().any(|e| e.is_empty()) {
        return inner.to_vec();
    }
    let each: Vec<Line> = each.iter().map(|e| opened(e, known, head)).filter(|e| !e.is_empty()).collect();
    let mut out = vec![];
    for (k, mut e) in each.into_iter().enumerate() {
        // `at 1,2, red`, but `[55% at 25,0,7 turn 35`
        let goes_on = k > 0 && e[0].number().is_some() && out.last().is_some_and(|l: &Piece| l.number().is_some());
        e[0].spaced = !goes_on;
        if goes_on {
            out.push(Piece { text: ",".into(), spaced: false });
        }
        out.extend(e);
    }
    out
}

/// `title Hello World`: what is to be read, without its quotes. Words that the statement knows
/// itself may belong to it or not where they adjoin.
pub(super) fn letters(mut all: Line, known: &Known) -> Vec<Line> {
    // Lettering that stands in the scene says how high it is.
    if all.first().is_some_and(|p| p.is("text")) && all.iter().any(Piece::is_text) && all.iter().all(|p| p.number().is_none_or(|n| n.1 == Unit::Time)) {
        all[0].text = "title".into();
    }
    let first = all.first().map_or("", |p| &p.text);
    let reads = first == "title" || instead::find(instead::LINES, &[first]).is_some_and(|(o, _)| o.same.iter().any(|s| s.starts_with("title")));
    if !reads || all.iter().any(Piece::is_text) {
        return vec![all];
    }
    let own: Vec<&str> = title::words().collect();
    let other = |p: &Piece| p.is_word() && !own.contains(&p.text.as_str()) && !known.names.contains(&p.text);
    let (Some(from), Some(to)) = (all.iter().skip(1).position(other).map(|k| k + 1), all.iter().rposition(other)) else { return vec![all] };
    let adjoins = |k: usize| k > 0 && all.get(k).is_some_and(|p| p.is_word() && !all[from].text.starts_with(char::is_uppercase));
    let mut ways = vec![];
    for a in if adjoins(from - 1) { vec![from, 1] } else { vec![from] } {
        for b in if adjoins(to + 1) { vec![to, all.len() - 1] } else { vec![to] } {
            let text = format!("\"{}\"", line(&all[a..=b]));
            ways.push([all[..a].to_vec(), vec![Piece::new(text)], all[b + 1..].to_vec()].concat());
        }
    }
    ways
}
