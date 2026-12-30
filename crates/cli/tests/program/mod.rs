//! The program, called as anybody would.

use std::process::Command;

pub fn em() -> Command {
    Command::new(env!("CARGO_BIN_EXE_em"))
}

/// What it says, and whether it was content.
pub fn said(args: &[&str]) -> (bool, String) {
    let out = em().args(args).output().expect("it starts");
    (out.status.success(), String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned())
}
