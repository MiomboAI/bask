//! `em words`: every word of the library by subject, or what single words
//! mean.

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use crate::card;
use crate::json::{lengths, object, Json};
use crate::phrase::{few, size};
use em_lang::{instead, nearest, Entry, Film, Kind, Takes};

pub fn words(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let film = Film::compile("").map_err(|e| Wrong::film("std", e))?;
    if args.words.is_empty() {
        for (about, names) in film.words() {
            answer.line(format!("{about}: {}", names.join(" ")));
            answer.item("subjects", object([("about", about.into()), ("words", names.into_iter().collect())]));
        }
    }
    let mut end = End::Good;
    for word in args.words.iter().map(|w| w.to_lowercase()) {
        for meaning in meanings(&film, &word) {
            if let Meaning::None(_) | Meaning::Instead(_) = meaning {
                end = End::Unknown;
            }
            meaning.lines(&word).iter().for_each(|l| answer.line(l));
            answer.item("words", meaning.facts(&word));
        }
    }
    Ok(end)
}

/// What there is to say about a word.
enum Meaning {
    /// What the library knows.
    Known(Entry),
    /// A page of the card, and what it says there.
    Card(&'static str, String),
    /// How it is written, and as what that is understood.
    Understood(String, String),
    /// It is no word, and what to say in its place.
    Instead(String),
    /// It is no word. These are near.
    None(Vec<String>),
}

/// What the library knows about a word, or else what the card says about it and
/// what it is another name for, or else the words that are nearest.
fn meanings(film: &Film, word: &str) -> Vec<Meaning> {
    let known = film.explain(word);
    // A colour may be a word of the language as well, as `white 5600K` is.
    let (only_color, unknown) = (known.iter().all(|e| e.kind == Kind::Color), known.is_empty());
    let said = card::about(word).into_iter().filter(|_| only_color).map(|(page, text)| Meaning::Card(page, text.replace('\n', " ")));
    let also = film.understood(word).into_iter().filter(|_| unknown).map(|(said, meant)| Meaning::Understood(said.to_string(), meant.to_string()));
    let all: Vec<Meaning> = known.into_iter().map(Meaning::Known).chain(said).chain(also).collect();
    if !all.is_empty() {
        return all;
    }
    if let Some(other) = instead(word) {
        return vec![Meaning::Instead(format!("no such word{other}"))];
    }
    let mut near = film.like(word);
    if let Some(w) = nearest(word, card::words()).filter(|w| !near.contains(w)) {
        near.insert(0, w);
    }
    vec![Meaning::None(near.into_iter().map(String::from).collect())]
}

impl Meaning {
    fn lines(&self, word: &str) -> Vec<String> {
        match self {
            Meaning::Known(e) => entry(word, e),
            Meaning::Card(page, text) => vec![format!("{word}, from {}: {text}", called(page))],
            Meaning::Understood(said, meant) => vec![format!("{word}: `{said}` is understood as `{meant}`")],
            Meaning::Instead(text) => vec![format!("{word}: {text}")],
            Meaning::None(near) if near.is_empty() => vec![format!("{word}: no such word; em words lists all there are")],
            Meaning::None(near) => vec![format!("{word}: no such word; near it: {}", near.join(", "))],
        }
    }

    fn facts(&self, word: &str) -> Json {
        let word = ("word", word.into());
        match self {
            Meaning::Known(e) => {
                let takes = e.takes.iter().map(|s| object([("name", s.name.clone().into()), ("kind", sort(s.takes).into()), ("default", s.default.clone().into())]));
                let (size, made) = e.built.as_ref().map_or((Json::List(vec![]), vec![]), |b| (lengths(&b.size.to_array()), b.of.clone()));
                object([word, ("kind", kind(e).into()), ("of", e.parent.clone().unwrap_or_default().into()), ("about", e.about.clone().into()), ("size", size), ("takes", takes.collect()), ("made", made.into_iter().collect())])
            }
            Meaning::Card(page, text) => object([word, ("from", called(page).into()), ("text", text.clone().into())]),
            Meaning::Understood(said, meant) => object([word, ("text", said.clone().into()), ("means", meant.clone().into())]),
            // None at all is an answer too.
            Meaning::Instead(text) => Json::from([word, ("near", Json::List(vec![])), ("text", text.clone().into())]),
            Meaning::None(near) => Json::from([word, ("near", near.iter().cloned().collect())]),
        }
    }
}

/// How a page of the card is asked for.
fn called(page: &str) -> String {
    if page.is_empty() { "em card".into() } else { format!("em card {page}") }
}

fn kind(e: &Entry) -> &'static str {
    match e.kind {
        Kind::Thing => "thing",
        Kind::Material => "material",
        Kind::Treatment => "treatment of a material",
        Kind::Place => "place",
        Kind::Light => "light",
        Kind::Look => "look",
        Kind::Color => "colour",
    }
}

fn sort(takes: Takes) -> &'static str {
    match takes {
        Takes::Number => "number",
        Takes::Text => "text",
        Takes::Color => "colour",
        Takes::Material => "material",
        Takes::Word => "word",
    }
}

/// `mug: thing, 11.7x9.8x8.4cm. A mug with a handle.`, what it takes, and what it
/// is made of.
fn entry(word: &str, e: &Entry) -> Vec<String> {
    let parent = e.parent.as_ref().map(|p| format!(", a kind of {p}"));
    let extent = e.built.as_ref().map(|b| format!(", {}", size(&b.size.to_array())));
    let about = (!e.about.is_empty()).then(|| format!(". {}", e.about));
    let head = [Some(format!("{word}: {}", kind(e))), parent, extent, about].into_iter().flatten().collect();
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

    fn explain(film: &Film, word: &str) -> Vec<String> {
        let word = &word.to_lowercase();
        meanings(film, word).iter().flat_map(|m| m.lines(word)).collect()
    }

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
