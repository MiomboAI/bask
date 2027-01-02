//! Answers for programs: what a command tells, kept until it ends and then written as one
//! JSON object on one line.

use crate::answer::{End, Told, Wrong};
use crate::phrase::short;
use em_lang::{told, Error};
use std::borrow::Cow;
use std::fmt::{self, Display, Formatter, Write};
use std::sync::Mutex;

/// What `em help json` tells. Names stay as they are; new ones may come.
pub const ABOUT: &str = "--json, of check look render save words: one object on one line, and no other words but progress.
Lengths are numbers in cm, times in seconds. What there is none of is left out.
  end       good, film, unknown, command or found; em ends with 0 1 1 2 3 for these, with and without
            --json: all is well, the film is wrong, there is no such word, the command cannot be done,
            check has found problems
  errors    line, column, message, as far as there is a place; mended: the line as it should be
  files     what was written
  remarks   texts; with ! what looks wrong
  check     seconds width height fps, kept; shots: shot from to camera light;
            things: shot name stuff size at view; events, notes, problems: shot text
  look      width height; pictures: shot seconds, from a side also size;
            single shot: whole (middle black burnt where noise focus note),
            seen (name place high hidden cut colour note), more, unseen (name why)
  render    width height fps frames took; --on adds machines (name frames seconds) and quicker (estimated)
  save      size bytes parts, unit of the file, then triangles, or faces round freeform, or outlines round cut; without, notes
  words     subjects: about words; words: word kind of about size made, takes: name kind default,
            or word from text, or word text means, or word near, with text if something else serves
  --version version";

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    Text(String),
    Number(f64),
    List(Vec<Json>),
    Object(Vec<(Cow<'static, str>, Json)>),
}

impl Json {
    /// What an object has under this name.
    pub fn get(&self, name: &str) -> Option<&Json> {
        let Json::Object(all) = self else { return None };
        all.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
    pub fn text(&self) -> Option<&str> {
        if let Json::Text(text) = self { Some(text) } else { None }
    }
}

impl<const N: usize> From<[(&'static str, Json); N]> for Json {
    fn from(all: [(&'static str, Json); N]) -> Json {
        Json::Object(all.into_iter().map(|(name, v)| (name.into(), v)).collect())
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Json {
        Json::Text(text.into())
    }
}
impl From<String> for Json {
    fn from(text: String) -> Json {
        Json::Text(text)
    }
}
impl From<usize> for Json {
    fn from(n: usize) -> Json {
        Json::Number(n as f64)
    }
}
impl<T: Into<Json>> FromIterator<T> for Json {
    fn from_iter<I: IntoIterator<Item = T>>(all: I) -> Json {
        Json::List(all.into_iter().map(T::into).collect())
    }
}

/// To the hundredth.
pub fn rounded(v: f32) -> Json {
    short(v).parse().map_or(Json::Number(0.0), Json::Number)
}

/// Lengths with the three digits that count.
pub fn lengths(all: &[f32]) -> Json {
    all.iter().map(|v| told(*v).parse().map_or(Json::Number(0.0), Json::Number)).collect()
}

/// An object of what there is: empty texts and lists are left out.
pub fn object<const N: usize>(all: [(&'static str, Json); N]) -> Json {
    let is_there = |v: &Json| !matches!(v, Json::Text(t) if t.is_empty()) && !matches!(v, Json::List(l) if l.is_empty());
    Json::Object(all.into_iter().filter(|(_, v)| is_there(v)).map(|(name, v)| (name.into(), v)).collect())
}

impl Display for Json {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(b) => write!(f, "{b}"),
            Json::Text(text) => quoted(f, text),
            // JSON has no word for what is no number.
            Json::Number(n) if !n.is_finite() => f.write_str("null"),
            Json::Number(n) => write!(f, "{n}"),
            Json::List(all) => {
                f.write_char('[')?;
                for (i, v) in all.iter().enumerate() {
                    write!(f, "{}{v}", if i > 0 { "," } else { "" })?;
                }
                f.write_char(']')
            }
            Json::Object(all) => {
                f.write_char('{')?;
                for (i, (name, v)) in all.iter().enumerate() {
                    f.write_str(if i > 0 { "," } else { "" })?;
                    quoted(f, name)?;
                    write!(f, ":{v}")?;
                }
                f.write_char('}')
            }
        }
    }
}

fn quoted(f: &mut Formatter, text: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in text.chars() {
        match c {
            '"' | '\\' => write!(f, "\\{c}")?,
            '\n' => f.write_str("\\n")?,
            '\t' => f.write_str("\\t")?,
            c if c < ' ' => write!(f, "\\u{:04x}", c as u32)?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

/// What has been told so far, by name.
#[derive(Default)]
pub struct Kept(Mutex<Vec<(&'static str, Json)>>);

impl Kept {
    pub fn keep(&self, told: Told) {
        match told {
            Told::Fact(name, value) => self.0.lock().unwrap().push((name, value.clone())),
            Told::Item(name, value) => self.add(name, value.clone()),
            Told::Remark(text) => self.add("remarks", text.trim().into()),
            Told::File(path) => self.add("files", path.display().to_string().into()),
            // Lines say the same as facts and items do.
            Told::Line(_) | Told::Progress(_) => {}
        }
    }

    fn add(&self, name: &'static str, value: Json) {
        let mut all = self.0.lock().unwrap();
        match all.iter_mut().find(|a| a.0 == name) {
            Some((_, Json::List(list))) => list.push(value),
            _ => all.push((name, Json::List(vec![value]))),
        }
    }

    /// All of it, once the command has ended like this.
    pub fn whole(self, end: &Result<End, Wrong>) -> Json {
        let errors: Vec<Json> = match end {
            Ok(_) => vec![],
            Err(Wrong::Film { errors, .. }) if !errors.is_empty() => errors.iter().map(mistake).collect(),
            Err(e) => vec![object([("message", e.to_string().into())])],
        };
        let mut all: Vec<(&str, Json)> = vec![("end", crate::answer::ended(end).1.into())];
        all.extend((!errors.is_empty()).then_some(("errors", Json::List(errors))));
        all.extend(self.0.into_inner().unwrap());
        Json::Object(all.into_iter().map(|(name, v)| (name.into(), v)).collect())
    }
}

fn mistake(e: &Error) -> Json {
    // A place in the library is none in the film.
    if e.span.file != 0 {
        return object([("message", e.to_string().into())]);
    }
    object([("line", (e.span.line as usize).into()), ("column", (e.span.col as usize).into()), ("message", e.msg.clone().into()), ("mended", e.mended.clone().unwrap_or_default().into())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn what_is_told_becomes_one_object() {
        let kept = Kept::default();
        let size = lengths(&[9.6234, 0.03, 12420.0]);
        for told in [
            Told::Line("said in words"),
            Told::Fact("size", &size),
            Told::Item("notes", &object([("text", "a \"b\"\\\n\u{1}ü".into()), ("none", "".into())])),
            Told::Item("notes", &rounded(-0.001)),
            Told::Progress("half"),
            Told::File(Path::new("a.png")),
        ] {
            kept.keep(told);
        }
        assert_eq!(kept.whole(&Ok(End::Found)).to_string(), r#"{"end":"found","size":[9.62,0.03,12420],"notes":[{"text":"a \"b\"\\\n\u0001ü"},0],"files":["a.png"]}"#);
        let e = em_lang::Film::compile("ball 3\n  box )").err().unwrap();
        let whole = Kept::default().whole(&Err(Wrong::film("a.em", e))).to_string();
        assert!(whole.starts_with(r#"{"end":"film","errors":[{"line":2,"column":"#), "{whole}");
        let text = "ball 3\n  ball 2 )";
        let mended = em_lang::mend(text, em_lang::Film::compile(text).err().unwrap());
        let whole = Kept::default().whole(&Err(Wrong::film("a.em", mended))).to_string();
        assert!(whole.ends_with(r#","mended":"  ball 2"}]}"#), "{whole}");
        assert_eq!(Kept::default().whole(&Err(Wrong::Command("no".into()))).to_string(), r#"{"end":"command","errors":[{"message":"no"}]}"#);
        assert_eq!(Json::Number(f64::NAN).to_string(), "null");
    }
}
