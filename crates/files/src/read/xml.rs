//! Reading of XML, as far as model files go.

#[derive(Debug, Default)]
pub struct Tag {
    pub name: String,
    pub told: Vec<(String, String)>,
    pub within: Vec<Tag>,
    pub text: String,
}

impl Tag {
    pub fn parse(text: &[u8]) -> Tag {
        let text = std::str::from_utf8(text).unwrap();
        let mut open = vec![Tag::default()];
        let mut rest = text;
        while let Some(at) = rest.find('<') {
            open.last_mut().unwrap().text.push_str(rest[..at].trim());
            let end = at + rest[at..].find('>').expect("a tag ends");
            let tag = &rest[at + 1..end];
            rest = &rest[end + 1..];
            if tag.starts_with(['?', '!']) {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                let done = open.pop().unwrap();
                assert_eq!(done.name, name);
                open.last_mut().unwrap().within.push(done);
                continue;
            }
            let (tag, single) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
            let (name, mut told) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            let mut new = Tag { name: name.into(), ..Tag::default() };
            while let Some((key, more)) = told.trim_start().split_once("=\"") {
                let (value, more) = more.split_once('"').expect("a value ends");
                assert!(!value.contains(['<', '>']) && new.told.iter().all(|t| t.0 != key), "{key}");
                new.told.push((key.into(), plain(value)));
                told = more;
            }
            assert!(told.trim().is_empty(), "{told}");
            if single { open.last_mut().unwrap().within.push(new) } else { open.push(new) }
        }
        assert_eq!(open.len(), 1, "every tag ends");
        open.pop().unwrap().within.pop().expect("there is one")
    }

    pub fn find(&self, key: &str) -> Option<&str> {
        self.told.iter().find(|t| t.0 == key).map(|t| t.1.as_str())
    }

    pub fn get(&self, key: &str) -> &str {
        self.find(key).unwrap_or_else(|| panic!("{} has no {key}", self.name))
    }

    pub fn number<T: std::str::FromStr>(&self, key: &str) -> T {
        self.get(key).parse().unwrap_or_else(|_| panic!("{key} is {}", self.get(key)))
    }

    /// The numbers that stand in it.
    pub fn numbers(&self) -> Vec<f64> {
        self.text.split_whitespace().map(|n| n.parse().expect("a number")).collect()
    }

    /// Those of a name right within it.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Tag> {
        self.within.iter().filter(move |t| t.name == name)
    }

    pub fn one(&self, name: &str) -> &Tag {
        self.within.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{} has no {name}", self.name))
    }
}

fn plain(value: &str) -> String {
    let mut parts = value.split('&');
    let mut out: String = parts.next().unwrap().into();
    for part in parts {
        let (name, rest) = part.split_once(';').expect("an & begins a name");
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            _ => panic!("{name}"),
        });
        out.push_str(rest);
    }
    out
}
