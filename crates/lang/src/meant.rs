//! What somebody meant by a word that nothing goes by. Whoever comes upon one asks here, so that
//! it is answered alike everywhere.
//!
//! A word is offered in place of another only if the hand may have slipped. A word that is spelt
//! right and that nobody knows here is not made better by the one that looks most like it: whoever
//! writes `night` does not mean `knight`, and would go looking for the mistake in the wrong place.

use crate::instead;
use crate::place::RELATIONS;
use crate::whereabouts::{self, is_ours};

/// So many words are read at a glance.
const FEW: usize = 28;

/// The rows of a keyboard. Each begins half a key further to the right than the one above.
const KEYS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// The word among these that was meant by one that is spelt wrong.
pub fn nearest<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    likely(word, among).first().copied()
}

/// All that are equally likely to have been meant; none if it is one of these words itself: then
/// something else is wrong with it.
pub(crate) fn likely<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    // A name that begins with a sign is of use only within the library or the program.
    let words = among.filter(|c| c.starts_with(char::is_alphabetic));
    let mut near: Vec<(usize, &str)> = words.filter_map(|c| Some((closeness(word, c)?, c))).collect();
    near.sort();
    near.dedup();
    let least = near.first().map(|n| n.0);
    near.into_iter().filter(|n| Some(n.0) == least).map(|n| n.1).take_while(|n| *n != word).collect()
}

/// The same where a mistake would be worse than no answer: only what the hand or the ear does by
/// itself counts, two letters that changed places, one that is doubled or one vowel for another.
/// Any other slip may just as well lead to a word of its own, as from brush to bush, unless the
/// word is long.
pub(crate) fn sure<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let sorted = |w: &str| {
        let mut all: Vec<char> = w.chars().collect();
        all.sort();
        all
    };
    let single = |w: &str| {
        let mut all: Vec<char> = w.chars().collect();
        all.dedup();
        all
    };
    let bare = |w: &str| w.replace(['a', 'e', 'i', 'o', 'u', 'y'], "a");
    let n = word.len();
    // A number belongs to what was meant: `around0` is not `around`.
    let digits = |w: &str| w.chars().filter(char::is_ascii_digit).collect::<String>();
    let by_itself = |c: &str| sorted(c) == sorted(word) || single(c) == single(word) || n > 5 && bare(c) == bare(word);
    likely(word, among).into_iter().filter(|c| digits(c) == digits(word)).filter(|c| by_itself(c) || n > 9 || n > 6 && closeness(word, c) == Some(1)).collect()
}

/// The same in words, to go behind what is wrong; nothing if there is none, or if the word is
/// one of the language that stands in the wrong place.
pub fn hint<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> String {
    nearest(word, among).filter(|_| !is_ours(word)).map_or(String::new(), |n| format!(" (did you mean {n}?)"))
}

/// The answer to a name of which there is nothing `among` those of its `kind`.
pub(crate) fn no_such<'a>(kind: &str, word: &str, among: impl Iterator<Item = &'a str>) -> String {
    let other = if kind == "object" { instead::say(instead::LINES, word) } else { None };
    let answer = format!("unknown {kind} '{word}'{}", other.unwrap_or_else(|| hint(word, among)));
    // `mug at night`
    match whereabouts::told(word).filter(|_| kind == "name" && answer.ends_with('\'')) {
        Some(lines) => format!("{answer}; it belongs elsewhere: {lines}"),
        None => answer,
    }
}

/// The answer to a line that begins with a word with which none can.
pub(crate) fn no_thing<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = among.collect();
    let one = word.strip_suffix('s').filter(|one| all.contains(one) && instead::say(instead::LINES, word).is_none());
    if let Some(one) = one {
        return format!("unknown object '{word}': several of a thing are, say: row 3 {one}, or scatter 9 {one}");
    }
    let answer = no_such("object", word, all.into_iter());
    if !answer.ends_with('\'') {
        return answer;
    }
    if let Some(other) = instead::say(instead::QUALITIES, word) {
        return answer + &other;
    }
    match whereabouts::told(word) {
        Some(lines) => format!("{word} does not begin a line, it stands behind another word: {lines}"),
        None => format!("{answer}; em words lists all there are, and def {word} makes one of your own"),
    }
}

