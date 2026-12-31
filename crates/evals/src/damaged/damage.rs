//! Faults in films: slips of the hand, what a text loses on its way, and numbers
//! that nobody would write.

use em_base::hash::{combine, Rng};

/// Numbers on which arithmetic and simulations stumble.
const ODD: [&str; 16] = ["0", "-1", "-0", "1e9", "1e-9", "1e30", "1e39", "99999999", ".0001", "4/0", "0/0", "5%", "3..1", "1,2,3", "(2^40)", "7m"];
const SIGNS: [&str; 18] = ["(", ")", "[", ",", ".", "|", "+", "-", "*", "/", " ", "=", "\"", "\n", ":", "%", "#", "\t"];
/// Parts of a text that are lost or doubled in one piece.
const RUN: usize = 9;

/// One of the `films` with faults in it, and which one it is. The same numbers
/// always make the same.
pub fn damaged(films: &[String], seed: u32, k: u32) -> (usize, String) {
    let mut rng = Rng::new(combine(seed, k));
    let mut below = |n: usize| (rng.u32() as usize) % n.max(1);
    let which = below(films.len());
    let mut text = parts(&films[which]);
    let other = parts(&films[below(films.len())]);
    let is_word = |p: &&str| p.starts_with(char::is_alphabetic);
    let is_number = |p: &&str| p.contains(|c: char| c.is_ascii_digit());
    for _ in 0..[1, 3, 12][below(3)] {
        let i = below(text.len());
        let run = i..(i + 1 + below(RUN)).min(text.len());
        // The line it is in, with its end.
        let begin = text[..i].iter().rposition(|p| *p == "\n").map_or(0, |j| j + 1);
        let end = text[i..].iter().position(|p| *p == "\n").map_or(text.len(), |j| i + j + 1);
        let next = |is: &dyn Fn(&&str) -> bool| (i..text.len()).find(|j| is(&text[*j]));
        match below(12) {
            0 => text.truncate(text.len() - text.len().min(run.len() * RUN)),
            1 => drop(text.drain(run)),
            2 => drop(text.splice(i..i, text[run].to_vec())),
            3 => drop(text.drain(begin..end)),
            4 => {
                let line = text[begin..end].to_vec();
                let to = below(text.len());
                drop(text.splice(to..to, line));
            }
            5 if !text.is_empty() => {
                let to = below(text.len());
                text.swap(i, to);
            }
            6 if !text.is_empty() => text[i] = SIGNS[below(SIGNS.len())],
            7..=9 => {
                if let Some(j) = next(&is_number) {
                    let theirs = other.iter().copied().filter(is_number).nth(below(20));
                    text[j] = theirs.filter(|_| below(3) == 0).unwrap_or(ODD[below(ODD.len())]);
                }
            }
            _ => {
                let theirs = other.iter().copied().filter(is_word).nth(below(60));
                if let (Some(j), Some(word)) = (next(&is_word), theirs) {
                    text[j] = word;
                }
            }
        }
    }
    (which, text.concat())
}

/// A text as numbers, words and single signs.
fn parts(text: &str) -> Vec<&str> {
    let kind = |c: char| match c {
        '0'..='9' | '.' => 1,
        c if c.is_alphabetic() || c == '_' => 2,
        _ => 0,
    };
    let (mut out, mut from, mut last) = (vec![], 0, 0);
    for (i, c) in text.char_indices() {
        if i > from && (kind(c) == 0 || kind(c) != last) {
            out.push(&text[from..i]);
            from = i;
        }
        last = kind(c);
    }
    out.push(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_is_damaged_a_little_and_always_alike() {
        let films = ["table oak\n  mug at 3,.5\nshot 4s 85mm\n".to_string(), "ball 12\nsun 17:30\n".to_string()];
        assert_eq!(parts(&films[0]).concat(), films[0]);
        assert_eq!(parts("mug at 3,.5"), ["mug", " ", "at", " ", "3", ",", ".5"]);
        let all: Vec<_> = (0..500).map(|k| damaged(&films, 7, k)).collect();
        assert_eq!(all, (0..500).map(|k| damaged(&films, 7, k)).collect::<Vec<_>>());
        let changed = all.iter().filter(|(which, text)| *text != films[*which]).count();
        let alike = all.iter().filter(|(which, text)| text.contains(&films[*which][..5])).count();
        assert!(changed > 450 && alike > 200, "{changed} changed, {alike} known by their first word");
        assert!(damaged(&["".into()], 1, 1).1.len() < 100);
    }
}
