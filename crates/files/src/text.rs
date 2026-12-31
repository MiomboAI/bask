//! Numbers and names as text.

use std::collections::HashSet;

/// How many of the last of so many digits behind the point a number is.
pub fn whole(v: f64, digits: usize) -> i64 {
    const TENS: [f64; 10] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];
    (v * TENS[digits] + 0.5f64.copysign(v)) as i64
}

/// Append a number with at most so many digits behind the point, and no zero
/// at the end of them.
pub fn number(out: &mut Vec<u8>, v: f64, digits: usize) {
    let whole = whole(v, digits);
    let mut n = whole.unsigned_abs();
    let mut text = [0u8; 32];
    let mut at = text.len();
    let mut any = false;
    for _ in 0..digits {
        any |= n % 10 > 0;
        if any {
            at -= 1;
            text[at] = b'0' + (n % 10) as u8;
        }
        n /= 10;
    }
    if any {
        at -= 1;
        text[at] = b'.';
    }
    loop {
        at -= 1;
        text[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if whole < 0 {
        at -= 1;
        text[at] = b'-';
    }
    out.extend_from_slice(&text[at..]);
}

/// Append several of them, with a space before each but the first.
pub fn numbers<const N: usize>(out: &mut Vec<u8>, all: [f64; N], digits: usize) {
    for (k, v) in all.into_iter().enumerate() {
        if k > 0 {
            out.push(b' ');
        }
        number(out, v, digits);
    }
}

/// A name in quotes, as JSON has it.
pub fn quoted(name: &str) -> String {
    let mut out = String::from("\"");
    for c in name.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if (c as u32) < 32 => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A name as it may stand between quotes in XML.
pub fn escaped(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 32 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Names as single words of plain letters that no two have in common: the second
/// `a cup` is `a_cup_2`.
#[derive(Default)]
pub struct Words(HashSet<String>);

impl Words {
    pub fn word(&mut self, name: &str) -> String {
        let mut word: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        if !word.starts_with(|c: char| c.is_ascii_alphabetic()) {
            word.insert(0, '_');
        }
        let own = (1..).map(|k| if k == 1 { word.clone() } else { format!("{word}_{k}") }).find(|w| !self.0.contains(w)).expect("numbers do not end");
        self.0.insert(own.clone());
        own
    }
}

/// Bytes as letters, four for every three.
pub fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = three.iter().chain([&0; 2]).take(3).fold(0u32, |n, b| n << 8 | *b as u32);
        out.extend((0..4).map(|k| if k <= three.len() { LETTERS[(all >> (18 - 6 * k)) as usize & 63] as char } else { '=' }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_as_short_as_they_can_be() {
        for (v, digits, text) in [(1.5, 4, "1.5"), (-0.00001, 4, "0"), (-0.25, 1, "-0.3"), (12.0, 4, "12"), (0.05, 4, "0.05"), (-1234.56789, 4, "-1234.5679"), (99.99999, 4, "100"), (1e9, 7, "1000000000"), (0.0, 0, "0")] {
            let mut out = vec![];
            number(&mut out, v, digits);
            assert_eq!(String::from_utf8(out).unwrap(), text);
        }
    }

    #[test]
    fn names_and_bytes_are_written_as_their_readers_have_them() {
        assert_eq!(quoted("6\" \\ pipe\n"), "\"6\\\" \\\\ pipe \"");
        assert_eq!(escaped("nut & \"bolt\" <2>"), "nut &amp; &quot;bolt&quot; &lt;2&gt;");
        let mut words = Words::default();
        assert_eq!(["row of nut", "nut 2", "nut_2", "2 cups", ""].map(|n| words.word(n)), ["row_of_nut", "nut_2", "nut_2_2", "_2_cups", "_"]);
        // The examples of the description, RFC 4648.
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|s| base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
    }
}
