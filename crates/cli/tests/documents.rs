//! What the documents show works as it is written there: every block of code is
//! a film that `em check` finds nothing wrong with, and what they say to type
//! are commands and options that there are.

mod program;

use program::said as em;
use std::path::Path;

const DOCUMENTS: [(&str, &str); 10] = [
    ("README.md", include_str!("../../../README.md")),
    ("docs/START.md", include_str!("../../../docs/START.md")),
    ("docs/HOW.md", include_str!("../../../docs/HOW.md")),
    ("docs/LANGUAGE.md", include_str!("../../../docs/LANGUAGE.md")),
    ("skills/bask/SKILL.md", include_str!("../../../skills/bask/SKILL.md")),
    ("skills/bask/references/recipes.md", include_str!("../../../skills/bask/references/recipes.md")),
    ("skills/bask/references/filmed.md", include_str!("../../../skills/bask/references/filmed.md")),
    ("skills/bask/references/render.md", include_str!("../../../skills/bask/references/render.md")),
    ("skills/bask/references/install.md", include_str!("../../../skills/bask/references/install.md")),
    ("llms.txt", include_str!("../../../llms.txt")),
];

/// The blocks of a document, each with the word behind the marks that open it.
fn blocks(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split("```").skip(1).step_by(2).map(|b| b.split_once('\n').expect("a block of lines"))
}

/// A block is a film unless it says that it is something else.
#[test]
fn every_block_of_code_is_a_film() {
    let films: Vec<_> = DOCUMENTS.iter().flat_map(|(name, text)| blocks(text).map(move |b| (name, b))).filter(|(_, b)| !["sh", "text"].contains(&b.0)).collect();
    assert!(films.len() > 5 && films.iter().all(|(_, b)| b.0.is_empty()), "{films:?}");
    std::thread::scope(|s| {
        for (i, (name, (_, film))) in films.into_iter().enumerate() {
            s.spawn(move || {
                let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("document-{i}.em"));
                std::fs::write(&file, film).expect("a place for files");
                let (fine, said) = em(&["check", &file.to_string_lossy()]);
                assert!(fine && said.trim_end().ends_with("\nok"), "in {name}:\n{film}\n{said}");
            });
        }
    });
}

/// The skill is a few lines and links to the rest, which nobody would find otherwise.
#[test]
fn the_skill_names_all_its_files() {
    let text = |name: &str| DOCUMENTS.iter().find(|d| d.0 == name).expect("a document").1;
    for (name, _) in DOCUMENTS.iter().filter(|d| d.0.starts_with("skills/bask/references/")) {
        let link = format!("]({})", &name["skills/bask/".len()..]);
        assert!(text("skills/bask/SKILL.md").contains(&link), "no link {link}");
    }
}

/// The words of every call of the program in a text, up to where the code or the
/// line ends. It begins one, or stands behind a colon or the folder it is in.
fn calls(text: &str) -> Vec<Vec<&str>> {
    let mut all = vec![];
    for code in text.lines().flat_map(|l| l.split('`')) {
        let begins = |i: &usize| *i == 0 || code[..*i].ends_with(": ") || code[..*i].ends_with('/');
        let places = code.match_indices("em ").map(|(i, _)| i).filter(begins);
        all.extend(places.map(|i| code[i + 3..].split_whitespace().collect::<Vec<_>>()).filter(|words| !words.is_empty()));
    }
    all
}

#[test]
fn what_one_shall_type_is_understood() {
    let mut seen = 0;
    for (name, text) in DOCUMENTS {
        for call in calls(text) {
            if call == ["--version"] {
                assert!(em(&call).0, "in {name}: em --version");
                continue;
            }
            let (known, about) = em(&["help", call[0]]);
            assert!(known, "in {name}: em {} is no command: {about}", call.join(" "));
            for option in call.iter().filter(|w| w.starts_with('-') && w.len() > 1) {
                assert!(about.contains(&format!(" {option} ")), "in {name}: em {} has no {option}", call[0]);
            }
            // These only print something.
            if ["card", "words", "example"].contains(&call[0]) {
                let args: Vec<&str> = call.iter().take_while(|w| **w != ">").copied().collect();
                let (fine, said) = em(&args);
                assert!(fine, "in {name}: em {}: {said}", args.join(" "));
            }
            seen += 1;
        }
    }
    assert!(seen > 20, "only {seen} calls found");
}
