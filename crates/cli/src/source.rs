//! The film a command works on, and what is wrong with it.

use crate::answer::Wrong;
use crate::args::Args;
use em_lang::{mend, Error, Film};

pub struct Source {
    file: String,
    pub text: String,
    pub film: Film,
}

impl Source {
    pub fn open(args: &Args) -> Result<Source, Wrong> {
        let text = args.source()?;
        let film = Film::compile(&text).map_err(|e| Wrong::film(args.file(), mend(&text, e)))?;
        if film.is_blank() {
            let told = format!("{}: there is nothing in it to be filmed; say what there is and for how long, as in 'mug' and, on a line of its own, 'shot 4s'", args.file());
            return Err(Wrong::Film { told, errors: vec![] });
        }
        Ok(Source { file: args.file().into(), text, film })
    }

    #[cfg(test)]
    pub fn of(text: &str) -> Source {
        Source { file: "film.em".into(), text: text.into(), film: Film::compile(text).unwrap_or_else(|e| panic!("{}", Wrong::film("film.em", e))) }
    }

    /// The shots asked for: one, or all.
    pub fn shots(&self, args: &Args) -> Result<Vec<usize>, String> {
        let all = self.film.shots.len();
        match args.num("shot").map(|n| n as usize) {
            Some(n) if (1..=all).contains(&n) => Ok(vec![n - 1]),
            Some(n) if all == 1 => Err(format!("{}: there is no shot {n}, only one", self.file)),
            Some(n) => Err(format!("{}: there is no shot {n}, only 1 to {all}", self.file)),
            None => Ok((0..all).collect()),
        }
    }

    /// Something stopped one shot: say everything that is wrong with the
    /// film, so that it can be put right in one go.
    pub fn report(&self, errors: Vec<Error>) -> Wrong {
        let all = self.film.proofread();
        Wrong::film(&self.file, mend(&self.text, if all.is_empty() { errors } else { all }))
    }

    /// Report errors already gathered by proofreading the whole film.
    pub fn report_mended(&self, errors: Vec<Error>) -> Wrong {
        Wrong::film(&self.file, mend(&self.text, errors))
    }
}
