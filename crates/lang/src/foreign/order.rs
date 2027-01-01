//! What is said in another order, or with a word left out.

use super::settings::{settings, FORMAT, NUMBER, RATE};
use super::words::POURED;
use super::{Known, Line};
use crate::arrange::ARRANGE;
use crate::args::MEASURES;
use crate::ast::Unit;
use crate::instead;
use crate::pieces::Piece;
use crate::place::RELATIONS;
use crate::whereabouts;

pub(super) const NUMBERS: &[(&str, usize)] = &[("two", 2), ("three", 3), ("four", 4), ("five", 5), ("six", 6), ("seven", 7), ("eight", 8), ("nine", 9), ("ten", 10), ("dozen", 12), ("twelve", 12), ("pair", 2)];

/// `3 mugs`, `three red mugs`, `mug x3`, `mug count 5`, `row of 5 apples`. Where there are several and
/// nobody says how many, nothing can be made of it.
pub(super) fn count(all: Line, known: &Known) -> Vec<Line> {
    let arranged = all.first().is_some_and(|p| ARRANGE.contains(&p.text.as_str()));
    let number = |p: &Piece| NUMBERS.iter().find(|n| p.is(n.0)).map(|n| n.1.to_string()).or_else(|| {
        let digits = p.text.trim_start_matches(['x', 'X', '×']).trim_end_matches(['x', 'X', '×']);
        digits.parse::<usize>().ok().filter(|n| (2..1000).contains(n)).map(|n| n.to_string())
    });
    let several = all.iter().position(|p| known.one(&p.text).is_some());
    let mut rest = all.clone();
    for p in &mut rest {
        if let Some(one) = known.each(&p.text).map(String::from) {
            p.text = one;
        }
    }
    // `3x3 mugs` and `3x3 grid of mugs`, but not `120x60 table`.
    let field = |p: &Piece| p.text.split_once('x').is_some_and(|(a, b)| [a, b].iter().all(|n| n.parse::<usize>().is_ok()));
    let grid = all.get(1).is_some_and(|p| p.is("grid"));
    if all.first().is_some_and(field) && (grid || several == Some(1)) {
        return vec![[vec![Piece::new("grid"), rest[0].clone()], rest[1 + grid as usize..].to_vec()].concat()];
    }
    if arranged {
        let told = all.iter().skip(1).any(|p| !p.numbers().is_empty());
        return if told { vec![rest] } else if several.is_none() { vec![all] } else { vec![] };
    }
    let named = all.iter().position(|p| NUMBER.iter().any(|n| p.is(n))).filter(|k| *k > 0 && !known.names.contains(&all[*k].text) && all.get(k + 1).is_some_and(|v| number(v).is_some()));
    let times = all.iter().position(|p| p.text.len() > 1 && p.text.starts_with(['x', 'X', '×']) && number(p).is_some());
    // `mugs 3`
    let behind = several.filter(|k| *k == 0 && all.get(1).is_some_and(|p| number(p).is_some()) && !all.get(2).is_some_and(|p| p.is(","))).map(|_| 1);
    let first = all.first().and_then(|p| number(p)).filter(|_| all.get(1).is_some_and(|p| p.is_word()));
    let (n, gone) = match (&first, times.or(behind), named) {
        (Some(n), _, _) => (n.clone(), 0..1),
        (_, Some(k), _) => (number(&all[k]).expect("was read"), k..k + 1),
        (_, _, Some(k)) => (number(&all[k + 1]).expect("was read"), k..k + 2),
        _ => return if several.is_some() { vec![] } else { vec![all] },
    };
    rest.drain(gone);
    if !rest.iter().any(|p| known.thing(&p.text) || known.names.contains(&p.text)) {
        return vec![];
    }
    // `4 plates in a circle`, which has been called a disc by now.
    let shape = match &rest[..] {
        [.., a, b] if a.is("in") && ["row", "line"].iter().any(|w| b.is(w)) => Some("row"),
        [.., a, b] if a.is("in") && ["ring", "disc"].iter().any(|w| b.is(w)) => Some("ring"),
        _ => None,
    };
    if shape.is_some() {
        rest.truncate(rest.len() - 2);
    }
    let mut ways = order(rest, known);
    ways.iter_mut().for_each(|w| drop(w.splice(0..0, [Piece::new(shape.unwrap_or("row")), Piece::new(n.clone())])));
    // What one drinks from is called so as well.
    if let Some(k) = ways[0].iter().position(|p| p.is("glasses")) {
        let mut other = ways[0].clone();
        other[k].text = "tumbler".into();
        ways.push(other);
    }
    // A thing may have a setting that is called so.
    if named.is_some() && first.is_none() && times.is_none() { [vec![all], ways].concat() } else { ways }
}

