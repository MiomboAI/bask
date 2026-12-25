//! The film a command works on, and what is wrong with it.

use crate::args::Args;
use em_lang::{Error, Film};

pub struct Source {
    file: String,
    pub film: Film,
}

impl Source {
    pub fn open(args: &Args) -> Result<Source, String> {
        let film = Film::compile(&args.source()?).map_err(|e| list(&args.file, &e))?;
        Ok(Source { file: args.file.clone(), film })
    }

    /// The shots asked for: one, or all.
    pub fn shots(&self, args: &Args) -> Vec<usize> {
        let all = self.film.shots.len();
        match args.num("shot") {
            Some(n) => vec![(n as usize).clamp(1, all) - 1],
            None => (0..all).collect(),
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
