//! How long films are to a language model that reads and writes them: tokens
//! as cl100k_base counts them, with its public vocabulary read from a file.

mod pieces;
mod vocabulary;

pub use vocabulary::Vocabulary;

use crate::args::{read, Args};

pub fn tokens(args: &Args) -> Result<(), String> {
    let file = args.get("vocabulary");
    let vocabulary = Vocabulary::read(&read(file)?).map_err(|e| format!("{file}: {e}"))?;
    let mut all = 0;
    for f in &args.files {
        let n = vocabulary.count(&read(f)?);
        say!("{n:7}  {f}");
        all += n;
    }
    if args.files.len() > 1 {
        say!("{all:7}  all {}", args.files.len());
    }
    Ok(())
}