/// `red mug`, `night sky`, `on table mug`, `3s close on mug`: what a line is about comes first.
pub(super) fn order(mut all: Line, known: &Known) -> Vec<Line> {
    // Where it is stands behind it, and how it is turned. Both may be said, and no more.
    for _ in 0..2 {
        let used = where_to(&all);
        if used > 0 && all.get(used).is_some_and(Piece::is_word) {
            all.rotate_left(used);
        }
    }
    if where_to(&all) > 0 {
        return vec![all];
    }
    let Some(first) = all.first() else { return vec![all] };
    let behind = |head: &str| [vec![Piece::new(head)], all.clone()].concat();
    if known.begins(&first.text) || known.names.contains(&first.text) && !first.is_text() {
        return vec![timed(all)];
    }
    if known.lib.fixtures.contains_key(&first.text) {
        return vec![behind("light")];
    }
    let heads = whereabouts::behind(&first.text);
    // What is said of a camera needs a shot, if it says how long or of what. From where may as well
    // belong to the shot before.
    let of_it = |p: &Piece| is_time(p) || p.is("on");
    let point = first.is("from") || first.is("to");
    if !point && !known.quality(&first.text) && !all.iter().any(|p| p.is("shot")) && all.iter().any(of_it) && !heads.is_empty() && heads.iter().all(|h| h.starts_with("shot")) {
        return vec![timed(behind("shot"))];
    }
    let ends = |p: &Piece| RELATIONS.contains(&p.text.as_str()) || ["at", "with", "to", "from"].contains(&p.text.as_str()) || MEASURES.iter().any(|m| p.is(m.0)) || p.is(",");
    let front = 1 + all.iter().skip(1).take_while(|p| !ends(p)).count();
    let begins = all[..front].iter().rposition(|p| known.begins(&p.text));
    if let Some(k) = begins {
        // What stands before the thing says what it is like. A lens before the sun is that of a shot
        // whose first word is missing.
        let lasts = ["shot", "film", "fade", "music", "sound"].iter().any(|w| all[k].is(w));
        let like = |p: &Piece| known.quality(&p.text) && !POURED.contains(&p.text.as_str()) || p.text.starts_with('#') || !known.thing(&all[k].text) && !ends(p) && (lasts || p.numbers().is_empty());
        if !all[..k].iter().all(like) {
            return vec![all];
        }
        let line = [&all[k..k + 1], &all[..k], &all[k + 1..]].concat();
        return vec![timed(line)];
    }
    // A word that only one statement knows needs no more than that.
    if [RATE, FORMAT].iter().any(|w| w.contains(&first.text.as_str())) {
        return settings(behind("film"), known);
    }
    match &heads[..] {
        // A time of day is said alone; whoever says piano may want to see one, and so it is with a
        // city.
        [one] if instead::say(instead::LINES, &first.text).is_none() && !one.contains(' ') && !known.quality(&first.text) && (all.len() > 1 || one == "sky" || one == "sun") => vec![behind(one)],
        _ => vec![all],
    }
}

/// How many pieces at the beginning say where something is or how it is turned.
fn where_to(all: &[Piece]) -> usize {
    let points = all.iter().skip(1).take_while(|p| !p.numbers().is_empty() || p.is(",")).count();
    let begins = all.first().is_some_and(|p| RELATIONS.contains(&p.text.as_str()) || points > 0 && ["at", "turn", "tilt", "scale"].iter().any(|m| p.is(m)));
    let named = 1 + all.get(1).is_some_and(|p| p.is("the")) as usize;
    if begins { 1 + points.max(named) } else { 0 }
}

pub(super) fn is_time(p: &Piece) -> bool {
    p.number().is_some_and(|n| n.1 == Unit::Time)
}

/// How long a shot is comes first.
fn timed(mut all: Line) -> Line {
    // It stands by itself: `over 2s` is another time, and so is one end of `1s..3s`.
    let alone = |k: usize| {
        let other = ["over", "after", "..", ",", "(", "+", "-", "*", "/"];
        let beside = |p: Option<&Piece>| p.is_some_and(|p| other.iter().any(|w| p.is(w)));
        !beside(all.get(k - 1)) && !beside(all.get(k + 1).filter(|n| !n.is_word())) && !all[k - 2].is("fade")
    };
    let time = all.iter().position(is_time).filter(|k| *k > 1 && all[0].is("shot") && alone(*k));
    if let Some(k) = time {
        let mut time = all.remove(k);
        time.spaced = true;
        all.insert(1, time);
    }
    all
}

/// `shot 3s mug`: what it looks at is named behind `on`.
pub(super) fn aimed(all: Line, known: &Known) -> Vec<Line> {
    let thing = |p: &Piece| known.names.contains(&p.text) || known.thing(&p.text) && !whereabouts::behind(&p.text).iter().any(|h| h.starts_with("shot"));
    let bound = ["on", "of", "focus", "rack", "at", "from", "to", "over", "behind"];
    let spoken = all.iter().any(|p| bound.contains(&p.text.as_str()));
    let k = all.iter().skip(1).position(thing).filter(|_| all[0].is("shot") && !spoken);
    let mut ways = vec![all.clone()];
    if let Some(k) = k {
        let mut other = all;
        other.insert(k + 1, Piece::new("on"));
        ways.push(other);
    }
    ways
}

/// `mug 5,0`: a point is where something is, if nothing else is said of it. A camera may be there or
/// look there.
pub(super) fn places(all: Line, _: &Known) -> Vec<Line> {
    let mut ways = vec![all.clone()];
    let comma = all.iter().rposition(|p| p.is(",")).filter(|_| !all[0].is("shot") && !all[0].is("camera"));
    if let Some(mut k) = comma.filter(|_| !all.iter().any(|p| p.is("at") || p.is("from"))) {
        while k > 1 && (all[k - 1].is(",") || !all[k - 1].numbers().is_empty() && !all[k].spaced) {
            k -= 1;
        }
        let word = k.checked_sub(1).map(|b| &all[b]);
        if k > 0 && !all[k].is(",") && word.is_some_and(|w| w.is_text() || w.number().is_some() || w.is_word() && !MEASURES.iter().any(|m| w.is(m.0))) {
            let mut other = all.clone();
            other[k].spaced = true;
            other.insert(k, Piece::new("at"));
            ways.push(other);
        }
    }
    ways
}
