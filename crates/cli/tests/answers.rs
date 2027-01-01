//! What other programs rely on: the number `em` ends with, and the names in its JSON.

mod program;

use program::{em, said};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Output, Stdio};

/// Films of every kind, in a folder for one test.
fn films(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("em-answers-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in [("good.em", "mug on table\nshot 1s"), ("found.em", "ball 2 at 0\nball 2 at 1\nshot 1s"), ("bad.em", "mug\n  ball )\nshot 1s")] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

fn run(dir: &PathBuf, line: &str) -> Output {
    em().current_dir(dir).env("EM_THREADS", "2").args(line.split(' ')).output().expect("it starts")
}

const ENDS: [(&str, i32, &str); 13] = [
    ("check good.em", 0, "good"),
    ("check bad.em", 1, "film"),
    ("check none.em", 2, "command"),
    ("check good.em --shot 7", 2, "command"),
    ("check found.em", 3, "found"),
    ("look good.em --size 48 --plain -o a.png", 0, "good"),
    ("look bad.em", 1, "film"),
    ("save good.em a.stl", 0, "good"),
    ("save good.em a.doc", 2, "command"),
    ("words mug white", 0, "good"),
    ("words mug coffe zzzz", 1, "unknown"),
    ("words --nonsense", 2, "command"),
    ("render bad.em", 1, "film"),
];

#[test]
fn the_end_tells_what_was_wrong() {
    let dir = films("ends");
    for (line, code, word) in ENDS {
        let plain = run(&dir, line);
        assert_eq!(plain.status.code(), Some(code), "em {line}: {plain:?}");
        let json = run(&dir, &format!("{line} --json"));
        let text = String::from_utf8(json.stdout).unwrap();
        assert_eq!(json.status.code(), Some(code), "em {line} --json: {text}");
        assert!(text.starts_with(&format!("{{\"end\":\"{word}\"")) && text.ends_with("}\n") && text.lines().count() == 1, "em {line} --json: {text}");
        assert_eq!(text.contains("\"errors\":"), word == "film" || word == "command", "{text}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Whoever writes a program for the answers goes by that page.
#[test]
fn every_name_in_an_answer_is_explained() {
    let dir = films("names");
    let page = said(&["help", "json"]).1;
    let explained: Vec<&str> = page.split(|c: char| !c.is_alphabetic()).collect();
    let more = ["--version", "words", "words white oak", "save good.em a.step", "save good.em a.svg --cut 10", "look good.em --size 48 --from front -o a.png", "check good.em --make"];
    for line in ENDS.iter().map(|e| e.0).chain(more) {
        let text = String::from_utf8(run(&dir, &format!("{line} --json")).stdout).unwrap();
        // A quote within a text has a stroke before it.
        assert!(text.starts_with("{\"end\":"), "em {line} --json: {text}");
        let names = text.split("\":").filter_map(|before| before.rsplit('"').next()).filter(|n| n.chars().all(|c| c.is_ascii_lowercase()));
        let missing: Vec<&str> = names.filter(|n| !explained.contains(n)).collect();
        assert!(missing.is_empty(), "em {line} --json has {missing:?}: {text}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nobody_has_to_listen() {
    let dir = films("deaf");
    for (line, code) in [("check bad.em", 1), ("check none.em", 2), ("check found.em", 3), ("look good.em --size 48 -o a.png", 0)] {
        let mut child = em().current_dir(&dir).env("EM_THREADS", "2").args(line.split(' ')).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        drop((child.stdout.take(), child.stderr.take()));
        assert_eq!(child.wait().unwrap().code(), Some(code), "em {line}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// As a client by the Model Context Protocol has it, in its revision of July 2026 and with
/// the greeting of those before.
#[test]
fn a_server_answers_until_its_input_ends() {
    let dir = films("server");
    let mut server = em().arg("mcp").arg(&dir).env("EM_THREADS", "2").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut to, mut from) = (server.stdin.take().unwrap(), BufReader::new(server.stdout.take().unwrap()));
    let meta = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;
    let call = |tool: &str, args: &str| format!(r#""method":"tools/call","params":{{{meta},"name":"{tool}","arguments":{{{args}}}}}"#);
    let asked = [
        (r#""method":"tools/list""#.to_string(), "-32602"),
        (format!(r#""method":"server/discover","params":{{{meta}}}"#), r#""supportedVersions":["2026-07-28"]"#),
        (format!(r#""method":"tools/list","params":{{{meta}}}"#), r#""name":"look""#),
        (call("look", r#""film":"new.em","text":"mug red on table\nshot 1s","size":48"#), r#""type":"image","data":"iVBOR"#),
        (call("look", r#""film":"new.em","old":"red","new":"blue","size":48"#), "blue"),
        (call("look", r#""film":"new.em","undo":true,"size":48"#), "red"),
        (call("check", r#""film":"new.em","old":"red","new":"blue""#), "blue stoneware"),
        (call("check", r#""film":"new.em","old":"blue","new":"blue )""#), "new.em is as it was"),
        (call("check", r#""film":"new.em","undo":true"#), "red stoneware"),
        (call("check", r#""film":"good.em","text":"ball 3\nshot 1s""#), "was not written here"),
        (call("check", r#""film":"../good.em""#), r#""isError":true"#),
        (call("help", r#""about":"mug""#), "A mug"),
        (call("help", r#""about":"physics""#), "physics"),
        (call("save", r#""film":"new.em","out":"new.stl""#), "triangles"),
        (call("dance", ""), "Unknown tool: dance"),
        (r#""method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}"#.into(), r#""protocolVersion":"2025-06-18""#),
        (r#""method":"ping""#.into(), r#""result":{}"#),
    ];
    for (i, (request, says)) in asked.iter().enumerate() {
        writeln!(to, r#"{{"jsonrpc":"2.0","id":{i},{request}}}"#).unwrap();
        let mut answer = String::new();
        from.read_line(&mut answer).unwrap();
        assert!(answer.starts_with(&format!(r#"{{"jsonrpc":"2.0","id":{i},"#)) && answer.contains(says), "{request}: {answer}");
    }
    drop(to);
    assert!(server.wait().unwrap().success());
    assert_eq!(std::fs::read_to_string(dir.join("new.em")).unwrap(), "mug red on table\nshot 1s");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn must_rules_check_exit_code_and_leave_picture_unchanged() {
    let dir = films("must");
    let base = "table walnut\n  mug red at -10,0\n  vase blue at 10,0\nshot 1s 50mm f8 on mug still\n";
    let kept = format!("{base}must mug on table\nmust gap mug vase > 2cm\nmust see mug > 20%\n");
    let broken = format!("{base}must mug on table\nmust gap mug vase > 50cm\n");
    std::fs::write(dir.join("base.em"), base).unwrap();
    std::fs::write(dir.join("kept.em"), &kept).unwrap();
    std::fs::write(dir.join("broken.em"), &broken).unwrap();

    // Kept rules exit 0 and cost one word ("kept").
    let out = run(&dir, "check kept.em");
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("\n  kept\nok\n"), "{text}");

    // Broken rule reports what is the case instead and exits 3.
    let out = run(&dir, "check broken.em");
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(3), "{text}");
    assert!(text.contains("! must gap mug vase > 50 cm: gap is ") && text.contains("\n  1/2\n1 problem\n"), "{text}");

    // --json keys stay documented and exit 3 on broken rules.
    let out = run(&dir, "check broken.em --json");
    let json = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(3), "{json}");
    assert!(json.starts_with(r#"{"end":"found""#) && json.contains(r#""kept":1"#), "{json}");

    // Rendered picture is byte-identical with and without `must` rules.
    assert_eq!(run(&dir, "look base.em --quick --size 160x90 -o base.png").status.code(), Some(0));
    assert_eq!(run(&dir, "look kept.em --quick --size 160x90 -o kept.png").status.code(), Some(0));
    assert_eq!(std::fs::read(dir.join("base.png")).unwrap(), std::fs::read(dir.join("kept.png")).unwrap());
    std::fs::remove_dir_all(dir).unwrap();
}
