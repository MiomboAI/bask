//! Cutting a text into the pieces that are encoded each by itself. This is
//! cl100k_base's pattern written out; of its parts the first that fits counts:
//!
//! ```text
//! (?i:'s|'t|'re|'ve|'m|'ll|'d)
//! [^\r\n\p{L}\p{N}]?\p{L}+
//! \p{N}{1,3}
//!  ?[^\s\p{L}\p{N}]+[\r\n]*
//! \s*[\r\n]+
//! \s+(?!\S)
//! \s+
//! ```

const CONTRACTED: [&str; 7] = ["'s", "'t", "'re", "'ve", "'m", "'ll", "'d"];

/// The pieces of a text, one after the other.
pub fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let (piece, after) = rest.split_at(first(rest)?);
        rest = after;
        Some(piece)
    })
}

fn digit(c: char) -> bool {
    c.is_numeric()
}
fn letter(c: char) -> bool {
    c.is_alphabetic() && !digit(c)
}
fn line_end(c: char) -> bool {
    matches!(c, '\r' | '\n')
}
fn sign(c: char) -> bool {
    !(c.is_whitespace() || letter(c) || digit(c))
}

/// How many bytes at the start of `s` are such characters.
fn run(s: &str, such: impl Fn(char) -> bool) -> usize {
    s.find(|c| !such(c)).unwrap_or(s.len())
}

/// Length of the first piece in bytes; none if nothing is left.
fn first(s: &str) -> Option<usize> {
    let c = s.chars().next()?;
    let begins = |w: &str| s.get(..w.len()).is_some_and(|x| x.eq_ignore_ascii_case(w));
    if let Some(w) = CONTRACTED.iter().find(|w| begins(w)) {
        return Some(w.len());
    }
    if digit(c) {
        return Some(s.char_indices().skip(3).map(|(i, _)| i).next().unwrap_or(s.len()).min(run(s, digit)));
    }
    // One other character goes along with the word behind it.
    let before = if letter(c) || line_end(c) { 0 } else { c.len_utf8() };
    let word = run(&s[before..], letter);
    if word > 0 {
        return Some(before + word);
    }
    // Signs take a space before them along, and the ends of lines after them.
    let space = (c == ' ') as usize;
    let signs = run(&s[space..], sign);
    if signs > 0 {
        let end = space + signs;
        return Some(end + run(&s[end..], line_end));
    }
    // Blanks go up to the last end of a line among them. Else the last of
    // them is left for what comes next.
    let blank = run(s, char::is_whitespace);
    let last = s[..blank].chars().next_back().map_or(0, char::len_utf8);
    Some(match s[..blank].rfind(line_end) {
        Some(i) => i + 1,
        None if blank < s.len() && blank > last => blank - last,
        None => blank,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_is_cut_as_the_pattern_says() {
        for (text, cut) in [
            ("shot 4s 85mm f2.8 on it", "shot| |4|s| |85|mm| f|2|.|8| on| it"),
            ("  drop 1200 berry\n\n\n  end", " | drop| |120|0| berry|\n\n\n| | end"),
            ("color #6e2318\r\n", "color| #|6|e|231|8|\r\n"),
            ("at .3,.6,0 // it's\n", "at| .|3|,.|6|,|0| //| it|'s|\n"),
            ("a);\n\n b", "a|);\n\n| b"),
            ("x \n y\t\tz   ", "x| \n| y|\t|\tz|   "),
            ("DON'T 'RE'x", "DON|'T| '|RE|'x"),
            ("caf\u{e9} 2\u{b7}3 \u{201c}\u{fc}ber\u{201d}", "caf\u{e9}| |2|\u{b7}|3| \u{201c}|\u{fc}ber|\u{201d}"),
            ("", ""),
        ] {
            let got: Vec<&str> = pieces(text).collect();
            assert_eq!(got.join("|"), cut, "{text:?}");
        }
    }
}
