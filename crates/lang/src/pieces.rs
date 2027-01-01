//! A line as it stands there, in whatever language it is written: words, numbers, texts and signs.
//! The lexer refuses what the language does not have. What is to be put right has to be read all
//! the same.

use crate::ast::{Expr, Unit};
use crate::lexer::{lex, Tok};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    pub text: String,
    /// Whether a space stands before it.
    pub spaced: bool,
}

/// What may stand around a text.
const QUOTES: [(char, char); 4] = [('"', '"'), ('\'', '\''), ('“', '”'), ('‘', '’')];

impl Piece {
    pub fn new(text: impl Into<String>) -> Piece {
        Piece { text: text.into(), spaced: true }
    }
    pub fn is(&self, text: &str) -> bool {
        self.text.eq_ignore_ascii_case(text)
    }
    pub fn is_word(&self) -> bool {
        self.text.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$')
    }
    pub fn is_text(&self) -> bool {
        self.text.starts_with('"')
    }
    /// The number that it is, with its unit, if the language knows that.
    pub fn number(&self) -> Option<(f32, Unit)> {
        let line = lex(&self.text, 0, 1).ok()?.pop()?;
        match &line.toks[..] {
            [one] => if let Tok::Num(v, unit) = one.tok { Some((v, unit)) } else { None },
            [sign, one] if sign.tok == Tok::Op("-") => if let Tok::Num(v, unit) = one.tok { Some((-v, unit)) } else { None },
            _ => None,
        }
    }
    /// The same number as one writes it `k` times as large.
    pub fn times(&self, k: f32) -> Option<Piece> {
        let (v, unit) = self.number()?;
        Some(Piece { text: Expr::Num(v * k, unit).to_string(), ..*self })
    }
    /// All numbers in it as they are written, whatever their unit: `4x3cm` has two.
    pub fn numbers(&self) -> Vec<f32> {
        let stop = self.text.strip_prefix(['f', 'F']).filter(|s| s.starts_with(|c: char| c.is_ascii_digit()));
        if stop.is_none() && (self.is_word() || self.text.starts_with(['"', '#'])) {
            return vec![];
        }
        self.text.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(|n| n.parse().ok()).collect()
    }
}

/// The pieces of a line, and the remark at its end, whichever way that is marked.
pub(crate) fn pieces(line: &str) -> (Vec<Piece>, Option<String>) {
    let c: Vec<char> = line.chars().collect();
    let mut all: Vec<Piece> = vec![];
    let (mut i, mut spaced) = (0, true);
    while i < c.len() {
        if c[i].is_whitespace() {
            (i, spaced) = (i + 1, true);
            continue;
        }
        let last = all.last().filter(|_| !spaced).map(|p| p.text.as_str());
        if let Some(from) = remark(&c, i, spaced || all.is_empty()) {
            let text: String = c[from..].iter().collect();
            return (all, Some(text.trim().trim_end_matches("*/").trim_end().into()));
        }
        // A sign belongs to a number that begins there.
        let opens = last.is_none_or(|l| matches!(l, "(" | "[" | "{" | "," | "=" | ":"));
        let signed = (c[i] == '-' && opens) as usize;
        let sign = if c[i..].starts_with(&['.', '.']) { 2 } else { 1 };
        let end = number(&c, i + signed).or_else(|| word(&c, i)).unwrap_or(i + sign);
        let quote = QUOTES.iter().find(|q| q.0 == c[i] && (c[i] != '\'' || opens));
        let text = quote.and_then(|q| Some((i + 1, i + 1 + c[i + 1..].iter().position(|k| *k == q.1)?)));
        let (text, end) = match text {
            Some((a, b)) => (format!("\"{}\"", c[a..b].iter().collect::<String>()), b + 1),
            None => (c[i..end].iter().collect(), end),
        };
        all.push(Piece { text, spaced });
        (i, spaced) = (end, false);
    }
    (all, None)
}

