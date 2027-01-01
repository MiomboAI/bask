//! JSON as other programs write it, read without trusting them.

use crate::json::Json;
use std::iter::Peekable;
use std::str::Chars;

/// So deep lists and objects may stand in one another: each takes room on the stack.
const DEPTH: usize = 64;

/// The one value that a text is, or what is wrong with it.
pub fn parse(text: &str) -> Result<Json, String> {
    let mut reader = Reader { rest: text.chars().peekable(), depth: 0 };
    let value = reader.value()?;
    reader.blank();
    match reader.rest.next() {
        None => Ok(value),
        Some(c) => Err(format!("{c:?} behind the end")),
    }
}

struct Reader<'a> {
    rest: Peekable<Chars<'a>>,
    depth: usize,
}

impl Reader<'_> {
    fn blank(&mut self) {
        while self.rest.next_if(|c| " \t\r\n".contains(*c)).is_some() {}
    }

    /// Whether this comes next. If so it is taken.
    fn comes(&mut self, c: char) -> bool {
        self.blank();
        self.rest.next_if_eq(&c).is_some()
    }

    fn must(&mut self, c: char) -> Result<(), String> {
        if self.comes(c) { Ok(()) } else { Err(self.instead(&format!("{c:?}"))) }
    }

    fn instead(&mut self, wanted: &str) -> String {
        match self.rest.peek() {
            Some(c) => format!("{c:?} where {wanted} should be"),
            None => format!("it ends where {wanted} should be"),
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.blank();
        match self.rest.peek() {
            Some('"') => self.text().map(Json::Text),
            Some('[' | '{') if self.depth == DEPTH => Err(format!("more than {DEPTH} lists and objects in one another")),
            Some('[') => self.inner(Self::list),
            Some('{') => self.inner(Self::object),
            Some('-' | '0'..='9') => self.number(),
            Some('a'..='z') => {
                let word: String = std::iter::from_fn(|| self.rest.next_if(char::is_ascii_lowercase)).take(6).collect();
                match word.as_str() {
                    "null" => Ok(Json::Null),
                    "true" => Ok(Json::Bool(true)),
                    "false" => Ok(Json::Bool(false)),
                    _ => Err(format!("{word} is no value")),
                }
            }
            _ => Err(self.instead("a value")),
        }
    }

    fn inner(&mut self, read: fn(&mut Self) -> Result<Json, String>) -> Result<Json, String> {
        self.rest.next();
        self.depth += 1;
        let value = read(self);
        self.depth -= 1;
        value
    }

    fn list(&mut self) -> Result<Json, String> {
        let mut all = vec![];
        if self.comes(']') {
            return Ok(Json::List(all));
        }
        loop {
            all.push(self.value()?);
            if !self.comes(',') {
                return self.must(']').map(|()| Json::List(all));
            }
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        let mut all = vec![];
        if self.comes('}') {
            return Ok(Json::Object(all));
        }
        loop {
            self.blank();
            let name = self.text()?;
            self.must(':')?;
            all.push((name.into(), self.value()?));
            if !self.comes(',') {
                return self.must('}').map(|()| Json::Object(all));
            }
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let text: String = std::iter::from_fn(|| self.rest.next_if(|c| "+-.eE".contains(*c) || c.is_ascii_digit())).collect();
        let digits = text.strip_prefix('-').unwrap_or(&text);
        // Rust reads some that JSON does not have: `.5`, `5.`, `007`.
        let (whole, rest) = digits.split_at(digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len()));
        let proper = !whole.is_empty() && (whole == "0" || !whole.starts_with('0')) && !(rest.starts_with('.') && !rest[1..].starts_with(|c: char| c.is_ascii_digit()));
        let n = text.parse().ok().filter(|n: &f64| proper && n.is_finite());
        n.map(Json::Number).ok_or_else(|| format!("{} is no number", text.chars().take(20).collect::<String>()))
    }

    fn text(&mut self) -> Result<String, String> {
        if self.rest.next_if_eq(&'"').is_none() {
            return Err(self.instead("a text"));
        }
        let mut text = String::new();
        loop {
            match self.rest.next() {
                None => return Err("a text has no end".into()),
                Some('"') => return Ok(text),
                Some('\\') => text.push(self.escaped()?),
                Some(c) if c < ' ' => return Err(format!("{c:?} within a text")),
                Some(c) => text.push(c),
            }
        }
    }

    fn escaped(&mut self) -> Result<char, String> {
        Ok(match self.rest.next() {
            Some(c @ ('"' | '\\' | '/')) => c,
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('u') => {
                let first = self.unit()?;
                // Two halves make one letter. A half alone is none.
                let ahead: String = self.rest.clone().take(6).collect();
                let second = ahead.strip_prefix("\\u").and_then(|h| u16::from_str_radix(h, 16).ok());
                match second.and_then(|s| char::decode_utf16([first, s]).next()?.ok().filter(|c| *c > '\u{ffff}')) {
                    Some(c) => {
                        self.rest.nth(5);
                        c
                    }
                    None => char::from_u32(first as u32).unwrap_or(char::REPLACEMENT_CHARACTER),
                }
            }
            _ => return Err("a stroke before what needs none".into()),
        })
    }

    fn unit(&mut self) -> Result<u16, String> {
        let digits: String = (0..4).filter_map(|_| self.rest.next_if(char::is_ascii_hexdigit)).collect();
        if digits.len() < 4 { Err("\\u without its four digits".into()) } else { u16::from_str_radix(&digits, 16).map_err(|e| e.to_string()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read() {
        for text in [
            r#"{"a":[1,-2.5,1000,true,false,null,{}],"b\n\"":"ü \\ \u0001","c":[]}"#,
            r#""""#,
            "0",
            "[[[[]]]]",
        ] {
            assert_eq!(parse(text).unwrap().to_string(), text);
        }
        assert_eq!(parse(" { \"a\" : [ 1e3 , 2E-1 ] }\r\n").unwrap().to_string(), r#"{"a":[1000,0.2]}"#);
        assert_eq!(parse(r#""\u00fc\ud83d\ude00\ud83dx\ud83d\u0041\/\b""#), Ok(Json::Text("ü😀\u{fffd}x\u{fffd}A/\u{8}".into())));
        assert_eq!(parse(r#"{"a":{"b":"c"}}"#).unwrap().get("a").and_then(|a| a.get("b")?.text().map(String::from)), Some("c".into()));
    }

    #[test]
    fn what_is_broken_is_told() {
        let deep = "[".repeat(1_000_000);
        for text in [
            "", " ", "{", "[1,", "[1,]", "{\"a\"}", "{\"a\":}", "{a:1}", "{\"a\":1,}", "\"", "\"\\", "\"\\x\"", "\"\\u12\"", "\"\\u+123\"", "\"a\nb\"", "nul", "nulll", "truefalse", "01", "-", ".5", "5.", "5.e1", "+1", "1e", "1e999",
            "1-1", "1 2", "[1}", "NaN", "\u{feff}1", "'a'", &deep, &deep.replace('[', "{\"a\":"),
        ] {
            let e = parse(text).expect_err(text.get(..20).unwrap_or(text));
            assert!(!e.is_empty() && e.len() < 90, "{e}");
        }
        // Cut off anywhere or with a byte changed it is an error or a value, never a panic.
        let whole = r#"{"jsonrpc":"2.0","id":1,"params":{"a":[-1.5e3,"\ud83d\ude00\n",null,true]}}"#;
        for at in 0..whole.len() {
            assert!(parse(&whole[..at]).is_err());
            for c in ['"', '\\', '{', ']', '0', 'e', 'ü'] {
                let _ = parse(&format!("{}{c}{}", &whole[..at], &whole[at + 1..]));
            }
        }
    }
}
