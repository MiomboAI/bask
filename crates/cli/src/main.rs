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
mod film;
mod help;
mod light;
mod metering;
mod phrase;
mod report;
mod sheet;
mod sound;
mod take;
mod truth;
mod window;
mod source;
mod words;

use args::Args;

fn main() {
    let done = Args::parse(std::env::args().skip(1)).and_then(run);
    if let Err(e) = done {
        // Without a message what is wrong has been said already.
        if !e.is_empty() {
            eprintln!("{e}");
        }
        std::process::exit(1);
    }
}

fn run(args: Args) -> Result<(), String> {
    let env = std::env::var("EM_THREADS").ok().and_then(|v| v.parse().ok());
    em_base::par::set_threads(args.num("threads").or(env).unwrap_or(0.0) as usize);
    (args.command.run)(&args)
}
