//! What becomes of films with faults in them: `em check` says what is wrong,
//! however wrong it is, and what it is content with can be seen. Neither breaks
//! off, runs without end or fills the machine.

mod damage;
mod trial;

use crate::args::{read, Args};
use em_base::par;
use std::fs;
use std::path::{Path, PathBuf};
use trial::{trial, End, Limits};

/// What the check of a film may take unless told otherwise.
const SECONDS: usize = 60;
const MEGABYTES: usize = 6000;
/// A look may take so many times as long: a landscape has to grow for it.
const LOOK: usize = 5;

pub fn damaged(args: &Args) -> Result<(), String> {
    let (n, films) = args.files.split_first().expect("the table asks for them");
    let n: usize = n.parse().map_err(|_| format!("damaged takes a number of films first, not {n}"))?;
    let texts = films.iter().map(|f| read(f)).collect::<Result<Vec<_>, _>>()?;
    let limits = Limits { seconds: args.number("seconds", SECONDS)?, megabytes: args.number("megabytes", MEGABYTES)? };
    let (seed, out, em) = (args.number("seed", 1)?, PathBuf::from(args.get("out")), program(args)?);
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let ends = par::map(n, |k| {
        let (from, text) = damage::damaged(&texts, seed as u32, k as u32);
        let film = out.join(format!("damaged-{seed}-{k}.em"));
        let end = one(&em, &film, &text, limits)?;
        if !matches!(end, End::Content | End::Told) {
            say!("{}, from {}: {end:?}", film.display(), films[from]);
        }
        Ok(end)
    });
    let ends = ends.into_iter().collect::<Result<Vec<_>, String>>()?;
    let count = |e: End| ends.iter().filter(|x| **x == e).count();
    let bad = [End::Broken, End::Endless, End::Full, End::Killed].map(count);
    say!("{n} damaged films: {} told what is wrong, {} content; {} broke off, {} took over {} s or {} for a look, {} over {} MB, {} the system ended for others", count(End::Told), count(End::Content), bad[0], bad[1], limits.seconds, LOOK * limits.seconds, bad[2], limits.megabytes, bad[3]);
    if bad == [0; 4] { Ok(()) } else { Err(format!("the films that did are in {}", out.display())) }
}

/// Check one film, and take a very small look at it if nothing was wrong. It
/// stays where it is if either went wrong, with what was said.
fn one(em: &Path, film: &Path, text: &str, limits: Limits) -> Result<End, String> {
    let (said, seen) = (film.with_extension("txt"), film.with_extension("png"));
    fs::write(film, text).map_err(|e| format!("{}: {e}", film.display()))?;
    let run = |limits: Limits, of: &str, more: &[&str]| trial(&[&[&*em.to_string_lossy(), of, &*film.to_string_lossy()], more].concat(), &said, limits);
    let mut end = run(limits, "check", &[])?;
    if end == End::Content {
        let limits = Limits { seconds: LOOK * limits.seconds, ..limits };
        end = run(limits, "look", &["--size", "64", "--spp", "1", "-o", &seen.to_string_lossy()])?;
    }
    if let End::Content | End::Told = end {
        for f in [film, &said, &seen].into_iter().filter(|f| f.exists()) {
            fs::remove_file(f).map_err(|e| format!("{}: {e}", f.display()))?;
        }
    }
    Ok(end)
}

/// The program that was named, or else the one beside this.
fn program(args: &Args) -> Result<PathBuf, String> {
    let beside = || std::env::current_exe().map(|me| me.with_file_name("em")).map_err(|e| e.to_string());
    let em = args.maybe("em").map_or_else(beside, |f| Ok(f.into()))?;
    if em.exists() { Ok(em) } else { Err(format!("there is no {}: cargo build --release, or name one with --em", em.display())) }
}
