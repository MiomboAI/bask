//! JSON, as far as keys, verdicts and results need it. What does not follow
//! the rules is an error with its line: a verdict that is half understood
//! would count for something its judge did not say.

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Text(String),
    List(Vec<Json>),
    /// Names and values in the order they are written, repeated ones too.
    Object(Vec<(String, Json)>),
}

/// Lists and objects within each other; none of ours come close.
const DEEPEST: usize = 64;

impl Json {
    pub fn read(text: &str) -> Result<Json, String> {
        let mut r = Reader { text, at: 0, depth: 0 };
        let v = r.value()?;
        match r.peek() {
            None => Ok(v),
            Some(c) => r.fail(format!("{c:?} after the end")),
        }
    }

    pub fn object(&self) -> Option<&[(String, Json)]> {
        if let Json::Object(o) = self { Some(o) } else { None }
    }
    /// What an object has under a name.
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.object()?.iter().find(|e| e.0 == name).map(|e| &e.1)
    }
    pub fn num(&self) -> Option<f64> {
        if let Json::Num(v) = self { Some(*v) } else { None }
    }
    pub fn text(&self) -> Option<&str> {
        if let Json::Text(s) = self { Some(s) } else { None }
    }
    pub fn list(&self) -> Option<&[Json]> {
        if let Json::List(l) = self { Some(l) } else { None }
    }
}

/// On one line.
impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(b) => write!(f, "{b}"),
            Json::Num(v) => write!(f, "{v}"),
            Json::Text(s) => quoted(s, f),
            Json::List(all) => {
                f.write_str("[")?;
                for (i, v) in all.iter().enumerate() {
                    write!(f, "{}{v}", if i > 0 { ", " } else { "" })?;
                }
                f.write_str("]")
            }
            Json::Object(all) => {
                f.write_str("{")?;
                for (i, (name, v)) in all.iter().enumerate() {
                    f.write_str(if i > 0 { ", " } else { "" })?;
                    quoted(name, f)?;
                    write!(f, ": {v}")?;
                }
                f.write_str("}")
            }
        }
    }
}

fn quoted(s: &str, f: &mut fmt::Formatter) -> fmt::Result {
    f.write_str("\"")?;
    for c in s.chars() {
        match c {
            '"' | '\\' => write!(f, "\\{c}")?,
            '\n' => f.write_str("\\n")?,
            c if c < ' ' => write!(f, "\\u{:04x}", c as u32)?,
            c => write!(f, "{c}")?,
        }
    }
    f.write_str("\"")
}

struct Reader<'a> {
    text: &'a str,
    /// Bytes read so far.
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn fail<T>(&self, what: String) -> Result<T, String> {
        let line = 1 + self.text[..self.at].matches('\n').count();
        Err(format!("line {line}: {what}"))
    }

    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    /// The next character that is not blank.
    fn peek(&mut self) -> Option<char> {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start_matches([' ', '\t', '\n', '\r']).len();
        self.rest().chars().next()
    }

    /// Go past `c` if it comes next.
    fn next_is(&mut self, c: char) -> bool {
        let is = self.peek() == Some(c);
        self.at += if is { c.len_utf8() } else { 0 };
        is
    }

    fn value(&mut self) -> Result<Json, String> {
        match self.peek() {
            Some('{') => self.within(|r| Ok(Json::Object(r.all('}', Reader::entry)?))),
            Some('[') => self.within(|r| Ok(Json::List(r.all(']', Reader::value)?))),
            Some('"') => Ok(Json::Text(self.string()?)),
            Some('-' | '0'..='9') => self.number(),
            Some(c) => {
                let words = [("null", Json::Null), ("true", Json::Bool(true)), ("false", Json::Bool(false))];
                let Some((w, v)) = words.into_iter().find(|w| self.rest().starts_with(w.0)) else {
                    return self.fail(format!("{c:?} begins no value"));
                };
                self.at += w.len();
                Ok(v)
            }
            None => self.fail("a value is missing at the end".into()),
        }
    }

    fn within(&mut self, read: impl Fn(&mut Self) -> Result<Json, String>) -> Result<Json, String> {
        if self.depth == DEEPEST {
            return self.fail("nested too deeply".into());
        }
        self.depth += 1;
        let v = read(self);
        self.depth -= 1;
        v
    }

    /// Everything from the opening bracket to `close`, with commas between.
    fn all<T>(&mut self, close: char, one: impl Fn(&mut Self) -> Result<T, String>) -> Result<Vec<T>, String> {
        self.at += 1;
        let mut out = vec![];
        if self.next_is(close) {
            return Ok(out);
        }
        loop {
            out.push(one(self)?);
            if self.next_is(close) {
                return Ok(out);
            }
            if !self.next_is(',') {
                return self.fail(format!("',' or '{close}' is missing"));
            }
        }
    }

    fn entry(&mut self) -> Result<(String, Json), String> {
        if self.peek() != Some('"') {
            return self.fail("a name in quotes is missing".into());
        }
        let name = self.string()?;
        if !self.next_is(':') {
            return self.fail(format!("':' is missing after \"{name}\""));
        }
        Ok((name, self.value()?))
    }

    fn number(&mut self) -> Result<Json, String> {
        let rest = self.rest();
        let end = rest.find(|c: char| !matches!(c, '0'..='9' | '+' | '-' | '.' | 'e' | 'E')).unwrap_or(rest.len());
        let word = &rest[..end];
        match word.parse() {
            Ok(v) if is_number(word) && f64::is_finite(v) => {
                self.at += end;
                Ok(Json::Num(v))
            }
            _ => self.fail(format!("{word} is no number")),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.rest().chars().next() else { return self.fail("a text without its closing quote".into()) };
            if c < ' ' {
                return self.fail("a text goes on over the end of its line: write \\n".into());
            }
            self.at += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => out.push(self.escaped()?),
                c => out.push(c),
            }
        }
    }

    /// What stands for a character behind a backslash.
    fn escaped(&mut self) -> Result<char, String> {
        let c = self.rest().chars().next();
        self.at += c.map_or(0, char::len_utf8);
        Ok(match c {
            Some(c @ ('"' | '\\' | '/')) => c,
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('u') => {
                let mut code = self.unit()?;
                // Characters beyond the first 65536 are written as two halves.
                if (0xd800..0xdc00).contains(&code) && self.rest().starts_with("\\u") {
                    self.at += 2;
                    let low = self.unit()?;
                    if (0xdc00..0xe000).contains(&low) {
                        code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                    }
                }
                match char::from_u32(code) {
                    Some(c) => c,
                    None => return self.fail("half a character".into()),
                }
            }
            _ => return self.fail("a backslash before something it does not go with".into()),
        })
    }

    /// Four hexadecimal digits.
    fn unit(&mut self) -> Result<u32, String> {
        let digits = self.rest().get(..4).filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()));
        match digits.and_then(|d| u32::from_str_radix(d, 16).ok()) {
            Some(v) => {
                self.at += 4;
                Ok(v)
            }
            None => self.fail("\\u takes four hexadecimal digits".into()),
        }
    }
}

