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
mod brief;
mod damaged;
mod duel;
mod json;
mod tokens;

use args::{Command, Opt};

/// Of the evals beside other programs: where all goes that they leave, and what
/// runs a program in a sealed box.
const OUT: Opt = Opt { name: "out", value: "DIR", needed: true };
const BOX: Opt = Opt { name: "box", value: "FILE", needed: false };

const SEED: Opt = Opt { name: "seed", value: "N", needed: false };

const COMMANDS: &[Command] = &[
    Command {
        name: "mix",
        options: &[
            Opt { name: "photos", value: "DIR", needed: true },
            Opt { name: "key", value: "FILE", needed: true },
            Opt { name: "out", value: "DIR", needed: true },
            SEED,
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
    Command {
        name: "brief",
        options: &[],
        files: &["BRIEF.md", "FILM.em"],
        does: "whether a film does what its brief asks for, line by line",
        run: brief::brief,
    },
    Command {
        name: "tokens",
        options: &[Opt { name: "vocabulary", value: "FILE", needed: true }],
        files: &["FILM.em..."],
        does: "how long films are to a language model, as cl100k_base counts",
        run: tokens::tokens,
    },
    Command {
        name: "damaged",
        options: &[OUT, SEED, Opt { name: "em", value: "FILE", needed: false }, Opt { name: "seconds", value: "N", needed: false }, Opt { name: "megabytes", value: "N", needed: false }],
        files: &["N", "FILM.em..."],
        does: "whether em stands N films that are cut, doubled and mixed up; those it does not stay in DIR",
        run: damaged::damaged,
    },
    Command {
        name: "plan",
        options: &[OUT, BOX],
        files: &["PLAN.json..."],
        does: "whether we and Jolteon show the same scene when both write it from one plan",
        run: duel::plan,
    },
    Command {
        name: "time",
        options: &[OUT, BOX, Opt { name: "rounds", value: "N", needed: false }],
        files: &["PLAN.json..."],
        does: "what both take for a first look and for a final picture of equal error",
        run: duel::time,
    },
    Command {
        name: "faults",
        options: &[OUT, BOX, Opt { name: "vocabulary", value: "FILE", needed: true }, SEED],
        files: &["PLAN.json..."],
        does: "whether the checks of both tell mistakes that were planted in their scenes",
        run: duel::faults,
    },
    Command { name: "board", options: &[], files: &["DIR"], does: "who is ahead in what, by the measurements in DIR, what we lose first", run: duel::board },
];

fn main() {
    let threads = std::env::var("EM_THREADS").ok().and_then(|v| v.parse().ok());
    em_base::par::set_threads(threads.unwrap_or(0));
    if let Err(e) = args::run(COMMANDS, std::env::args().skip(1)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use crate::json::Json;

    #[test]
    fn every_result_has_a_date_a_commit_and_an_eval() {
        for line in include_str!("../../../evals/results.jsonl").lines() {
            let result = Json::read(line).unwrap_or_else(|e| panic!("{e}: {line}"));
            let has = |k: &&str| result.get(k).and_then(Json::text).is_some_and(|t| !t.is_empty());
            assert!(["date", "commit", "eval"].iter().all(|k| has(k)), "{line}");
        }
    }
}
