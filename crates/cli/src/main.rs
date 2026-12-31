//! `em`: render, inspect and measure films written in Emulsion.

/// Print a line. A reader that has stopped listening is not an error.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

mod args;
mod bench;
mod card;
mod check;
mod clock;
mod commands;
mod effort;
mod encode;
mod example;
mod film;
mod flight;
mod help;
mod light;
mod making;
mod memory;
mod metering;
mod page;
mod phrase;
mod plain;
mod report;
mod save;
mod sheet;
mod sound;
mod take;
mod truth;
mod window;
mod source;
mod words;

use args::Args;
use em_base::simd::{fits, BUILT_FOR};

/// Room for what calls itself, as deep as things are put into one another in a
/// film. The first thread of a program has less on some systems than on others.
const STACK: usize = 32 << 20;

/// Said by hand and in one piece: to put a text together takes steps that an old
/// processor may not know.
const TOO_OLD: &[u8] = b"this em needs a processor with AVX2 and FMA, which this one lacks: build it here with RUSTFLAGS=\"-C target-cpu=native\"\n";

fn main() {
    if !fits() {
        let _ = std::io::Write::write_all(&mut std::io::stderr(), TOO_OLD);
        std::process::exit(1);
    }
    let done = std::thread::Builder::new().stack_size(STACK).spawn(all).map_err(|e| e.to_string()).and_then(|t| t.join().expect("ends by itself"));
    if let Err(e) = done {
        // Without a message what is wrong has been said already.
        if !e.is_empty() {
            eprintln!("{e}");
        }
        std::process::exit(1);
    }
}

/// Memory that a picture needs is asked for once and kept: an allocator that has
/// seen a large block come and go stops handing every one of them back to the
/// system, which would clear it again each time.
fn keep_memory() {
    for size in [31 << 20, 16 << 20] {
        drop(std::hint::black_box(Vec::<u8>::with_capacity(size)));
    }
}

#[inline(never)]
fn all() -> Result<(), String> {
    keep_memory();
    let mut words = std::env::args().skip(1).peekable();
    if words.peek().is_some_and(|w| ["--version", "-V", "version"].contains(&w.as_str())) {
        // Ready-built ones say what they were made of.
        let commit = option_env!("EM_COMMIT").and_then(|c| c.get(..7)).map_or(String::new(), |c| format!(" of commit {c}"));
        say!("em {}{commit}, built for {}", env!("CARGO_PKG_VERSION"), BUILT_FOR.0);
        return Ok(());
    }
    Args::parse(words).and_then(run)
}

fn run(args: Args) -> Result<(), String> {
    if !BUILT_FOR.1 && args.command.option("spp").is_some() {
        eprintln!("this em is built for {}, which makes it about half as fast: use a ready-built one, or RUSTFLAGS=\"-C target-cpu=native\"", BUILT_FOR.0);
    }
    let env = std::env::var("EM_THREADS").ok().and_then(|v| v.parse().ok());
    em_base::par::set_threads(args.num("threads").or(env).unwrap_or(0.0) as usize);
    (args.command.run)(&args)
}
