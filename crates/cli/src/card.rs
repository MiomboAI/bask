//! `em card`: what an author has to know, a page at a time, and what the card
//! says about a single word.

use crate::answer::{Answer, End};
use crate::args::Args;

const CARD: &str = include_str!("../../../docs/LANGUAGE.md");
/// Begins a topic of the card.
const TOPIC: &str = "\n## ";
/// Encloses an example of several lines.
const FENCE: &str = "```";
/// Sentences told about a word.
const SAID: usize = 3;

/// The first page, or the topic asked for.
pub fn card(args: &Args, answer: &Answer) -> Result<End, String> {
    answer.line(page(args.file())?.trim_end());
    Ok(End::Good)
}

/// The pages and their names; the first has none.
fn pages(card: &str) -> impl Iterator<Item = (&str, &str)> + Clone {
    card.split(TOPIC).enumerate().map(|(i, p)| (if i == 0 { "" } else { p.lines().next().unwrap_or_default() }, p))
}

fn page(topic: &str) -> Result<&'static str, String> {
    let all: Vec<&str> = pages(CARD).map(|p| p.0).skip(1).collect();
    let found = pages(CARD).find(|p| p.0 == topic).map(|p| p.1);
    found.ok_or_else(|| format!("no page about '{topic}', only {}", all.join(" ")))
}

/// What the card says about a word of the language: the page, and the parts of
/// a sentence that show how the word is written.
pub fn about(word: &str) -> Vec<(&'static str, String)> {
    said(CARD, word)
}

/// Every word that the card shows how to write. In capitals are texts of its examples.
pub fn words() -> impl Iterator<Item = &'static str> {
    pages(CARD).flat_map(|p| paragraphs(p.1)).flat_map(code).flat_map(parts).filter(|w| w.len() > 2 && w.chars().all(char::is_lowercase))
}

fn said<'a>(card: &'a str, word: &str) -> Vec<(&'a str, String)> {
    let shows = |text: &str| code(text).any(|c| parts(c).any(|p| p == word));
    let opens = |text: &str| code(text).any(|c| parts(c).next() == Some(word));
    let mut all: Vec<(bool, &str, String)> = vec![];
    for (name, page) in pages(card) {
        for (heading, text) in paragraphs(page).map(headed) {
            let sentences = cut(text, ".;").into_iter().filter(|s| shows(s));
            all.extend(sentences.map(|s| {
                // Of a list only what is about the word, and what is said
                // about all of it.
                let kept: Vec<&str> = cut(s, ",").into_iter().filter(|p| shows(p) || code(&bare(p)).next().is_none()).collect();
                (!opens(s), name, format!("{heading}{}", kept.join(", ")))
            }));
        }
    }
    // Where the word comes first in what is written, it is what the sentence
    // is about.
    let best = all.iter().map(|s| s.0).min();
    all.into_iter().filter(|s| Some(s.0) == best).take(SAID).map(|s| (s.1, s.2)).collect()
}

/// The text of a page without its examples of several lines, in paragraphs. A
/// heading in bold begins one.
fn paragraphs(page: &str) -> impl Iterator<Item = &str> {
    let prose = page.split(FENCE).step_by(2);
    prose.flat_map(|p| p.split("\n\n")).flat_map(|p| {
        let starts: Vec<usize> = std::iter::once(0).chain(p.match_indices("\n**").map(|m| m.0 + 1)).chain([p.len()]).collect();
        starts.windows(2).map(|w| &p[w[0]..w[1]]).collect::<Vec<_>>()
    })
}

/// `**Light** ...` as `Light: ` and the rest.
fn headed(paragraph: &str) -> (String, &str) {
    match paragraph.trim().strip_prefix("**").and_then(|p| p.split_once("**")) {
        Some((heading, text)) => (format!("{heading}: "), text),
        None => (String::new(), paragraph),
    }
}

/// What stands between backquotes, commands of the shell left out.
fn code(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2).filter(|c| !c.starts_with("em ") && !c.starts_with('-'))
}

