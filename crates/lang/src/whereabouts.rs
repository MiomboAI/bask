//! Where the words of the language belong. Whoever writes one of them in another place has spelt it
//! right: they are told where it goes, not of a word that looks like it.

use crate::args::MEASURES;
use crate::build::{is_taken, spoken};
use crate::eval::{named_color, COLORS, FUNCTIONS};
use crate::index;
use crate::lexicon::Kind;
use crate::material::is_property;
use crate::place::RELATIONS;
use crate::worked::WORKS;
use crate::{air, idiom, lamps, look, prims, sound, stage, title, view};

/// The statements that have words of their own, how a line of each begins, and the words.
fn statements() -> [(&'static str, Vec<&'static str>); 10] {
    [
        ("sky", air::words("sky")),
        ("sun", air::words("sun")),
        ("haze", air::words("haze")),
        ("wind", air::words("wind")),
        ("sound", sound::voices().collect()),
        ("music", sound::music().collect()),
        ("light", stage::words().collect()),
        ("shot 4s", view::words().collect()),
        ("title \"A\"", title::words().collect()),
        ("look", look::words().collect()),
    ]
}

/// Has it words of its own, and is no thing?
pub(crate) fn is_statement(head: &str) -> bool {
    head == "moon" || statements().iter().any(|s| s.0.split(' ').next() == Some(head))
}

/// All words that are not those of the library.
pub(crate) fn words() -> impl Iterator<Item = &'static str> {
    let said = statements().into_iter().flat_map(|s| s.1);
    let heads = spoken().into_iter().chain(["camera", "look", "film", "shot", "fade"]);
    let shapes = prims::all().map(|p| p.name).chain(lamps::LAMPS.iter().map(|l| l.name));
    let other = RELATIONS.iter().copied().chain(MEASURES.iter().map(|m| m.0)).chain(WORKS.iter().map(|w| w.0)).chain(["at", "with"]);
    said.chain(heads).chain(shapes).chain(other).chain(COLORS.iter().map(|c| c.0))
}

/// How a line may begin in which this word says something: `sky` for `night`.
pub(crate) fn behind(word: &str) -> Vec<String> {
    let own = statements().into_iter().filter(|s| s.1.contains(&word)).map(|s| s.0.to_string());
    let mut all: Vec<String> = own.collect();
    // Their other names stand in phrases: `sun dawn`.
    for (said, _) in idiom::understood(word) {
        if let Some((head, _)) = said.split_once(' ') {
            let head = if head == "shot" { "shot 4s" } else { head };
            if !all.iter().any(|h| h == head) {
                all.push(head.into());
            }
        }
    }
    all
}

/// The same in words, if it can only be a few of them.
pub(crate) fn told(word: &str) -> Option<String> {
    if RELATIONS.contains(&word) {
        return Some(if word == "in" { "flower in vase".into() } else { format!("mug {word} table") });
    }
    let all = behind(word);
    let begins = is_statement(word) || word == "fade" || index::find(Kind::Place, word).is_some();
    let place = begins.then(|| format!("{word} on a line by itself"));
    let lines: Vec<String> = place.into_iter().chain(all.iter().map(|head| format!("{head} {word}"))).collect();
    (1..=3).contains(&lines.len()).then(|| lines.join(", or "))
}

/// Has it a meaning anywhere in the language or its library?
pub(crate) fn is_ours(word: &str) -> bool {
    let kinds = [Kind::Thing, Kind::Material, Kind::Treatment, Kind::Place, Kind::Light, Kind::Look];
    let spoken = || is_taken(word) || RELATIONS.contains(&word) || FUNCTIONS.contains(&word) || is_property(word) || named_color(word).is_some();
    let said = || MEASURES.iter().any(|m| m.0 == word) || WORKS.iter().any(|w| w.0 == word);
    kinds.iter().any(|k| index::find(*k, word).is_some()) || spoken() || said() || !behind(word).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_in_the_wrong_place_is_told_where_it_goes() {
        for (word, lines) in [("night", "sky night"), ("sunset", "sun sunset"), ("piano", "music piano"), ("under", "mug under table")] {
            assert_eq!(told(word).as_deref(), Some(lines), "{word}");
        }
        // Too many take it, or none.
        for word in ["left", "mug", "beaker"] {
            assert_eq!(told(word).filter(|l| !l.starts_with("mug")), None, "{word}");
        }
    }

    #[test]
    fn what_the_language_knows_is_ours() {
        for word in ["left", "wind", "back", "moon", "ball", "sofa", "kitchen", "oak", "wet", "turn", "cos", "red", "noir", "night", "softbox"] {
            assert!(is_ours(word), "{word}");
        }
        for word in ["beaker", "desk", "nihgt"] {
            assert!(!is_ours(word), "{word}");
        }
    }
}
