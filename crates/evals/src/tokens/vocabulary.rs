//! Byte pair encoding: the bytes of a piece are joined two by two, always the
//! pair first that stands highest in the vocabulary.

use super::pieces::pieces;
use std::collections::HashMap;

/// Every token with its rank; the lower, the earlier it is made.
pub struct Vocabulary(HashMap<Vec<u8>, u32>);

impl Vocabulary {
    /// A `.tiktoken` file: on every line a token in base64 and its rank.
    pub fn read(text: &str) -> Result<Vocabulary, String> {
        let entry = |(i, line): (usize, &str)| {
            let (token, rank) = line.trim_end().split_once(' ').unwrap_or_default();
            let read = bytes(token).zip(rank.parse().ok());
            read.ok_or_else(|| format!("line {}: not a token in base64 and its rank", i + 1))
        };
        let all: HashMap<_, _> = text.lines().enumerate().map(entry).collect::<Result<_, _>>()?;
        if all.is_empty() { Err("there is nothing in it".into()) } else { Ok(Vocabulary(all)) }
    }

    /// How many tokens a text is.
    pub fn count(&self, text: &str) -> usize {
        pieces(text).map(|p| self.tokens(p.as_bytes())).sum()
    }

    fn tokens(&self, piece: &[u8]) -> usize {
        if self.0.contains_key(piece) {
            return 1;
        }
        // Where one part ends and the next begins.
        let mut cuts: Vec<usize> = (0..=piece.len()).collect();
        loop {
            let joined = cuts.windows(3).enumerate().filter_map(|(i, w)| Some((self.0.get(&piece[w[0]..w[2]])?, i + 1)));
            match joined.min() {
                Some((_, cut)) => cuts.remove(cut),
                None => return cuts.len() - 1,
            };
        }
    }
}

/// What a text in base64 stands for.
fn bytes(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim_end_matches('=').as_bytes();
    if digits.is_empty() || text.len() % 4 != 0 || text.len() - digits.len() > 2 {
        return None;
    }
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = vec![];
    for four in digits.chunks(4) {
        let mut bits = 0u32;
        for c in four {
            bits = bits << 6 | value(*c)? as u32;
        }
        // Four digits are three bytes; at the end two are one, and three two.
        bits <<= 6 * (4 - four.len());
        out.extend(&bits.to_be_bytes()[1..four.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a b c d, then "bc", "ab", "cd", "abc" and " a".
    const FEW: &str = "YQ== 0\nYg== 1\nYw== 2\nZA== 3\nYmM= 4\nYWI= 5\nY2Q= 6\nYWJj 7\nIGE= 8\n";

    #[test]
    fn base64_is_read() {
        assert_eq!(bytes("TWFu"), Some(b"Man".to_vec()));
        assert_eq!((bytes("TWE="), bytes("TQ=="), bytes("/+8=")), (Some(b"Ma".to_vec()), Some(b"M".to_vec()), Some(vec![0xff, 0xef])));
        assert_eq!((bytes("TWF"), bytes("T==="), bytes("T-Fu"), bytes("")), (None, None, None, None));
    }

    #[test]
    fn the_earliest_pair_is_joined_first() {
        let v = Vocabulary::read(FEW).unwrap();
        // b+c comes before a+b and c+d, and then a joins it.
        assert_eq!(v.tokens(b"abc"), 1);
        assert_eq!(v.tokens(b"abcd"), 2);
        assert_eq!(v.tokens(b"abab"), 2);
        // a, bc, d and a byte that nothing knows.
        assert_eq!(v.tokens(b"dbcx"), 3);
        // " a" stands in it as a whole; two pieces, the second of ab and d.
        assert_eq!(v.count(" a abd"), 1 + 3);
    }

    #[test]
    fn a_file_that_is_no_vocabulary_is_told() {
        let e = |t: &str| Vocabulary::read(t).err().unwrap();
        assert_eq!(e("YQ== 0\nYg==\n"), "line 2: not a token in base64 and its rank");
        assert_eq!(e("<html>"), "line 1: not a token in base64 and its rank");
        assert_eq!(e(""), "there is nothing in it");
    }
}
