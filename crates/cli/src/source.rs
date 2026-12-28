//! The film a command works on, and what is wrong with it.

use crate::args::Args;
use em_lang::{Error, Film};

pub struct Source {
    file: String,
    pub film: Film,
}

impl Source {
    pub fn open(args: &Args) -> Result<Source, String> {
        let film = Film::compile(&args.source()?).map_err(|e| list(args.file(), &e))?;
        if film.is_blank() {
            return Err(format!("{}: there is nothing in it to be filmed; say what there is and for how long, as in 'mug' and, on a line of its own, 'shot 4s'", args.file()));
        }
        Ok(Source { file: args.file().into(), film })
    }

    #[cfg(test)]
    pub fn of(text: &str) -> Source {
        Source { file: "film.em".into(), film: Film::compile(text).unwrap_or_else(|e| panic!("{}", list("film.em", &e))) }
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
    pub fn report(&self, errors: Vec<Error>) -> String {
        let all = self.film.proofread();
        list(&self.file, if all.is_empty() { &errors } else { &all })
    }
}

/// One error per line, each with its place.
pub fn list(file: &str, errors: &[Error]) -> String {
    errors.iter().map(|e| format!("{file}:{e}")).collect::<Vec<_>>().join("\n")
}
