//! Emulsion beside Sculta and Jolteon: the same scenes for both, written from
//! one plan, and what each takes for the same picture. The rules stand in
//! `evals/duel/README.md`.

mod board;
mod faults;
mod gate;
mod ours;
mod picture;
mod plan;
mod plant;
mod runs;
mod shop;
mod theirs;
mod time;

pub use board::board;
pub use faults::faults;
pub use gate::plan;
pub use time::time;

#[cfg(test)]
mod tests {
    use super::{board::text, gate::texts, plan::Plan};
    use std::fs;
    use std::path::Path;

    #[test]
    fn what_is_published_is_what_was_measured() {
        let home = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals/duel");
        let read = |file: &Path| fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        assert_eq!(read(&home.join("BOARD.md")), text(&home.join("results")).unwrap(), "evals board evals/duel/results > evals/duel/BOARD.md");
        for name in ["studio3", "hall", "yard", "bench"] {
            let p = Plan::open(&home.join(format!("plans/{name}.json")).to_string_lossy()).unwrap();
            for (kind, text) in texts(&p) {
                assert!(read(&home.join(format!("scenes/{name}.{kind}"))) == text, "{name}.{kind} is not what the plan says: `evals plan` writes it");
            }
        }
    }
}
