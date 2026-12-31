//! What has been measured, a line for every run, and the numbers of the rows
//! that follow from it.

use super::picture::Agreement;
use super::shop::Way;
use crate::json::Json;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// How near a final picture has to come to the truth, in dB: so that it looks
/// clean, and so that nothing is left to be seen even on a second look.
pub const AIMS: [f64; 2] = [35.0, 40.0];

/// The kind of a picture without the light of the scene. It stands beside others
/// of its kind only.
const SHAPES: &str = "shapes";

/// One picture made once.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub plan: String,
    /// `ours` or `theirs`.
    pub side: String,
    pub way: String,
    /// How its noise is taken out, or the engine that has none, and its paths.
    pub kind: String,
    pub paths: f64,
    /// Of the scene as this side has it, and of the program.
    pub print: String,
    pub seconds: f64,
    pub megabytes: f64,
    /// How near it comes to the truth, in dB, and whether it shows the same.
    pub near: f64,
    pub shows: Agreement,
    /// Processes that wanted to run on the machine.
    pub load: f64,
}

/// All that is known of one way to make a picture.
#[derive(Clone, Debug)]
pub struct Known {
    pub way: String,
    pub kind: String,
    pub paths: f64,
    /// The least and the most that it took.
    pub seconds: [f64; 2],
    pub megabytes: f64,
    pub near: f64,
    pub faithful: bool,
    pub runs: usize,
}

/// A cost: its least and its most, and what was measured for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    pub least: f64,
    pub most: f64,
    pub by: Vec<String>,
}

impl Run {
    pub fn kind(way: &Way) -> (String, f64) {
        match way {
            Way::Ours { paths, raw } => (if *raw { "raw" } else { "filtered" }.into(), *paths),
            Way::OurTruth { paths, .. } => ("exact".into(), *paths as f64),
            Way::OurSketch => ("sketch".into(), 1.0),
            Way::OurShapes | Way::TheirShapes => (SHAPES.into(), 1.0),
            Way::Theirs(s) if s.engine == "pt" => (format!("pt {}", s.filter), s.paths as f64),
            Way::Theirs(_) => (way.name(), 1.0),
        }
    }

    fn json(&self) -> Json {
        let t = |v: &str| Json::Text(v.into());
        let n = |v: f64, digits: i32| Json::Num((v * 10f64.powi(digits)).round() / 10f64.powi(digits));
        let all = [
            ("plan", t(&self.plan)),
            ("side", t(&self.side)),
            ("way", t(&self.way)),
            ("kind", t(&self.kind)),
            ("paths", Json::Num(self.paths)),
            ("print", t(&self.print)),
            ("seconds", n(self.seconds, 4)),
            ("megabytes", n(self.megabytes, 1)),
            ("near", n(self.near, 2)),
            ("light", n(self.shows.light, 3)),
            ("outlines", n(self.shows.outlines, 3)),
            ("level", n(self.shows.level, 3)),
            ("load", n(self.load, 1)),
        ];
        Json::Object(all.map(|(k, v)| (k.to_string(), v)).into())
    }

    fn read(line: &str) -> Result<Run, String> {
        let j = Json::read(line)?;
        let t = |k: &str| j.get(k).and_then(Json::text).map(String::from).ok_or(format!("no {k} in {line}"));
        let n = |k: &str| j.get(k).and_then(Json::num).ok_or(format!("no {k} in {line}"));
        let shows = Agreement { light: n("light")?, outlines: n("outlines")?, level: n("level")? };
        let (seconds, megabytes, near, load) = (n("seconds")?, n("megabytes")?, n("near")?, n("load")?);
        Ok(Run { plan: t("plan")?, side: t("side")?, way: t("way")?, kind: t("kind")?, paths: n("paths")?, print: t("print")?, seconds, megabytes, near, shows, load })
    }
}

/// The file they are kept in. What is in it is not measured again.
pub struct Runs {
    file: PathBuf,
    pub all: Vec<Run>,
}