/// Where the text of a remark begins that is marked at `i`. A `#` close before a word marks one only
/// at the beginning of a line, and only if its letters mix no colour.
fn remark(c: &[char], i: usize, alone: bool) -> Option<usize> {
    let next = |k: usize| c.get(i + k).copied().unwrap_or(' ');
    let gap = next(1).is_whitespace();
    match (c[i], next(1)) {
        ('/', '/' | '*') => Some(i + 2),
        ('-', '-') if alone && next(2).is_whitespace() => Some(i + 2),
        ('#', _) if alone && (gap || next(1) == '#') => Some(i + 1),
        ('#', _) if c[..i].iter().all(|c| c.is_whitespace()) && c[i + 1..].iter().take_while(|c| c.is_alphanumeric()).any(|c| !c.is_ascii_hexdigit()) => Some(i + 1),
        _ => None,
    }
}

/// Where the number ends that begins at `i`, with what is written close behind it.
fn number(c: &[char], i: usize) -> Option<usize> {
    let digit = |k: usize| c.get(k).is_some_and(|d| d.is_ascii_digit());
    let point = |k: usize| c.get(k) == Some(&'.') && digit(k + 1);
    if !digit(i) && !point(i) {
        return None;
    }
    let mut k = i;
    while digit(k) || point(k) || matches!(c.get(k), Some('x' | 'X' | ':')) && (digit(k + 1) || point(k + 1)) {
        k += 1;
    }
    if matches!(c.get(k), Some('%' | '°' | '"' | '″')) {
        return Some(k + 1);
    }
    while c.get(k).is_some_and(|l| l.is_alphanumeric()) {
        k += 1;
    }
    Some(k)
}

/// Where the word ends that begins at `i`, or the colour. `close-up` is one word, `f2.8` as well.
fn word(c: &[char], i: usize) -> Option<usize> {
    let letter = |k: usize| c.get(k).is_some_and(|l| l.is_alphanumeric() || *l == '_');
    let stop = matches!(c[i], 'f' | 'F') && c.get(i + 1).is_some_and(|d| d.is_ascii_digit());
    if !(c[i].is_alphabetic() || c[i] == '_' || c[i] == '$' && letter(i + 1) || c[i] == '#' && letter(i + 1)) {
        return None;
    }
    let mut k = i + 1;
    let joins = |k: usize| match c.get(k) {
        Some('.') => stop && c.get(k + 1).is_some_and(|d| d.is_ascii_digit()),
        Some('-' | '\'' | '’') => c[k - 1].is_alphabetic() && c.get(k + 1).is_some_and(|l| l.is_alphabetic()),
        _ => false,
    };
    while letter(k) || joins(k) {
        k += 1;
    }
    Some(k)
}

/// The line that is made of these pieces.
pub(crate) fn line(pieces: &[Piece]) -> String {
    let mut all = String::new();
    for p in pieces {
        if p.spaced && !all.is_empty() {
            all.push(' ');
        }
        all.push_str(&p.text);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_any_language_comes_apart_and_together() {
        let apart = |line: &str| pieces(line).0.into_iter().map(|p| p.text).collect::<Vec<_>>();
        assert_eq!(apart("mug blue at -3,h*2 turn 30deg"), ["mug", "blue", "at", "-3", ",", "h", "*", "2", "turn", "30deg"]);
        assert_eq!(apart("translate([1,-2,3]) cube(4);"), ["translate", "(", "[", "1", ",", "-2", ",", "3", "]", ")", "cube", "(", "4", ")", ";"]);
        assert_eq!(apart("title 'IT IS' f/2.8 f2.8 close-up 4x3m .5 #a33 10\" it's"), ["title", "\"IT IS\"", "f", "/", "2.8", "f2.8", "close-up", "4x3m", ".5", "#a33", "10\"", "it's"]);
        for line in ["mug blue at -3,h*2 turn 30deg", "x = (a + b)*2-c", "tube cos(u*50),u*9 radius .2"] {
            assert_eq!(super::line(&pieces(line).0), line);
        }
    }

    #[test]
    fn remarks_are_known_by_any_mark() {
        let remark = |line: &str| pieces(line).1;
        for line in ["mug // so", "mug # so", "#so", "## so", "mug /* so */", "-- so"] {
            assert_eq!(remark(line).as_deref().map(|r| r.trim_start_matches(['#', ' '])), Some("so"), "{line}");
        }
        for line in ["mug #fff", "mug #a33", "a--b", "ball 3 #ffffffff"] {
            assert_eq!(remark(line), None, "{line}");
        }
    }
}