/// The answer to a word that `head` does not know: the one it was meant to
/// be, or where it belongs, or else the words that are its `own`. It takes those of `more` too,
/// but they are too many to tell.
pub(crate) fn unknown<'a, 'b>(head: &str, word: &str, own: impl IntoIterator<Item = &'a str>, more: impl Iterator<Item = &'b str>) -> String {
    let own: Vec<&str> = own.into_iter().collect();
    let answer = format!("{head} does not know '{word}'");
    let others = match head {
        "camera" => instead::SHOTS,
        "light" => instead::LIGHTS,
        _ if whereabouts::is_statement(head) => instead::REST,
        _ => instead::QUALITIES,
    };
    // `mug x3`
    let times = word.strip_prefix('x').is_some_and(|n| n.parse::<usize>().is_ok());
    let meant = instead::say(others, if times { "times" } else { word }).unwrap_or_else(|| hint(word, own.iter().copied().chain(more.map(|w| w as &str))));
    if !meant.is_empty() {
        return answer + &meant;
    }
    // `sun low in the west`: where a thing stands is no help for a sun.
    let other = whereabouts::told(word).filter(|_| !(RELATIONS.contains(&word) && whereabouts::is_statement(head)));
    match other {
        Some(lines) => format!("{answer}; it belongs elsewhere: {lines}"),
        None if (1..=FEW).contains(&own.len()) => format!("{answer}; it takes {}", own.join(" ")),
        None => answer,
    }
}

/// How often the hand must have slipped to make `word` of what may have been
/// meant; none if it is another word. One slip in a short word is all that
/// anybody makes, and up to two letters say nothing.
pub(crate) fn closeness(word: &str, meant: &str) -> Option<usize> {
    let [word, meant] = [word, meant].map(|w| w.to_lowercase().chars().collect::<Vec<char>>());
    Some(slips(&word, &meant)).filter(|n| *n <= (word.len() + 1) / 4)
}

/// The fewest slips that lead from one word to the other: a letter left out,
/// one too many, two that changed places, or one for another that is `alike`.
/// Any other letter counts as two, and so does a wrong one at the beginning,
/// where people look.
fn slips(a: &[char], b: &[char]) -> usize {
    let w = b.len() + 1;
    let begun = |n: usize| n + (n > 0) as usize;
    let mut d = vec![0; (a.len() + 1) * w];
    (0..w).for_each(|j| d[j] = begun(j));
    for i in 1..=a.len() {
        d[i * w] = begun(i);
        for j in 1..w {
            let other = match (a[i - 1], b[j - 1]) {
                (x, y) if x == y => 0,
                (x, y) if (i, j) != (1, 1) && alike(x, y) => 1,
                _ => 2,
            };
            let mut m = (d[(i - 1) * w + j - 1] + other).min(d[(i - 1) * w + j] + 1).min(d[i * w + j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                m = m.min(d[(i - 2) * w + j - 2] + 1);
            }
            d[i * w + j] = m;
        }
    }
    d[d.len() - 1]
}

/// Is one of these letters easily written for the other: a vowel for a vowel, `k` for `c`, or a
/// key for the one beside it?
fn alike(a: char, b: char) -> bool {
    // In halves of a key.
    let key = |c: char| KEYS.iter().enumerate().find_map(|(row, keys)| Some((row, 2 * keys.find(c)? + row)));
    let beside = matches!((key(a), key(b)), (Some((r, x)), Some((q, y))) if r.abs_diff(q) <= 1 && x.abs_diff(y) <= 2);
    let both = |all: &str| all.contains(a) && all.contains(b);
    beside || both("aeiouy") || both("ck")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slips_of_the_hand_lead_to_the_word() {
        let words = ["stoneware", "porcelain", "glass", "blue", "look", "mahogany", "apple", "disc", "breakfast", "ball"];
        let slips = [
            ("stonewear", "stoneware"),
            ("galss", "glass"),
            ("bleu", "blue"),
            ("lok", "look"),
            ("mahagony", "mahogany"),
            ("apples", "apple"),
            ("disk", "disc"),
            ("brekfsat", "breakfast"),
            ("gkass", "glass"),
            ("BALL", "ball"),
        ];
        for (word, meant) in slips {
            assert_eq!(nearest(word, words.into_iter()), Some(meant), "{word}");
        }
    }

    #[test]
    fn another_word_is_not_made_into_one_that_looks_like_it() {
        let words = ["coin", "bead", "knight", "dew", "cog", "len", "pot", "if", "right", "carton", "basket", "kettle", "_title", "\u{1}ground"];
        for word in ["rain", "beach", "night", "desk", "dog", "left", "shot", "f", "light", "caption", "blanket", "settled", "title", "ground", ""] {
            assert_eq!(nearest(word, words.into_iter()), None, "{word}");
        }
        assert_eq!(nearest("coin", words.into_iter()), None, "it is one of them");
    }
}
