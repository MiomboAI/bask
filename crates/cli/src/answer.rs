//! What a command answers. None of them prints: each tells whoever asked, while it works,
//! and only `main` knows that this is somebody before two streams. Another may keep what is
//! told and hand it on in one piece.

use crate::json::Json;
use em_lang::Error;
use std::fmt::{self, Display, Formatter};
use std::path::Path;

/// Something that is told: a text of one or more lines, without the end of the last, a file, or
/// what the lines say as a program wants to have it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Told<'a> {
    /// What was asked for.
    Line(&'a str),
    /// What is good to know besides: what looks wrong, and how something was done.
    Remark(&'a str),
    /// How far long work has got, which nobody needs once it is done.
    Progress(&'a str),
    /// This file is written.
    File(&'a Path),
    /// This is so: `width`, 960.
    Fact(&'static str, &'a Json),
    /// One more of these: `things`, a mug and all about it.
    Item(&'static str, &'a Json),
}

/// How a command ended that could do what it was asked for.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum End {
    Good,
    /// Something is wrong with the film, and all of it has been told.
    Found,
    /// A word that was asked about is none. What is near it has been told.
    Unknown,
}

/// Why a command could not do what it was asked for.
#[derive(Debug, PartialEq)]
pub enum Wrong {
    /// The film, as it is told and by the places where there are any.
    Film { told: String, errors: Vec<Error> },
    /// What was asked for, or something is not there that it takes.
    Command(String),
}

impl Wrong {
    /// One error per line, each with its place.
    pub fn film(file: &str, errors: Vec<Error>) -> Wrong {
        Wrong::Film { told: errors.iter().map(|e| format!("{file}:{e}")).collect::<Vec<_>>().join("\n"), errors }
    }
}

impl From<String> for Wrong {
    fn from(told: String) -> Wrong {
        Wrong::Command(told)
    }
}

impl Display for Wrong {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let (Wrong::Film { told, .. } | Wrong::Command(told)) = self;
        f.write_str(told)
    }
}

/// How that is told to other programs: as a number when `em` ends, and in a word.
pub fn ended(end: &Result<End, Wrong>) -> (i32, &'static str) {
    match end {
        Ok(End::Good) => (0, "good"),
        Err(Wrong::Film { .. }) => (1, "film"),
        Ok(End::Unknown) => (1, "unknown"),
        Err(Wrong::Command(_)) => (2, "command"),
        Ok(End::Found) => (3, "found"),
    }
}

/// The way to whoever asked. Everything goes along it at once and in order, from any thread.
pub struct Answer<'a> {
    hears: &'a (dyn Fn(Told) + Sync),
}

impl<'a> Answer<'a> {
    pub fn to(hears: &'a (dyn Fn(Told) + Sync)) -> Answer<'a> {
        Answer { hears }
    }
    pub fn line(&self, text: impl AsRef<str>) {
        (self.hears)(Told::Line(text.as_ref()));
    }
    pub fn remark(&self, text: impl AsRef<str>) {
        (self.hears)(Told::Remark(text.as_ref()));
    }
    pub fn progress(&self, text: impl AsRef<str>) {
        (self.hears)(Told::Progress(text.as_ref()));
    }
    pub fn file(&self, path: impl AsRef<Path>) {
        (self.hears)(Told::File(path.as_ref()));
    }
    pub fn fact(&self, name: &'static str, value: impl Into<Json>) {
        (self.hears)(Told::Fact(name, &value.into()));
    }
    pub fn item(&self, name: &'static str, value: impl Into<Json>) {
        (self.hears)(Told::Item(name, &value.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Args;
    use std::sync::Mutex;

    /// Whoever asks from within the program gets all that a person would read, and which files
    /// there are now. What was told before a mistake came up is part of it.
    #[test]
    fn an_answer_can_be_kept() {
        let dir = std::env::temp_dir().join(format!("em-answer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (film, out) = (dir.join("film.em"), dir.join("box.obj"));
        let asked = |text: &str, line: &str| {
            std::fs::write(&film, text).unwrap();
            let words = line.split(' ').map(|w| match w {
                "FILM" => film.display().to_string(),
                "OUT" => out.display().to_string(),
                "PICTURE" => out.with_extension("png").display().to_string(),
                w => w.into(),
            });
            let (args, kept) = (Args::parse(words).unwrap(), Mutex::new(vec![]));
            let keep = |told: Told| {
                let told = match told {
                    Told::Line(text) => format!("line {text}"),
                    Told::Remark(text) => format!("remark {text}"),
                    Told::Progress(text) => format!("progress {text}"),
                    Told::File(path) => format!("file {}", path.strip_prefix(&dir).unwrap().display()),
                    Told::Fact(..) | Told::Item(..) => return,
                };
                kept.lock().unwrap().push(told);
            };
            let end = (args.command.run)(&args, &Answer::to(&keep));
            (end, kept.into_inner().unwrap())
        };
        let good = "void\nbox 10 at 0,0,0\nshot 1s on box";
        let (end, told) = asked(good, "check FILM");
        assert!(end == Ok(End::Good) && told[0] == "line film 1 s, 1 shot, 1920x1080, 24 fps" && told.last().unwrap() == "line ok", "{end:?} {told:?}");
        let (end, told) = asked("void\nbox 10 at 0,0,0\nshot 1s 50mm on box ev -5", "check FILM");
        assert!(end == Ok(End::Found) && told.last().unwrap() == "line 1 problem", "{end:?} {told:?}");
        let (end, told) = asked(&format!("{good}\nshot 1s on nothing"), "check FILM");
        assert!(end.unwrap_err().to_string().contains("film.em:4:9 unknown object 'nothing'") && told[1].starts_with("line shot 1, 0-1 s: "), "{told:?}");
        let (end, told) = asked(good, "save FILM OUT");
        assert!(end == Ok(End::Good) && told[..2] == ["file box.obj", "file box.mtl"] && told[2].starts_with("line ") && told.len() == 3, "{end:?} {told:?}");
        let (end, told) = asked("void\nbox 10 at 0,0,0\nshot 1s 50mm on box ev -5", "look FILM --size 32 --spp .25 -o PICTURE");
        let at = |what: &str| told.iter().position(|t| t.starts_with(what));
        assert!(end == Ok(End::Good) && at("remark ! shot 1: ev -5") == Some(0) && at("file box.png") < at("line ") && at("line ") == Some(told.len() - 1), "{end:?} {told:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
