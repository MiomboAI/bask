//! The key of a blind test: what each picture is and where it comes from.

use crate::json::Json;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Kind {
    Photo,
    Render,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Photo => "photo",
            Kind::Render => "render",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// What the judge knows it by.
    pub name: String,
    pub kind: Kind,
    pub path: String,
}

#[derive(Debug, PartialEq)]
pub struct Key(pub Vec<Picture>);

impl Key {
    /// Whether this is a key at all, and not a verdict.
    pub fn is(j: &Json) -> bool {
        j.object().is_some_and(|all| all.iter().any(|e| e.1.get("kind").is_some()))
    }

    /// `{"p01.jpg": {"kind": "photo", "path": "tea.jpg"}, ...}`
    pub fn read(j: &Json) -> Result<Key, String> {
        let picture = |(name, about): &(String, Json)| {
            let is = |k: &Kind| about.get("kind").and_then(Json::text) == Some(k.name());
            let kind = [Kind::Photo, Kind::Render].into_iter().find(is);
            let path = about.get("path").and_then(Json::text).unwrap_or_default().into();
            Ok(Picture { name: name.clone(), kind: kind.ok_or_else(|| format!("{name}: its kind is neither photo nor render"))?, path })
        };
        j.object().unwrap_or_default().iter().map(picture).collect::<Result<_, _>>().map(Key)
    }

    /// One picture per line.
    pub fn write(&self) -> String {
        let text = |s: &str| Json::Text(s.into());
        let line = |p: &Picture| {
            let about = Json::Object(vec![("kind".into(), text(p.kind.name())), ("path".into(), text(&p.path))]);
            format!(" {}: {about}", text(&p.name))
        };
        format!("{{\n{}\n}}\n", self.0.iter().map(line).collect::<Vec<_>>().join(",\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_as_it_was_written() {
        let one = |name: &str, kind, path: &str| Picture { name: name.into(), kind, path: path.into() };
        let key = Key(vec![one("p01.jpg", Kind::Render, "out/a \"b\".png"), one("p02.jpg", Kind::Photo, "t\u{e9}.jpg")]);
        let j = Json::read(&key.write()).unwrap();
        assert!(Key::is(&j));
        assert_eq!(Key::read(&j), Ok(key));
        assert!(!Key::is(&Json::read("{\"p01.jpg\": {\"render\": 3}}").unwrap()));
        let odd = Json::read("{\"p01.jpg\": {\"kind\": \"sketch\", \"path\": \"a\"}}").unwrap();
        assert!(Key::read(&odd).unwrap_err().starts_with("p01.jpg: its kind"));
    }
}