impl Runs {
    pub fn open(dir: &Path) -> Result<Runs, String> {
        let file = dir.join("runs.jsonl");
        let text = if file.exists() { fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))? } else { String::new() };
        Ok(Runs { file, all: text.lines().map(Run::read).collect::<Result<_, _>>()? })
    }

    pub fn add(&mut self, r: Run) -> Result<(), String> {
        let open = fs::OpenOptions::new().create(true).append(true).open(&self.file);
        open.and_then(|mut f| writeln!(f, "{}", r.json())).map_err(|e| format!("{}: {e}", self.file.display()))?;
        self.all.push(r);
        Ok(())
    }

    /// The plans it has pictures of, in the order of their first one.
    pub fn plans(&self) -> Vec<&str> {
        let mut out: Vec<&str> = vec![];
        self.all.iter().for_each(|r| if !out.contains(&r.plan.as_str()) { out.push(&r.plan) });
        out
    }

    /// What is known of each way in which a side has made a plan's picture in the
    /// light of the scene, with that and its program as they were last.
    pub fn known(&self, plan: &str, side: &str) -> Vec<Known> {
        self.of(plan, side, true)
    }

    /// The same of its pictures of the shapes alone.
    pub fn shapes(&self, plan: &str, side: &str) -> Vec<Known> {
        self.of(plan, side, false)
    }

    fn of(&self, plan: &str, side: &str, lit: bool) -> Vec<Known> {
        let mine = || self.all.iter().filter(|r| r.plan == plan && r.side == side && (r.kind != SHAPES) == lit);
        let Some(last) = mine().last().map(|r| &r.print) else { return vec![] };
        let mut out: Vec<Known> = vec![];
        for r in mine().filter(|r| r.print == *last) {
            match out.iter_mut().find(|k| k.way == r.way) {
                Some(k) => {
                    k.seconds = [k.seconds[0].min(r.seconds), k.seconds[1].max(r.seconds)];
                    (k.megabytes, k.runs) = (k.megabytes.max(r.megabytes), k.runs + 1);
                }
                None => out.push(Known {
                    way: r.way.clone(),
                    kind: r.kind.clone(),
                    paths: r.paths,
                    seconds: [r.seconds; 2],
                    megabytes: r.megabytes,
                    near: r.near,
                    faithful: r.shows.holds(),
                    runs: 1,
                }),
            }
        }
        out
    }
}

/// The cheapest of them, or the cheapest that shows what the final one will.
pub fn cheapest(all: &[Known], faithful: bool) -> Option<&Known> {
    all.iter().filter(|k| k.faithful || !faithful).min_by(|a, b| a.seconds[0].total_cmp(&b.seconds[0]))
}

/// What it takes to reach an aim: read between the two steps around it, for
/// that way to take out noise which is there first. The memory is that of the
/// step which reaches it.
pub fn to_the_aim(all: &[Known], aim: f64) -> Option<(Cost, f64)> {
    let mut kinds: Vec<&str> = all.iter().map(|k| k.kind.as_str()).collect();
    kinds.sort();
    kinds.dedup();
    let of = |kind: &str| {
        let mut steps: Vec<&Known> = all.iter().filter(|k| k.kind == kind).collect();
        steps.sort_by(|a, b| a.paths.total_cmp(&b.paths));
        let there = steps.iter().position(|k| k.near >= aim)?;
        let to = steps[there];
        let Some(from) = there.checked_sub(1).map(|i| steps[i]) else {
            return Some((Cost { least: to.seconds[0], most: to.seconds[1], by: vec![to.way.clone()] }, to.megabytes));
        };
        let share = (aim - from.near) / (to.near - from.near);
        let at = |i: usize| (from.seconds[i].ln() + share * (to.seconds[i].ln() - from.seconds[i].ln())).exp();
        Some((Cost { least: at(0), most: at(1), by: vec![from.way.clone(), to.way.clone()] }, to.megabytes))
    };
    kinds.into_iter().filter_map(of).min_by(|a, b| a.0.least.total_cmp(&b.0.least))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(kind: &str, paths: f64, seconds: f64, near: f64, faithful: bool) -> Known {
        Known { way: format!("{kind}-{paths}"), kind: kind.into(), paths, seconds: [seconds, seconds * 1.1], megabytes: 10.0 * paths, near, faithful, runs: 5 }
    }

    #[test]
    fn a_run_comes_back_as_it_was_written() {
        let shows = Agreement { light: 0.912, outlines: 0.75, level: 1.021 };
        let r = Run { plan: "hall".into(), side: "ours".into(), way: "look-4".into(), kind: "filtered".into(), paths: 4.0, print: "ab12".into(), seconds: 8.61, megabytes: 301.2, near: 34.56, shows, load: 36.8 };
        assert_eq!(Run::read(&r.json().to_string()), Ok(r));
        assert!(Run::read("{\"plan\": \"hall\"}").is_err());
    }

    #[test]
    fn the_time_to_the_aim_lies_between_two_steps() {
        let all = [known("a", 1.0, 2.0, 25.0, false), known("a", 4.0, 8.0, 45.0, true), known("b", 1.0, 1.0, 20.0, false), known("b", 64.0, 30.0, 35.5, true), known("c", 1.0, 0.2, 9.0, true)];
        let (cost, memory) = to_the_aim(&all, 35.0).unwrap();
        // Half way from 25 to 45 dB is twice as long as the first step.
        assert!((cost.least - 4.0).abs() < 1e-9 && (cost.most - 4.4).abs() < 1e-9 && memory == 40.0, "{cost:?}");
        assert_eq!(cost.by, ["a-1", "a-4"]);
        assert!(to_the_aim(&all, 45.5).is_none() && to_the_aim(&all, 40.0).unwrap().0.least > 5.0);
        assert_eq!((cheapest(&all, false).unwrap().way.as_str(), to_the_aim(&all[4..], 35.0)), ("c-1", None));
        assert_eq!(cheapest(&all[..4], true).unwrap().way, "a-4");
    }
}
