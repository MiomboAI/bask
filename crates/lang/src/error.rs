//! Diagnostics. One line each, so fixing a mistake costs few tokens.

use crate::ast::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub span: Span,
    pub msg: String,
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn err<T>(span: Span, msg: impl Into<String>) -> Result<T> {
    Err(Error { span, msg: msg.into() })
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = if self.span.file == 0 { "" } else { "std " };
        write!(f, "{file}{}:{} {}", self.span.line, self.span.col, self.msg)
    }
}

/// Closest candidate to a misspelt word, if any is close enough to suggest.
pub fn nearest<'a>(word: &str, among: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    among.filter_map(|c| Some((closeness(word, c)?, c))).min().map(|(_, c)| c)
}

/// How many letters make the difference between a word and what may have been
/// meant; none if it is another word.
pub(crate) fn closeness(word: &str, meant: &str) -> Option<usize> {
    Some(distance(word, meant)).filter(|d| *d <= 1 + word.len() / 4)
}

/// So many words are read at a glance.
const FEW: usize = 28;

/// The answer to a word that `head` does not know: the one it was meant to
/// be, or else the words that are its `own`. It takes those of `more` too,
/// but they are too many to tell.
pub fn unknown<'a>(head: &str, word: &str, own: impl IntoIterator<Item = &'a str>, more: impl Iterator<Item = &'a str>) -> String {
    let own: Vec<&str> = own.into_iter().collect();
    match nearest(word, own.iter().copied().chain(more)) {
        Some(n) => format!("{head} does not know '{word}' (did you mean {n}?)"),
        None if (1..=FEW).contains(&own.len()) => format!("{head} does not know '{word}'; it takes {}", own.join(" ")),
        None => format!("{head} does not know '{word}'"),
    }
}

/// Edit distance counting a swap of neighbours as one step.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let w = b.len() + 1;
    let mut d = vec![0; (a.len() + 1) * w];
    (0..w).for_each(|j| d[j] = j);
    for i in 1..=a.len() {
        d[i * w] = i;
        for j in 1..w {
            let sub = d[(i - 1) * w + j - 1] + (a[i - 1] != b[j - 1]) as usize;
            let mut m = sub.min(d[(i - 1) * w + j] + 1).min(d[i * w + j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                m = m.min(d[(i - 2) * w + j - 2] + 1);
            }
            d[i * w + j] = m;
        }
    }
    d[d.len() - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_only_close_words() {
        let words = ["stoneware", "porcelain", "glass"];
        assert_eq!(nearest("stonewear", words.into_iter()), Some("stoneware"));
        assert_eq!(nearest("galss", words.into_iter()), Some("glass"));
        assert_eq!(nearest("velvet", words.into_iter()), None);
    }
}
