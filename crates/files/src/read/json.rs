//! Reading of JSON.

#[derive(Debug)]
pub enum Json {
    Number(f64),
    Text(String),
    Sure(bool),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(text: &[u8]) -> Json {
        let mut at = 0;
        let all = value(text, &mut at);
        assert!(text[at..].iter().all(u8::is_ascii_whitespace), "something stands behind it");
        all
    }

    pub fn find(&self, key: &str) -> Option<&Json> {
        let Json::Map(all) = self else { panic!("{self:?} has no {key}") };
        all.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get(&self, key: &str) -> &Json {
        self.find(key).unwrap_or_else(|| panic!("there is no {key} in {self:?}"))
    }

    pub fn list(&self) -> &[Json] {
        let Json::List(all) = self else { panic!("{self:?} is no list") };
        all
    }

    pub fn number(&self) -> f64 {
        let Json::Number(n) = self else { panic!("{self:?} is no number") };
        *n
    }

    pub fn whole(&self) -> usize {
        self.number() as usize
    }

    pub fn text(&self) -> &str {
        let Json::Text(s) = self else { panic!("{self:?} is no text") };
        s
    }

    pub fn numbers(&self) -> Vec<f64> {
        self.list().iter().map(Json::number).collect()
    }
}

/// The next byte that is no space.
fn next(s: &[u8], at: &mut usize) -> u8 {
    while s[*at].is_ascii_whitespace() {
        *at += 1;
    }
    *at += 1;
    s[*at - 1]
}

fn text(s: &[u8], at: &mut usize) -> String {
    let mut out = vec![];
    loop {
        *at += 1;
        match s[*at - 1] {
            b'"' => return String::from_utf8(out).unwrap(),
            b'\\' => {
                assert!(matches!(s[*at], b'"' | b'\\'));
                out.push(s[*at]);
                *at += 1;
            }
            b if b < 32 => panic!("a control character in a text"),
            b => out.push(b),
        }
    }
}

fn value(s: &[u8], at: &mut usize) -> Json {
    match next(s, at) {
        b'"' => Json::Text(text(s, at)),
        b'[' => {
            let mut all = vec![];
            while next(s, at) != b']' {
                *at -= (s[*at - 1] != b',') as usize;
                all.push(value(s, at));
            }
            Json::List(all)
        }
        b'{' => {
            let mut all: Vec<(String, Json)> = vec![];
            while next(s, at) != b'}' {
                *at -= (s[*at - 1] != b',') as usize;
                assert_eq!(next(s, at), b'"');
                let key = text(s, at);
                assert_eq!(next(s, at), b':');
                assert!(all.iter().all(|(k, _)| *k != key), "{key} is there twice");
                let one = value(s, at);
                all.push((key, one));
            }
            Json::Map(all)
        }
        _ => {
            let from = *at - 1;
            while s.get(*at).is_some_and(|b| !matches!(b, b',' | b']' | b'}') && !b.is_ascii_whitespace()) {
                *at += 1;
            }
            match std::str::from_utf8(&s[from..*at]).unwrap() {
                "true" => Json::Sure(true),
                "false" => Json::Sure(false),
                n => Json::Number(n.parse().unwrap_or_else(|_| panic!("{n} is no number"))),
            }
        }
    }
}
