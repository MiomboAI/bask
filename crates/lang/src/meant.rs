//! What somebody meant by a word that nothing goes by. Whoever comes upon one asks here, so that
//! it is answered alike everywhere.
//!
//! A word is offered in place of another only if the hand may have slipped. A word that is spelt
//! right and that nobody knows here is not made better by the one that looks most like it: whoever
//! writes `night` does not mean `knight`, and would go looking for the mistake in the wrong place.

/// What other programs call the plain bodies, and how one is made of several. Lines further down
/// may go by these names, so they are told and not replaced.
const ELSEWHERE: &[(&str, &str)] = &[("sphere", "ball"), ("cube", "box"), ("cuboid", "box"), ("cylinder", "cyl"), ("circle", "disc"), ("plane", "sheet"), ("pipe", "tube"), ("union", "join"), ("difference", "cut"), ("subtract", "cut")];

/// So many words are read at a glance.
const FEW: usize = 28;

/// The rows of a keyboard. Each begins half a key further to the right than the one above.
const KEYS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// The word among these that was meant by one that is spelt wrong.
pub fn nearest<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    // A name that begins with a sign is of use only within the library or the program.
    let words = among.filter(|c| c.starts_with(char::is_alphabetic));
    let best = words.filter_map(|c| Some((closeness(word, c)?, c))).min().map(|(_, c)| c);
    // If it is one of them, something else is wrong with it.
    best.filter(|c| *c != word)
}

/// The same in words, to go behind what is wrong; nothing if there is none.
pub fn hint<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> String {
    nearest(word, among).map_or(String::new(), |n| format!(" (did you mean {n}?)"))
}

/// The answer to a name of which there is nothing `among` those of its `kind`.
pub(crate) fn no_such<'a>(kind: &str, word: &str, among: impl Iterator<Item = &'a str>) -> String {
    format!("unknown {kind} '{word}'{}", hint(word, among))
}

/// The answer to a line that begins with a thing there is not.
pub(crate) fn no_thing<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> String {
    let elsewhere = ELSEWHERE.iter().find(|p| p.0 == word).map(|p| p.1);
    match elsewhere.or_else(|| nearest(word, among)) {
        Some(n) => format!("unknown object '{word}' (did you mean {n}?)"),
        None => format!("unknown object '{word}'; make it with: def {word}"),
    }
}

/// The answer to a word that `head` does not know: the one it was meant to
/// be, or else the words that are its `own`. It takes those of `more` too,
/// but they are too many to tell.
pub(crate) fn unknown<'a>(head: &str, word: &str, own: impl IntoIterator<Item = &'a str>, more: impl Iterator<Item = &'a str>) -> String {
    let own: Vec<&str> = own.into_iter().collect();
    match nearest(word, own.iter().copied().chain(more)) {
        Some(n) => format!("{head} does not know '{word}' (did you mean {n}?)"),
        None if (1..=FEW).contains(&own.len()) => format!("{head} does not know '{word}'; it takes {}", own.join(" ")),
        None => format!("{head} does not know '{word}'"),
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
