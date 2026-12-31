//! `em words`: every word of the library by subject, or what single words
//! mean.

use crate::answer::{Answer, End};
use crate::args::Args;
use crate::card;
use crate::phrase::{few, size};
use crate::source::list;
use em_lang::{nearest, Entry, Film, Kind, Takes};

pub fn words(args: &Args, answer: &Answer) -> Result<End, String> {
    let film = Film::compile("").map_err(|e| list("std", &e))?;
    if args.words.is_empty() {
        for (about, names) in film.words() {
            answer.line(format!("{about}: {}", names.join(" ")));
        }
    }
    for line in args.words.iter().flat_map(|w| explain(&film, w)) {
        answer.line(line);
    }
    Ok(End::Good)
}

/// What the library knows about a word, or else what the card says about it and
/// what it is another name for, or else the words that are nearest.
fn explain(film: &Film, word: &str) -> Vec<String> {
    let word = &*word.to_lowercase();
    let entries = film.explain(word);
    let known = entries.iter().flat_map(|e| entry(word, e));
    let page = |name: &str| if name.is_empty() { "em card".into() } else { format!("em card {name}") };
    let said = card::about(word).into_iter().map(|(name, text)| format!("{word}, from {}: {}", page(name), text.replace('\n', " ")));
    let also = film.understood(word).into_iter().map(|(said, meant)| format!("{word}: `{said}` is understood as `{meant}`"));
    // A colour may be a word of the language as well, as `white 5600K` is.
    let more = said.filter(|_| entries.iter().all(|e| e.kind == Kind::Color)).chain(also.filter(|_| entries.is_empty()));
    let told: Vec<String> = known.chain(more).collect();
    if !told.is_empty() {
        return told;
    }
    let mut near = film.like(word);
    if let Some(w) = nearest(word, card::words()).filter(|w| !near.contains(w)) {
        near.insert(0, w);
    }
    let near = if near.is_empty() { "em words lists all there are".into() } else { format!("near it: {}", near.join(", ")) };
    vec![format!("{word}: no such word; {near}")]
}

/// `mug: thing, 11.7x9.8x8.4cm. A mug with a handle.`, what it takes, and what it
/// is made of.
fn entry(word: &str, e: &Entry) -> Vec<String> {
    let kind = match e.kind {
        Kind::Thing => "thing",
        Kind::Material => "material",
        Kind::Treatment => "treatment of a material",
        Kind::Place => "place",
        Kind::Light => "light",
        Kind::Look => "look",
        Kind::Color => "colour",
    };
    let parent = e.parent.as_ref().map(|p| format!(", a kind of {p}"));
    let extent = e.built.as_ref().map(|b| format!(", {}", size(&b.size.to_array())));
    let about = (!e.about.is_empty()).then(|| format!(". {}", e.about));
    let head = [Some(format!("{word}: {kind}")), parent, extent, about].into_iter().flatten().collect();
    let takes = match (e.kind, &e.takes[..]) {
        (Kind::Treatment, [s]) => Some(format!("  takes one number: {}, otherwise {}", s.name, s.default)),
        _ => settings(e),
    };
    let of = e.built.as_ref().map(|b| format!("  made of {}", few(&b.of)));
    [Some(head), takes, of].into_iter().flatten().collect()
}

/// `  numbers h 9.6, r 4.1; text say "Pilsner"; words half slice`
fn settings(e: &Entry) -> Option<String> {
    let groups = [("numbers", Takes::Number), ("text", Takes::Text), ("colours", Takes::Color), ("materials", Takes::Material), ("words", Takes::Word)];
    let told = groups.iter().filter_map(|(name, takes)| {
        let own: Vec<String> = e.takes.iter().filter(|s| s.takes == *takes).map(|s| format!("{} {}", s.name, s.default).trim_end().into()).collect();
        (!own.is_empty()).then(|| format!("{name} {}", own.join(", ")))
    });
    let told: Vec<String> = told.collect();
    (!told.is_empty()).then(|| format!("  {}", told.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(word: &str) -> Vec<String> {
        explain(&Film::compile("").unwrap(), word)
    }

    #[test]
    fn a_thing_is_told_with_its_size_and_what_it_takes() {
        let all = told("record");
        assert_eq!(all.len(), 3, "{all:?}");
        assert!(all[0].starts_with("record: thing, 3") && all[0].contains("cm. "), "{all:?}");
        assert!(all[1].starts_with("  text say \"Night Songs\"; colours sleeve ") && all[2].starts_with("  made of "), "{all:?}");
    }

    #[test]
    fn materials_and_treatments_tell_what_can_be_set() {
        let all = told("walnut");
        assert!(all[0].starts_with("walnut: material, a kind of wood. ") && all[1].contains("colours color "), "{all:?}");
        assert!(told("dusty")[1].starts_with("  takes one number: k, otherwise 0.5"));
        assert_eq!(told("window").iter().filter(|l| l.starts_with("window: ")).count(), 2);
    }

    #[test]
    fn other_words_are_told_from_the_card_or_by_what_is_near() {
        assert!(told("drop")[0].starts_with("drop, from em card: ") && told("drop")[0].contains("`drop "));
        assert!(told("mugg")[0].starts_with("mugg: no such word; near it: mug"));
        assert!(told("glas")[0].starts_with("glas: no such word; near it: glass, "));
        assert!(told("Mug")[0].starts_with("mug: thing, "));
        assert_eq!(told(""), [": no such word; em words lists all there are"]);
        assert_eq!(told("qwrtzu"), ["qwrtzu: no such word; em words lists all there are"]);
        let white = told("white");
        assert!(white[0].starts_with("white: colour") && white[1].contains("`white 5600K`"), "{white:?}");
        assert!(told("dawn").iter().any(|l| l.contains("`sun dawn`")), "{:?}", told("dawn"));
        assert_eq!(told("mist"), ["mist: `mist` is understood as `haze`"]);
    }

    /// What the list names can be asked for, and it names what a film begins its lines
    /// with. Things come first in it: they are looked up where the list has them from,
    /// and to build them all takes long.
    #[test]
    fn every_word_of_the_list_is_told() {
        let film = Film::compile("").unwrap();
        let all = film.words();
        for w in all.iter().skip_while(|(subject, _)| *subject != "ground").flat_map(|(_, names)| names) {
            assert!(!explain(&film, w)[0].contains("no such word"), "{w}");
        }
        for w in ["sea", "land", "lake", "waterfall", "steam", "moss", "candlewax", "sow", "haze", "drop"] {
            assert!(all.iter().any(|(_, names)| names.contains(&w)), "{w}");
        }
    }

    /// The first page ends with words of the others that can be asked for.
    #[test]
    fn words_named_at_the_end_of_the_card_are_told() {
        let card = include_str!("../../../docs/LANGUAGE.md");
        let named = card.split("tells of single words from them too:").nth(1).unwrap().split("\n\n").next().unwrap();
        let film = Film::compile("").unwrap();
        let words: Vec<&str> = named.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        assert!(words.len() > 30, "{words:?}");
        for w in words {
            let all = explain(&film, w);
            assert!(!all[0].contains("no such word") && all.iter().all(|l| !l.starts_with(&format!("{w}, from em card: "))), "{all:?}");
            assert!(all.iter().any(|l| !l.ends_with(&format!(": `{w}`"))), "{all:?}");
        }
    }
}
