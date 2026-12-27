//! `evals`: how good Emulsion is, in numbers that anybody can work out again.
//! What is measured, why, and how to run it stands in `evals/README.md`.

/// Print a line; whoever reads us may stop early, as `head` does.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

mod args;
mod blind;
mod json;

use args::{Command, Opt};

const COMMANDS: &[Command] = &[
    Command {
        name: "mix",
        options: &[
            Opt { name: "photos", value: "DIR", needed: true },
            Opt { name: "key", value: "FILE", needed: true },
            Opt { name: "out", value: "DIR", needed: true },
            Opt { name: "seed", value: "N", needed: false },
            Opt { name: "photos-count", value: "N", needed: false },
        ],
        files: &["PICTURE..."],
        does: "lay renders and as many photographs side by side under neutral names, for a judge",
        run: blind::mix,
    },
    Command {
        name: "score",
        options: &[],
        files: &["KEY", "VERDICT..."],
        does: "how well judges told them apart; judges who saw other sets follow with their own KEY",
        run: blind::score,
    },
];

fn main() {
    if let Err(e) = args::run(COMMANDS, std::env::args().skip(1)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
