//! The folder that the server works in: which files it may touch, films as they were before
//! each change, and what was made of them.

use super::said::Said;
use crate::json::Json;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

/// Changes of one film that can be taken back.
const KEPT: usize = 100;

pub struct Films {
    folder: PathBuf,
    films: HashMap<String, Film>,
    made: Vec<Made>,
}

/// A film as it is now and as it was.
#[derive(Default)]
struct Film {
    now: State,
    before: Vec<State>,
    /// Written here from the first word, so it may be written anew.
    ours: bool,
}

#[derive(Clone, Default)]
struct State {
    text: String,
    /// What `em check` says of it, if it has been asked and the film is right.
    said: Option<Said>,
    /// What `em look` last saw in its picture, together with the view options used.
    looked: Option<(Vec<String>, Said)>,
}

/// A file that was made of a film, as the film was then.
struct Made {
    file: String,
    film: String,
    text: String,
    how: Vec<String>,
}

pub enum Change {
    Whole(String),
    /// This part of it, and what comes in its place.
    Part(String, String),
    Back,
}

impl Change {
    /// What a call asks for.
    pub fn of(args: &Json) -> Result<Option<Change>, String> {
        let text = |name: &str| args.get(name).map(|v| v.text().map(String::from).ok_or_else(|| format!("{name} must be a text"))).transpose();
        let back = matches!(args.get("undo"), Some(Json::Bool(true)));
        match (text("text")?, text("old")?, text("new")?, back) {
            (None, None, None, false) => Ok(None),
            (Some(text), None, None, false) => Ok(Some(Change::Whole(text))),
            (None, Some(old), new, false) if !old.is_empty() => Ok(Some(Change::Part(old, new.unwrap_or_default()))),
            (None, None, None, true) => Ok(Some(Change::Back)),
            _ => Err("give either the whole text, or old and new, or undo".into()),
        }
    }
}

