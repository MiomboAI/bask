//! What to say of a line of which nothing can be made, if what is wrong with one of its words does
//! not lead to what it was meant to say.

use super::order::NUMBERS;
use super::settings::{names, POSITION};
use super::words::says_nothing;
use super::Known;
use crate::ast::Unit;
use crate::eval::FUNCTIONS;
use crate::instead;
use crate::pieces::{pieces, Piece};

/// What to say besides of a line in another language that has sizes or places in it: there they may
/// be in metres.
pub(crate) fn measured(line: &str) -> Option<&'static str> {
    let (said, _) = pieces(line);
    let call = |w: &[Piece]| w[0].is_word() && w[1].is("(") && !w[1].spaced && !FUNCTIONS.contains(&w[0].text.as_str());
    let foreign = said.iter().any(|p| p.is("[")) || said.windows(2).any(call);
    let sized = said.iter().any(|p| p.is("[") || ["r", "radius"].into_iter().chain(names()).chain(POSITION.iter().copied()).any(|n| p.is(n)));
    let bare = said.iter().any(|p| p.number().is_some_and(|n| n.1 == Unit::None && n.0 != 0.0));
    (foreign && sized && bare).then_some("a number by itself is in cm")
}

/// Something better than `told`, which is what is known of the mistake.
pub(crate) fn advice(line: &str, told: &str, known: &Known) -> Option<String> {
    let (said, _) = pieces(line);
    let first = said.first().filter(|p| p.is_word())?;
    let words = |from: usize| said[from..].iter().take_while(|p| p.is_word()).take(4).map(|p| p.text.as_str()).collect::<Vec<_>>();
    // Several words have a meaning that none of them has by itself.
    if let Some((row, n)) = instead::find(instead::LINES, &words(0)).filter(|(_, n)| *n > 1) {
        return Some(format!("'{}' is not said here{}", words(0)[..n].join(" "), row.told()));
    }
    let also = |more: &str| Some(format!("{told}; {more}"));
    if first.is("for") {
        return also("it is written so: for i 10, and what is repeated stands below it, indented");
    }
    if first.is("text") && !said.iter().any(|p| p.number().is_some()) {
        return also("that is lettering to be touched, as in: text \"A\" 12; what stands over the picture is a title: title \"A\"");
    }
    let parts = said.windows(3).any(|w| w[0].is_word() && w[1].is(".") && w[2].is_word() && !w[2].spaced);
    if parts && first.is("camera") {
        return also("a camera looks at what stands behind on, as in: shot 4s on mug");
    }
    if parts {
        return also("what is done to a thing stands behind it, as in: mug at 5,0 turn 45");
    }
    // `a round wooden table`, `add a cat`
    let begins = said.iter().position(|p| !says_nothing(&p.text)).filter(|k| *k > 0 && !known.has(&first.text));
    if let Some(k) = begins {
        for at in (k..said.len()).take_while(|at| said[*at].is_word()) {
            if let Some((row, n)) = instead::find(instead::LINES, &words(at)) {
                return Some(format!("'{}' is no thing that there is{}", words(at)[..n].join(" "), row.told()));
            }
            if known.thing(&said[at].text) {
                return Some(format!("a line begins with what there is, and the rest stands behind it: {}", said[at].text));
            }
        }
        return None;
    }
    if let Some((_, n)) = NUMBERS.iter().find(|n| first.is(n.0)) {
        if let Some((row, n)) = instead::find(instead::LINES, &words(1)) {
            return Some(format!("'{}' is no thing that there is{}", words(1)[..n].join(" "), row.told()));
        }
        let thing = said.iter().find_map(|p| known.each(&p.text)).unwrap_or("mug");
        return Some(format!("how many is said behind row, scatter or stack, as in: row {n} {thing}"));
    }
    // The sign that is told may be the smaller mistake.
    let sign = told.starts_with("did not expect") || told.starts_with("unexpected");
    let row = instead::find(instead::LINES, &words(0)).filter(|_| sign && !known.begins(&first.text));
    if let Some((row, _)) = row {
        return also(&format!("'{}' is no line here{}", first.text, row.told()));
    }
    // `INT. KITCHEN - MORNING`
    let place = said.iter().map(|p| p.text.to_lowercase()).find(|w| known.lib.sets.contains_key(w));
    place.filter(|_| sign && !known.begins(&first.text)).and_then(|place| also(&format!("a place stands on a line by itself: {place}")))
}
