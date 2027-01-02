//! `em`: render, inspect and measure films written in Bask.

mod answer;
mod args;
mod bench;
mod card;
mod check;
mod clock;
mod commands;
mod describe;
mod effort;
mod encode;
mod example;
mod film;
mod flight;
mod help;
mod json;
mod light;
mod making;
mod mcp;
mod memory;
mod metering;
mod page;
mod phrase;
mod plain;
mod reader;
mod report;
mod save;
mod share;
mod sheet;
mod sound;
mod take;
mod truth;
mod window;
mod source;
mod words;

use answer::{ended, Answer, End, Told, Wrong};
use args::Args;
use em_base::simd::{fits, BUILT_FOR};
use json::Kept;
use std::io::Write;

/// Room for what calls itself, as deep as things are put into one another in a
/// film. The first thread of a program has less on some systems than on others.
const STACK: usize = 32 << 20;

/// Said by hand and in one piece: to put a text together takes steps that an old
/// processor may not know.
const TOO_OLD: &[u8] = b"this em needs a processor with AVX2 and FMA, which this one lacks: build it here with RUSTFLAGS=\"-C target-cpu=native\"\n";

fn main() {
    if !fits() {
        let _ = std::io::stderr().write_all(TOO_OLD);
        std::process::exit(2);
    }
    let done = std::thread::Builder::new().stack_size(STACK).spawn(all).map(|t| t.join().expect("ends by itself"));
    std::process::exit(done.unwrap_or_else(|e| {
        show(Told::Remark(&e.to_string()));
        2
    }));
}

/// Where all comes out that is told: what was asked for on one stream, the rest on the other.
fn show(told: Told) {
    // A reader that has stopped listening is not an error.
    let _ = match told {
        Told::Line(text) => writeln!(std::io::stdout(), "{text}"),
        Told::Remark(text) | Told::Progress(text) => writeln!(std::io::stderr(), "{text}"),
        // Whoever types a command knows where its files go, and reads the rest in the lines.
        Told::File(_) | Told::Fact(..) | Told::Item(..) => Ok(()),
    };
}

/// Memory that a picture needs is asked for once and kept: an allocator that has
/// seen a large block come and go stops handing every one of them back to the
/// system, which would clear it again each time.
fn keep_memory() {
    for size in [31 << 20, 16 << 20] {
        drop(std::hint::black_box(Vec::<u8>::with_capacity(size)));
    }
}

/// Do what was asked for and show it, and give back the number that says how it ended.
#[inline(never)]
fn all() -> i32 {
    keep_memory();
    let words: Vec<String> = std::env::args().skip(1).collect();
    // Whoever wants JSON gets it even if nothing else on the line is understood.
    let end = if words.iter().any(|w| w == "--json") {
        let kept = Kept::default();
        let end = asked(words, &Answer::to(&|told| if let Told::Progress(_) = told { show(told) } else { kept.keep(told) }));
        show(Told::Line(&kept.whole(&end).to_string()));
        end
    } else {
        let end = asked(words, &Answer::to(&show));
        if let Err(e) = &end {
            show(Told::Remark(&e.to_string()));
        }
        end
    };
    ended(&end).0
}

fn asked(words: Vec<String>, answer: &Answer) -> Result<End, Wrong> {
    if words.first().is_some_and(|w| ["--version", "-V", "version"].contains(&w.as_str())) {
        // Ready-built ones say what they were made of.
        let commit = option_env!("EM_COMMIT").and_then(|c| c.get(..7)).map_or(String::new(), |c| format!(" of commit {c}"));
        let version = format!("em {}{commit}, built for {}", env!("CARGO_PKG_VERSION"), BUILT_FOR.0);
        answer.line(&version);
        answer.fact("version", version);
        return Ok(End::Good);
    }
    run(&Args::parse(words.into_iter())?, answer)
}

fn run(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    if !BUILT_FOR.1 && args.command.option("spp").is_some() {
        answer.remark(format!("this em is built for {}, which makes it about half as fast: use a ready-built one, or RUSTFLAGS=\"-C target-cpu=native\"", BUILT_FOR.0));
    }
    let env = std::env::var("EM_THREADS").ok().and_then(|v| v.parse().ok());
    em_base::par::set_threads(args.num("threads").or(env).unwrap_or(0.0) as usize);
    (args.command.run)(args, answer)
}
