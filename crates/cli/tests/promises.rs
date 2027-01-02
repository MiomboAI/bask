//! What must stay as it is: how much there is to read, how large the program is,
//! what a first picture takes, that a film can reach nothing but itself, and that
//! commands answer without printing.

mod program;
#[path = "../../evals/src/tokens/pieces.rs"]
mod pieces;

use program::{em, said};
use std::path::{Path, PathBuf};

/// How many tokens a text is to a language model, or a few more: cl100k_base, whose
/// vocabulary is not here, takes on average less than one for every five letters of a
/// piece. For the texts below this comes out 2 to 10 % too high.
fn tokens(text: &str) -> usize {
    pieces::pieces(text).map(|p| p.chars().filter(|c| c.is_alphabetic()).count().div_ceil(5).max(1)).sum()
}

/// Whoever makes a film pays for every word that has to be read before.
#[test]
fn what_an_agent_reads_is_short() {
    let page = |args: &[&str]| {
        let (fine, text) = said(args);
        assert!(fine, "em {}: {text}", args.join(" "));
        text
    };
    let (first, help) = (page(&["card"]), page(&["help"]));
    let topics = include_str!("../../../docs/LANGUAGE.md").split("\n## ").skip(1).map(|p| p.lines().next().unwrap_or_default());
    let commands = help.lines().filter_map(|l| l.strip_prefix("  em ")?.split(' ').next());
    let tools: String = include_str!("../src/mcp/tools.json").lines().map(str::trim).collect();
    let tools = tools.replace("\": ", "\":").replace(", \"", ",\"");
    let texts = [
        // Every agent pays for the first; the others are read when their step comes.
        ("the skill".to_string(), 280, include_str!("../../../skills/bask/SKILL.md").to_string()),
        ("the skill's recipes".into(), 540, include_str!("../../../skills/bask/references/recipes.md").into()),
        ("the skill on looks".into(), 270, include_str!("../../../skills/bask/references/filmed.md").into()),
        ("the skill on rendering".into(), 290, include_str!("../../../skills/bask/references/render.md").into()),
        ("the skill on installing".into(), 90, include_str!("../../../skills/bask/references/install.md").into()),
        ("llms.txt".into(), 450, include_str!("../../../llms.txt").into()),
        ("em card".into(), 1400, first),
        ("em words".into(), 1100, page(&["words"])),
        ("em help".into(), 330, help.clone()),
        // Signs close together are more than is told here, and come out a sixth too high: these are 600.
        ("the tools of em mcp".into(), 705, tools),
    ];
    let topics = topics.map(|t| (format!("em card {t}"), 1600, page(&["card", t])));
    // Two kinds of pictures come from `look`, with light and without.
    let commands = commands.map(|c| (format!("em help {c}"), if c == "look" { 380 } else { 320 }, page(&["help", c])));
    let all: Vec<_> = texts.into_iter().chain(topics).chain(commands).collect();
    assert!(all.len() > 15, "only {} texts", all.len());
    let long: Vec<_> = all.iter().map(|(what, most, text)| (what, most, tokens(text))).filter(|(_, most, n)| n > most).collect();
    assert!(long.is_empty(), "longer than they may be, and how long: {long:?}");
}

/// Bytes of a program for Linux without what only a debugger reads.
fn loaded(program: &[u8]) -> Option<u64> {
    let number = |at: usize, bytes: usize| Some(program.get(at..at + bytes)?.iter().rev().fold(0u64, |n, b| n << 8 | *b as u64));
    if !program.starts_with(b"\x7fELF\x02\x01") {
        return None;
    }
    let (table, entry, count) = (number(0x20, 8)?, number(0x36, 2)?, number(0x38, 2)?);
    let parts = (0..count).map(|i| (table + i * entry) as usize).filter(|at| number(*at, 4) == Some(1));
    parts.map(|at| number(at + 0x20, 8)).sum()
}

/// If there is a finished one, beside that of the tests. One that is older than theirs
/// was made of something else.
#[test]
fn the_finished_program_is_small() {
    let own = Path::new(env!("CARGO_BIN_EXE_em"));
    let finished = own.ancestors().nth(2).expect("a folder for all").join("release/em");
    let made = |program: &Path| std::fs::metadata(program).and_then(|m| m.modified()).ok();
    if made(&finished) < made(own) {
        return;
    }
    let Some(size) = std::fs::read(finished).ok().and_then(|p| loaded(&p)) else { return };
    assert!((1_000_000..12_000_000).contains(&size), "{size} bytes");
}

/// A mug of coffee on a table, small and quick.
#[cfg(target_os = "linux")]
#[test]
fn a_first_picture_takes_little_memory() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes");
    let picture = Path::new(env!("CARGO_TARGET_TMPDIR")).join("first.png");
    let args = ["look", "coffee.em", "--size", "320", "--spp", ".25", "--threads", "2", "-o"];
    let mut look = em().args(args).arg(picture).current_dir(folder).stdout(std::process::Stdio::null()).spawn().expect("it starts");
    // The system tells the most it had so far, as long as it runs.
    let (told, mut most) = (format!("/proc/{}/status", look.id()), 0);
    while look.try_wait().expect("it can be asked").is_none() {
        let status = std::fs::read_to_string(&told).unwrap_or_default();
        let peak = status.lines().find_map(|l| l.strip_prefix("VmHWM:")?.trim().strip_suffix(" kB")?.parse().ok());
        most = most.max(peak.unwrap_or(0u64));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!((20_000..330_000).contains(&most), "{most} kB");
}

/// Whoever asks from within the program could not give back what a command has printed.
#[test]
fn only_the_first_file_prints() {
    let prints = |text: &str| ["print!(", "println!(", "stdout()", "stderr()"].iter().any(|p| text.contains(p));
    let all = code(vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")]);
    let print: Vec<_> = all.iter().filter(|(_, text)| prints(text)).map(|(file, _)| file.file_name().expect("a file")).collect();
    assert_eq!(print, ["main.rs"]);
}

/// Films come from anywhere. No crate below the programs opens a file or a
/// connection, starts a program or asks for the time, so no film can have it do so.
#[test]
fn a_film_reaches_nothing_but_itself() {
    const OUTSIDE: [&str; 6] = ["fs", "net", "process", "env", "os", "time"];
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let libraries = folder(&crates).into_iter().filter(|c| !c.ends_with("cli") && !c.ends_with("evals"));
    let all = code(libraries.map(|c| c.join("src")).collect());
    for (file, used) in &all {
        for path in used.split("std::").skip(1) {
            let path = path.split(|c: char| !(c.is_alphanumeric() || "_:{}*, \n".contains(c))).next().unwrap_or_default();
            let outside = path.split(|c: char| !(c.is_alphanumeric() || c == '_')).find(|w| OUTSIDE.contains(w));
            assert!(outside.is_none(), "{file:?} uses std::{path}");
        }
    }
    assert!(all.len() > 100, "only {} files found", all.len());
}

/// All files of code in some folders, each up to where its tests begin: those may measure
/// how long something takes, and print it.
fn code(mut places: Vec<PathBuf>) -> Vec<(PathBuf, String)> {
    let mut all = vec![];
    while let Some(place) = places.pop() {
        if place.is_dir() {
            places.extend(folder(&place));
        } else if place.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&place).unwrap_or_else(|e| panic!("{place:?}: {e}"));
            all.push((place, text.split("\n#[cfg(test)]\nmod ").next().unwrap_or_default().to_string()));
        }
    }
    all
}

fn folder(at: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(at).unwrap_or_else(|e| panic!("{at:?}: {e}")).map(|f| f.expect("readable").path()).collect()
}
