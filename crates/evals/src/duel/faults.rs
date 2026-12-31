//! Row G: whether a tool tells what is wrong with a scene when it is asked in
//! the way that its own instructions advise.

use super::plan::Plan;
use super::plant::{planted, varied, Kind, KINDS};
use super::shop::Shop;
use super::theirs::{self, Setting};
use super::{ours, shop::SIZE};
use crate::args::{self, Args};
use crate::json::Json;
use crate::tokens::Vocabulary;
use std::fs;
use std::io::Write;
use std::path::Path;

/// Scenes with each kind of mistake, and scenes without any.
const EACH: usize = 4;
const CLEAN: usize = 12;

/// A scene with a mistake or none.
struct Trial {
    name: String,
    plan: Plan,
    kind: Option<Kind>,
    /// Things of which a warning may speak.
    names: Vec<String>,
}

/// What a tool said about one.
struct Said {
    warnings: Vec<String>,
    /// Whether any of its programs ended with an error, as a script would see.
    fails: bool,
    /// The whole report.
    text: String,
}

/// `evals faults`: plant them, ask both, write `faults.jsonl`.
pub fn faults(args: &Args) -> Result<(), String> {
    let shop = Shop::open(args)?;
    let words = Vocabulary::read(&args::read(args.get("vocabulary"))?)?;
    let seed = args.number("seed", 1)? as u32;
    let plans = args.files.iter().map(|f| Plan::open(f)).collect::<Result<Vec<_>, _>>()?;
    let file = shop.out.join("faults.jsonl");
    let mut out = fs::File::create(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    for t in trials(&plans, seed) {
        let dir = shop.out.join("faults").join(&t.name);
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut all = vec![("ours", "check", ask_ours(&shop, &dir, &t.plan)?)];
        for (profile, said) in ask_theirs(&shop, &dir, &t.plan)? {
            all.push(("theirs", profile, said));
        }
        for (side, way, said) in all {
            let told = t.kind.map(|k| said.warnings.iter().any(|w| speaks(w, k, &t.names)));
            let text = |v: &str| Json::Text(v.into());
            let line = [
                ("scene", text(&t.name)),
                ("kind", t.kind.map_or(Json::Null, |k| text(k.name()))),
                ("side", text(side)),
                ("way", text(way)),
                ("told", told.map_or(Json::Null, Json::Bool)),
                ("fails", Json::Bool(said.fails)),
                ("tokens", Json::Num(words.count(&said.text) as f64)),
                ("warnings", Json::List(said.warnings.iter().map(|w| text(w)).collect())),
            ];
            let line = Json::Object(line.map(|(k, v)| (k.to_string(), v)).into());
            writeln!(out, "{line}").map_err(|e| format!("{}: {e}", file.display()))?;
            let how = match told {
                Some(true) => "told",
                Some(false) => "NOT told",
                None if said.warnings.is_empty() => "nothing said",
                None => "FALSE ALARM",
            };
            eprintln!("{} {side} {way}: {how}{}", t.name, said.warnings.first().map_or(String::new(), |w| format!(" ({w})")));
        }
    }
    Ok(())
}

/// One line of `faults.jsonl`, as far as the board needs it.
pub struct Asked {
    pub side: String,
    pub way: String,
    /// None where there was nothing to tell.
    pub told: Option<bool>,
    pub warnings: usize,
    pub tokens: f64,
}

/// What was asked, a line for every scene and way; nothing if nothing was.
pub fn read(file: &Path) -> Result<Vec<Asked>, String> {
    let text = if file.exists() { args::read(&file.to_string_lossy())? } else { String::new() };
    let one = |line: &str| {
        let j = Json::read(line)?;
        let get = |k: &str| j.get(k).ok_or(format!("no {k} in {line}"));
        let text = |k: &str| Ok::<_, String>(get(k)?.text().unwrap_or_default().to_string());
        let told = if let Json::Bool(b) = get("told")? { Some(*b) } else { None };
        let warnings = get("warnings")?.list().map_or(0, <[Json]>::len);
        Ok(Asked { side: text("side")?, way: text("way")?, told, warnings, tokens: get("tokens")?.num().unwrap_or_default() })
    };
    text.lines().map(one).collect()
}

fn trials(plans: &[Plan], seed: u32) -> Vec<Trial> {
    // Every plan in turn, and nothing twice.
    let mut out = vec![];
    for n in 0..CLEAN {
        let p = &plans[n % plans.len()];
        out.push(Trial { name: format!("clean{}-{}", n + 1, p.name), plan: varied(p, seed + n as u32), kind: None, names: vec![] });
    }
    for (k, kind) in KINDS.into_iter().enumerate() {
        for n in 0..EACH {
            let p = &plans[(n + k) % plans.len()];
            let (plan, names) = planted(p, kind, seed + 100 * (k as u32 + 1) + n as u32);
            out.push(Trial { name: format!("{}{}-{}", kind.name(), n + 1, p.name), plan, kind: Some(kind), names });
        }
    }
    out
}

/// Does a warning speak of what was planted?
fn speaks(warning: &str, kind: Kind, names: &[String]) -> bool {
    let of = |name: &String| warning.split(|c: char| !c.is_alphanumeric()).any(|w| w == name);
    let mut words = kind.words().iter();
    let low = warning.to_lowercase();
    words.any(|w| low.contains(w)) || !matches!(kind, Kind::Dark | Kind::Burnt | Kind::Blurred) && names.iter().any(of)
}

/// The check and a sketch, as our SKILL.md advises.
fn ask_ours(shop: &Shop, dir: &Path, p: &Plan) -> Result<Said, String> {
    write(dir, "ours.em", &ours::film(p))?;
    let check = shop.run(dir, &line("em check ours.em"))?;
    let look = shop.run(dir, &line("em look ours.em --quick --size 640 -o ours.png"))?;
    let text = check.said + &look.said;
    let warnings = text.lines().filter(|l| l.starts_with('!')).map(String::from).collect();
    keep(dir, "ours.txt", Said { warnings, fails: !check.well || !look.well, text })
}

/// How strict Sculta is asked to be: as its SKILL.md advises, which lets small
/// parts be sunk in large ones, and as it is when nothing is said. On the board
/// that one counts which does better.
const PROFILES: [&str; 2] = ["visual", "general"];

/// Sculta's check of the shapes and Jolteon's of the picture, as their
/// SKILL.md advises.
fn ask_theirs(shop: &Shop, dir: &Path, p: &Plan) -> Result<Vec<(&'static str, Said)>, String> {
    write(dir, "theirs.sculta", &theirs::shapes(p))?;
    write(dir, "theirs.jolt", &theirs::script(p, &Setting { engine: "realtime", half: false, paths: 1, filter: "off", seed: 1, size: SIZE, strict: true }))?;
    let shot = shop.run(dir, &line("jolteon eval theirs.jolt --out theirs.png"))?;
    let ask = |profile: &'static str| {
        let shapes = shop.run(dir, &line(&format!("sculta eval --strict --critique --profile {profile} --scene --out theirs.glb theirs.sculta")))?;
        let _ = fs::remove_file(dir.join("theirs.glb"));
        let text = shapes.said + &shot.said;
        let said = Said { warnings: their_warnings(&text), fails: !shapes.well || !shot.well, text };
        Ok((profile, keep(dir, &format!("theirs-{profile}.txt"), said)?))
    };
    PROFILES.into_iter().map(ask).collect()
}