impl Films {
    pub fn new(folder: PathBuf) -> Films {
        Films { folder, films: HashMap::new(), made: vec![] }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// The name of a file as seen from the folder, if it is one below it.
    pub fn place(&self, given: &str) -> Result<String, String> {
        let outside = || format!("{given} is not below {}, and only files there can be used", self.folder.display());
        let given_path = Path::new(given);
        let inner = if given_path.is_absolute() { given_path.strip_prefix(&self.folder).map_err(|_| outside())? } else { given_path };
        let plain = inner.components().filter(|c| *c != Component::CurDir);
        let parts: Vec<&str> = plain.map(|c| if let Component::Normal(part) = c { part.to_str() } else { None }).collect::<Option<_>>().ok_or_else(outside)?;
        let name = parts.join("/");
        if name.is_empty() || name.starts_with('-') {
            return Err(format!("{given:?} is no name for a file"));
        }
        // A link may lead elsewhere, that of a file or of a folder above it.
        let path = self.path(&name);
        let there = if path.symlink_metadata().is_ok() { Some(path.as_path()) } else { path.parent() };
        match there.map(Path::canonicalize) {
            Some(Ok(real)) if real.starts_with(&self.folder) => Ok(name),
            Some(Ok(_)) => Err(outside()),
            _ => Err(format!("{given}: there is no such folder")),
        }
    }

    pub fn film(&self, given: &str) -> Result<String, String> {
        self.place(given).and_then(|name| if name.ends_with(".em") { Ok(name) } else { Err(format!("{given} is no film: their names end with .em")) })
    }

    /// See whether somebody else has changed it. Then what was before is no longer ours to
    /// bring back.
    pub fn look(&mut self, name: &str) -> Result<(), String> {
        let path = self.path(name);
        if !path.exists() {
            self.films.remove(name);
            return Ok(());
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("{name}: {e}"))?;
        if self.films.get(name).is_none_or(|f| f.now.text != text) {
            self.films.insert(name.into(), Film { now: State { text, said: None, looked: None }, ..Film::default() });
        }
        Ok(())
    }

    pub fn must_be(&self, name: &str) -> Result<(), String> {
        if self.films.contains_key(name) { Ok(()) } else { Err(format!("there is no {name} yet: look or check with its text makes it")) }
    }

    /// Whether it is there and nobody knows yet what `em check` says of it.
    pub fn is_new(&self, name: &str) -> bool {
        self.films.get(name).is_some_and(|f| f.now.said.is_none())
    }

    pub fn said(&self, name: &str) -> Option<&Said> {
        self.films.get(name)?.now.said.as_ref()
    }

    pub fn learn(&mut self, name: &str, said: Said) {
        if let Some(film) = self.films.get_mut(name) {
            film.now.said = Some(said);
        }
    }

    pub fn looked(&self, name: &str, view: &[String]) -> Option<&Said> {
        let (key, said) = self.films.get(name)?.now.looked.as_ref()?;
        (key.as_slice() == view).then_some(said)
    }

    pub fn learn_look(&mut self, name: &str, view: Vec<String>, said: Said) {
        if let Some(film) = self.films.get_mut(name) {
            film.now.looked = Some((view, said));
        }
    }

    pub fn change(&mut self, name: &str, change: Change, replace: bool) -> Result<(), String> {
        let film = self.films.get(name);
        let is_there = film.is_some();
        let (text, ours) = match (change, film) {
            (Change::Whole(text), None) => (text, true),
            (Change::Whole(text), Some(f)) if f.ours || replace => (text, true),
            (Change::Whole(_), Some(_)) => return Err(format!("{name} is there already and was not written here: change it with old and new, take another name, or write it over with replace true")),
            (_, None) => return self.must_be(name),
            (Change::Part(old, new), Some(f)) => match f.now.text.matches(&old).count() {
                1 => (f.now.text.replacen(&old, &new, 1), f.ours),
                0 => return Err(format!("old is not in {name}, which is:\n{}", f.now.text)),
                n => return Err(format!("old is in {name} {n} times: give more of what is around it")),
            },
            (Change::Back, Some(_)) => return self.back(name),
        };
        self.write(name, &text)?;
        let now = State { text, said: None, looked: None };
        let film = self.films.entry(name.into()).or_default();
        let before = std::mem::replace(&mut film.now, now);
        // One that was not there before has nothing before.
        if is_there {
            film.before.push(before);
        }
        film.ours = ours;
        if film.before.len() > KEPT {
            film.before.remove(0);
        }
        Ok(())
    }

    /// Bring back what was there before the last change.
    pub fn back(&mut self, name: &str) -> Result<(), String> {
        let Some(before) = self.films.get(name).and_then(|f| f.before.last()).cloned() else {
            return Err(format!("nothing has been changed here in {name} that could be taken back"));
        };
        self.write(name, &before.text)?;
        if let Some(film) = self.films.get_mut(name) {
            film.before.pop();
            film.now = before;
        }
        Ok(())
    }

    fn write(&self, name: &str, text: &str) -> Result<(), String> {
        std::fs::write(self.path(name), text).map_err(|e| format!("{name}: {e}"))
    }

    /// Whether a file may be written: nothing of somebody else is lost by it.
    pub fn may_make(&self, file: &str, replace: bool) -> Result<(), String> {
        if replace || !self.path(file).exists() || self.made.iter().any(|m| m.file == file) {
            return Ok(());
        }
        Err(format!("{file} is there already and was not made here: take another name, or write it over with replace true"))
    }

    pub fn text(&self, film: &str) -> String {
        self.films.get(film).map(|f| f.now.text.clone()).unwrap_or_default()
    }

    /// This file has been made of a film with this text.
    pub fn makes(&mut self, file: &str, film: &str, text: String, how: Vec<String>) {
        self.made.retain(|m| m.file != file);
        self.made.push(Made { file: file.into(), film: film.into(), text, how });
    }

    /// Whether the file is what would be made now.
    pub fn is_made(&self, file: &str, film: &str, how: &[String]) -> bool {
        self.path(file).exists() && self.made.iter().any(|m| m.file == file && m.film == film && m.how == how && m.text == self.text(film))
    }

    /// Files that the film has left behind, in a line.
    pub fn older(&self, film: &str) -> String {
        let text = self.text(film);
        let old: Vec<&str> = self.made.iter().filter(|m| m.film == film && m.text != text && self.path(&m.file).exists()).map(|m| m.file.as_str()).collect();
        if old.is_empty() { String::new() } else { format!("older than the film: {}\n", old.join(" ")) }
    }
}