fn parts(code: &str) -> impl Iterator<Item = &str> {
    code.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).filter(|p| !p.is_empty())
}

/// A text without what is in brackets.
fn bare(text: &str) -> String {
    let mut deep = 0;
    text.chars()
        .filter(|c| {
            deep += (*c == '(') as i32;
            let out = deep == 0;
            deep -= (*c == ')') as i32;
            out
        })
        .collect()
}

/// Cuts a text at every one of `marks` that stands before a space or at the
/// end, but not within code or brackets. Line breaks become spaces.
fn cut<'a>(text: &'a str, marks: &str) -> Vec<&'a str> {
    let (mut quoted, mut deep, mut from) = (false, 0, 0);
    let mut all = vec![];
    for (i, c) in text.char_indices() {
        match c {
            '`' => quoted = !quoted,
            _ if quoted => {}
            '(' => deep += 1,
            ')' => deep -= 1,
            _ if deep == 0 && marks.contains(c) && text[i + c.len_utf8()..].chars().next().is_none_or(char::is_whitespace) => {
                all.push(&text[from..i]);
                from = i + c.len_utf8();
            }
            _ => {}
        }
    }
    all.push(&text[from..]);
    all.into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first page names all others, and stays short: whoever writes a film reads all of it.
    #[test]
    fn the_first_page_leads_to_the_others() {
        let first = page("").unwrap();
        for topic in CARD.split(TOPIC).skip(1).map(|p| p.lines().next().unwrap()) {
            assert!(first.contains(&format!("`{topic}`")) || first.contains(&format!("card {topic}`")), "{topic}");
            assert!(page(topic).unwrap().starts_with(topic));
        }
        assert!(first.len() < 4300, "{} letters", first.len());
        assert!(page("cooking").unwrap_err().contains("physics"));
    }

    #[test]
    fn a_word_is_told_by_the_sentences_that_show_it() {
        let card = "# One\n\n```\ndrop 1\n```\n**Life** `drop 12 berry` falls\ninto place, `pour honey`, `pour milk`.\n**Many** `row 5`, `ring 8`, before\na thing (`cup`, a block); moves `push pull`, each with an amount (`push 2`).\n\n## more\n\n**Drops** `drop berry on bowl` lets it fall, `after 1s`. See `spin .5` or `em look drop`.\n";
        let of = |word: &str| said(card, word).into_iter().map(|(p, s)| format!("{p}|{s}")).collect::<Vec<_>>();
        assert_eq!(of("drop"), ["|Life: `drop 12 berry` falls\ninto place", "more|Drops: `drop berry on bowl` lets it fall"]);
        assert_eq!(of("pour"), ["|Life: `pour honey`, `pour milk`"]);
        assert_eq!(of("ring"), ["|Many: `ring 8`, before\na thing (`cup`, a block)"]);
        assert_eq!(of("pull"), ["|Many: moves `push pull`, each with an amount (`push 2`)"]);
        assert!(of("honeydew").is_empty() && of("look").is_empty());
    }

    #[test]
    fn the_card_names_every_kind_of_file() {
        let told = CARD.split_once("**Files**").unwrap().1.split("\n\n").next().unwrap();
        let named: Vec<&str> = told.split(|c: char| " `\n".contains(c)).filter_map(|w| w.strip_prefix('.')).collect();
        let all: Vec<&str> = em_files::FORMATS.iter().map(|f| f.ending).chain(em_files::DRAWINGS.iter().map(|d| d.ending)).chain([em_files::TRUE_FACES]).collect();
        assert!(all.iter().all(|e| named.contains(e)) && named.len() == all.len(), "{all:?} and not {named:?}");
    }

    #[test]
    fn the_card_shows_the_words_of_the_language() {
        for word in ["drop", "lathe", "rack", "push", "haze", "rough", "ease"] {
            assert!(!about(word).is_empty() && words().any(|w| w == word), "{word}");
        }
    }
}