/// Lines of lint, those under `strict_failures`, and things marked as out of
/// the picture or behind others.
fn their_warnings(text: &str) -> Vec<String> {
    let mut failures = false;
    let mut out = vec![];
    for l in text.lines() {
        let listed = l.trim_start().starts_with("- ");
        if l.trim_start().starts_with("strict_failures") {
            failures = true;
        } else if failures && listed || l.contains("lint[") || l.contains("OFF_SCREEN") || l.contains("OCCLUDED") {
            out.push(l.trim().to_string());
        } else {
            failures = false;
        }
    }
    out
}

fn line(words: &str) -> Vec<String> {
    words.split(' ').map(String::from).collect()
}

fn write(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    fs::write(dir.join(name), text).map_err(|e| format!("{}: {e}", dir.join(name).display()))
}

fn keep(dir: &Path, name: &str, said: Said) -> Result<Said, String> {
    write(dir, name, &said.text)?;
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_has_to_speak_of_what_was_planted() {
        let names = ["ball".to_string()];
        let of = |w: &str, k| speaks(w, k, &names);
        assert!(of("lint[WARN|PART_INTERSECTION]: ball<->floor", Kind::Sunk) && of("! ball is 5 of 10 cm deep in slab", Kind::Sunk));
        assert!(!of("! balls and tin cut through each other", Kind::Through) && !of("! ball is out of focus", Kind::Dark));
        assert!(of("- EXP_OK: exposure out of range (Y_p50=0.02)", Kind::Dark) && of("- CLIP=0: hero clipped by frame edge (220 border px)", Kind::Cut));
    }

    #[test]
    fn their_warnings_are_found_in_their_reports() {
        let text = "FAIL [108ms] strict=FAIL\nobjs(2):\n  ball: vis=69% border=0\n  post: OCCLUDED (vis=0% behind=block)\nstrict_failures(1):\n  - VIS_OK: hero 'post' has 0 visible pixels\nlights(1): key=41%\n  - not one\nlint[WARN|PART_INTERSECTION]: a<->b\n";
        assert_eq!(their_warnings(text), ["post: OCCLUDED (vis=0% behind=block)", "- VIS_OK: hero 'post' has 0 visible pixels", "lint[WARN|PART_INTERSECTION]: a<->b"]);
    }

    #[test]
    fn four_of_each_kind_and_twelve_without() {
        let plans = ["studio3", "yard", "bench"].map(|n| Plan::open(&format!("{}/../../evals/duel/plans/{n}.json", env!("CARGO_MANIFEST_DIR"))).unwrap());
        let all = trials(&plans, 1);
        assert_eq!((all.len(), all.iter().filter(|t| t.kind.is_none()).count()), (44, 12));
        let mut names: Vec<&str> = all.iter().map(|t| t.name.as_str()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 44);
    }
}