/// Whether JSON has it so: Rust is content with 01, .5 and 1. as well.
fn is_number(s: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let s = s.strip_prefix('-').unwrap_or(s);
    let (s, power) = s.split_once(['e', 'E']).map_or((s, None), |(s, p)| (s, Some(p)));
    let (whole, part) = s.split_once('.').map_or((s, None), |(w, p)| (w, Some(p)));
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && part.is_none_or(digits)
        && power.is_none_or(|p| digits(p.strip_prefix(['+', '-']).unwrap_or(p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verdict_is_read_as_it_is_written() {
        let j = Json::read("{\"p01.jpg\": 80,\n \"p02.jpg\": {\"render\": -2.5e1, \"why\": \"a \\\"flat\\\" wall\\n\\u00e9\\ud83d\\ude00\"},\r\n\t\"x\": [true, null, []]}").unwrap();
        assert_eq!(j.get("p01.jpg").and_then(Json::num), Some(80.0));
        let p = j.get("p02.jpg").unwrap();
        assert_eq!((p.get("render").and_then(Json::num), p.get("why").and_then(Json::text)), (Some(-25.0), Some("a \"flat\" wall\n\u{e9}\u{1f600}")));
        assert_eq!(j.get("x"), Some(&Json::List(vec![Json::Bool(true), Json::Null, Json::List(vec![])])));
        assert_eq!((j.get("y"), j.num(), Json::read(" 0.5 ")), (None, None, Ok(Json::Num(0.5))));
    }

    #[test]
    fn what_is_written_is_read_again() {
        let j = Json::Object(vec![
            ("path".into(), Json::Text("a \\ b\t\"c\"\n\u{1}\u{e9}".into())),
            ("share".into(), Json::List(vec![Json::Num(0.25), Json::Num(-3.0), Json::Bool(false), Json::Null])),
            ("path".into(), Json::Object(vec![])),
        ]);
        assert_eq!(Json::read(&j.to_string()), Ok(j));
    }

    #[test]
    fn faults_are_told_with_their_line() {
        for (text, about) in [
            ("", "line 1: a value is missing"),
            ("{\"a\": 1,\n\"b\": 2,\n}", "line 3: a name in quotes"),
            ("{\"a\": 1\n\"b\": 2}", "line 2: ',' or '}'"),
            ("{\"a\" 1}", "':' is missing after \"a\""),
            ("[1, 2] 3", "'3' after the end"),
            ("[1, x]", "'x' begins no value"),
            ("```json\n{}```", "'`' begins no value"),
            ("[01]", "01 is no number"),
            ("[1.]", "1. is no number"),
            ("[-.5]", "-.5 is no number"),
            ("[1e+]", "1e+ is no number"),
            ("[-]", "- is no number"),
            ("[1e999]", "1e999 is no number"),
            ("[\"a\nb\"]", "over the end of its line"),
            ("[\"a", "closing quote"),
            ("[\"\\x\"]", "backslash"),
            ("[\"\\ud800\"]", "half a character"),
            ("[\"\\ud800\\u0041\"]", "half a character"),
            ("[\"\\ud800\\ue123\"]", "half a character"),
            ("[\"\\u12\"]", "four hexadecimal"),
        ] {
            let e = Json::read(text).expect_err(text);
            assert!(e.contains(about), "{text}: {e}");
        }
        assert!(Json::read(&"[".repeat(100_000)).unwrap_err().contains("too deeply"));
    }
}
