//! The board: who needs less for the same, or gets more right, what we lose
//! first. Its rules stand in `evals/duel/README.md`.

use super::faults::{read, Asked};
use super::runs::{cheapest, to_the_aim, Known, Runs, AIMS};
use crate::args::Args;
use crate::blind::odds::at_least;
use std::fs;
use std::path::Path;

/// Below this share of the other's cost a row is won, above that one lost.
const WON: f64 = 0.8;
const LOST: f64 = 1.25;
/// A difference in counts this unlikely to be luck decides, and fewer scenes
/// than these on which the two differ never do.
const LUCK: f64 = 0.05;
const FEW: usize = 6;

/// In the order in which they are told.
#[derive(Copy, Clone, Debug, PartialEq, PartialOrd)]
enum Verdict {
    Lost,
    /// Its runs do not agree on it.
    Unsteady,
    Even,
    Won,
}

struct Row {
    what: &'static str,
    ours: String,
    theirs: String,
    /// How many times as much as they we need, over all scenes.
    times: Option<f64>,
    verdict: Verdict,
}

/// What both sides pay for one thing, least and most; without end if they do
/// not get there.
struct Pair {
    ours: [f64; 2],
    theirs: [f64; 2],
}

/// `evals board`: the table that follows from a folder of measurements.
pub fn board(args: &Args) -> Result<(), String> {
    say!("{}", text(Path::new(&args.files[0]))?.trim_end());
    Ok(())
}

/// What stands above the table, if anything does, and the table.
pub fn text(dir: &Path) -> Result<String, String> {
    let runs = Runs::open(dir)?;
    let asked = read(&dir.join("faults.jsonl"))?;
    let about = fs::read_to_string(dir.join("about.md")).unwrap_or_default();
    Ok(about + &table(&runs, &asked))
}

fn table(runs: &Runs, asked: &[Asked]) -> String {
    let plans = runs.plans();
    let mut rows = if plans.is_empty() { vec![] } else { costs(runs, &plans) };
    rows.extend(counts(asked));
    rows.sort_by(|a, b| (a.verdict as u8).cmp(&(b.verdict as u8)).then(b.times.unwrap_or(1.0).total_cmp(&a.times.unwrap_or(1.0))));
    let mut out = if plans.len() < 2 { String::new() } else { format!("Where there are {} numbers they belong to the scenes {}.\n\n", plans.len(), plans.join(", ")) };
    out += "| | What | Emulsion | Sculta, Jolteon | Ours by theirs |\n|---|---|---|---|---|\n";
    for r in rows {
        let word = match r.verdict {
            Verdict::Lost => "**lost**",
            Verdict::Unsteady => "unsteady",
            Verdict::Even => "even",
            Verdict::Won => "won",
        };
        let times = r.times.map_or(String::new(), figures);
        out += &format!("| {word} | {} | {} | {} | {times} |\n", r.what, r.ours, r.theirs);
    }
    out
}

/// Rows of processor time and memory.
fn costs(runs: &Runs, plans: &[&str]) -> Vec<Row> {
    let of = |get: &dyn Fn(&str, &str) -> Vec<Known>| plans.iter().map(|p| ["ours", "theirs"].map(|s| get(p, s))).collect::<Vec<_>>();
    let (known, shapes) = (of(&|p, s| runs.known(p, s)), of(&|p, s| runs.shapes(p, s)));
    let end = [f64::INFINITY; 2];
    let among = |known: &[[Vec<Known>; 2]], f: &dyn Fn(&[Known]) -> [f64; 2]| known.iter().map(|k| Pair { ours: f(&k[0]), theirs: f(&k[1]) }).collect::<Vec<_>>();
    let pairs = |f: &dyn Fn(&[Known]) -> [f64; 2]| among(&known, f);
    let first = |all: &[Known]| cheapest(all, false).map_or(end, |k| k.seconds);
    let shows = |all: &[Known]| cheapest(all, true).map_or(end, |k| k.seconds);
    let room = |all: &[Known]| cheapest(all, false).map_or(end, |k| [k.megabytes; 2]);
    let needs = |all: &[Known]| cheapest(all, true).map_or(end, |k| [k.megabytes; 2]);
    let time = |aim: f64| move |all: &[Known]| to_the_aim(all, aim).map_or(end, |(c, _)| [c.least, c.most]);
    let holds = |aim: f64| move |all: &[Known]| to_the_aim(all, aim).map_or(end, |(_, m)| [m; 2]);
    let mut out = vec![];
    if shapes.iter().flatten().any(|k| !k.is_empty()) {
        out.push(cost("The shapes alone, without the light of the scene, processor seconds", &among(&shapes, &first)));
        out.push(cost("Memory for the shapes alone, MB", &among(&shapes, &room)));
    }
    out.extend([
        cost("Any first picture in the light of the scene, processor seconds", &pairs(&first)),
        cost("A first picture that shows what the final one will, processor seconds", &pairs(&shows)),
        cost("Memory for the first picture that shows it, MB", &pairs(&needs)),
        cost("A clean picture (35 dB from the exact one), processor seconds", &pairs(&time(AIMS[0]))),
        cost("Memory for the clean picture, MB", &pairs(&holds(AIMS[0]))),
        cost("A spotless picture (40 dB), processor seconds", &pairs(&time(AIMS[1]))),
    ]);
    out
}

fn cost(what: &'static str, all: &[Pair]) -> Row {
    let share = |ours: f64, theirs: f64| if ours.is_infinite() && theirs.is_infinite() { 1.0 } else { ours / theirs };
    let ratios = |o: usize, t: usize| all.iter().map(|p| share(p.ours[o], p.theirs[t])).collect::<Vec<_>>();
    // It has to hold for the best runs of one against the worst of the other.
    let (best, worst) = (judged(&ratios(0, 1)), judged(&ratios(1, 0)));
    let list = |side: fn(&Pair) -> f64| all.iter().map(|p| if side(p).is_finite() { figures(side(p)) } else { "never".into() }).collect::<Vec<_>>().join(", ");
    // Told is what both have; the verdict knows of the others.
    let both: Vec<f64> = ratios(0, 0).into_iter().filter(|r| *r > 0.0 && r.is_finite()).collect();
    Row {
        what,
        ours: list(|p| p.ours[0]),
        theirs: list(|p| p.theirs[0]),
        times: (!both.is_empty()).then(|| mean(&both)),
        verdict: if best == worst { best } else { Verdict::Unsteady },
    }
}

/// Who pays less, by what we pay in theirs on every scene.
fn judged(ratios: &[f64]) -> Verdict {
    let over = |v: f64| ratios.iter().filter(|r| **r > v).count();
    let mean = mean(ratios);
    if mean <= WON && over(LOST) == 0 && over(1.0) <= 1 {
        Verdict::Won
    } else if mean >= LOST || 2 * over(LOST) >= ratios.len() {
        Verdict::Lost
    } else {
        Verdict::Even
    }
}

/// Of ratios: twice as much and half as much are nothing together.
fn mean(ratios: &[f64]) -> f64 {
    (ratios.iter().map(|r| r.ln()).sum::<f64>() / ratios.len() as f64).exp()
}

/// Rows of what the checks say.
fn counts(all: &[Asked]) -> Vec<Row> {
    let of = |side: &str, way: &str| all.iter().filter(|a| a.side == side && a.way == way).collect::<Vec<_>>();
    let mut ways: Vec<&str> = all.iter().filter(|a| a.side == "theirs").map(|a| a.way.as_str()).collect();
    ways.sort();
    ways.dedup();
    let told = |l: &[&Asked]| l.iter().filter(|a| a.told == Some(true)).count();
    let false_alarms = |l: &[&Asked]| l.iter().filter(|a| a.told.is_none() && a.warnings > 0).count();
    // Theirs counts as it does best.
    let score = |way: &&str| told(&of("theirs", way)) as i64 - false_alarms(&of("theirs", way)) as i64;
    let Some(way) = ways.iter().copied().max_by_key(score) else { return vec![] };
    let (ours, theirs) = (of("ours", "check"), of("theirs", way));
    let planted = ours.iter().filter(|a| a.told.is_some()).count();
    let clean = ours.len() - planted;
    let better = |l: &[&Asked], o: &[&Asked], good: fn(&Asked) -> bool| l.iter().zip(o).filter(|(a, b)| good(a) && !good(b)).count();
    let row = |what, of: usize, a: usize, b: usize, good: fn(&Asked) -> bool| Row {
        what,
        ours: format!("{a} of {of}"),
        theirs: format!("{b} of {of}"),
        times: None,
        verdict: sided(better(&ours, &theirs, good), better(&theirs, &ours, good)),
    };
    let quiet = |l: &[&Asked]| l.iter().filter(|a| a.told.is_none()).map(|a| a.tokens).collect::<Vec<f64>>();
    let tokens: Vec<Pair> = quiet(&ours).into_iter().zip(quiet(&theirs)).map(|(o, t)| Pair { ours: [o; 2], theirs: [t; 2] }).collect();
    let mid = |l: &[&Asked]| quiet(l).iter().sum::<f64>() / clean.max(1) as f64;
    let mut out = vec![
        row("Planted mistakes that the check tells", planted, told(&ours), told(&theirs), |a| a.told != Some(false)),
        row("False alarms on scenes without a mistake", clean, false_alarms(&ours), false_alarms(&theirs), |a| a.told.is_some() || a.warnings == 0),
        Row { ours: figures(mid(&ours)), theirs: figures(mid(&theirs)), ..cost("Tokens to read when there is no mistake", &tokens) },
    ];
    // Crying wolf more often is a loss, however few the scenes.
    if false_alarms(&ours) > false_alarms(&theirs) {
        out[1].verdict = Verdict::Lost;
    }
    out
}

/// Which side is ahead if one alone is right on so many scenes and the other
/// alone on so many (two-sided sign test).
fn sided(ours: usize, theirs: usize) -> Verdict {
    let of = ours + theirs;
    if of < FEW || 2.0 * at_least(ours.max(theirs), of, 0.5) > LUCK {
        return Verdict::Even;
    }
    if ours > theirs { Verdict::Won } else { Verdict::Lost }
}

/// `0.013`, `0.20`, `4.1`, `32`, `1240`.
fn figures(v: f64) -> String {
    let digits = if v < 0.0995 { 3 } else if v < 0.995 { 2 } else if v < 9.95 { 1 } else { 0 };
    format!("{v:.digits$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_won_only_if_it_is_on_nearly_all_scenes() {
        assert_eq!(judged(&[0.5, 0.6, 0.9]), Verdict::Won);
        assert_eq!(judged(&[0.1, 0.1, 1.3]), Verdict::Even);
        assert_eq!(judged(&[0.4, 1.1, 1.1]), Verdict::Even);
        assert_eq!(judged(&[1.3, 1.3, 0.2]), Verdict::Lost);
        assert_eq!(judged(&[0.9, 1.0, 1.1]), Verdict::Even);
        assert_eq!(judged(&[9.0, 1.0, 1.0]), Verdict::Lost);
        assert_eq!((judged(&[f64::INFINITY, 0.1, 0.1]), judged(&[0.0, 0.5, 0.5])), (Verdict::Lost, Verdict::Won));
    }

    #[test]
    fn runs_that_do_not_agree_decide_nothing() {
        let row = |ours, theirs| cost("", &[Pair { ours, theirs }]);
        let r = row([1.0, 1.1], [2.0, 2.2]);
        assert_eq!((r.verdict, r.ours.as_str(), r.theirs.as_str(), r.times), (Verdict::Won, "1.0", "2.0", Some(0.5)));
        assert_eq!(row([1.0, 1.9], [2.0, 2.2]).verdict, Verdict::Unsteady);
        let never = row([3.0, 3.0], [f64::INFINITY; 2]);
        assert_eq!((never.verdict, never.theirs.as_str(), never.times), (Verdict::Won, "never", None));
    }

    #[test]
    fn counts_decide_when_it_can_hardly_be_luck() {
        assert_eq!([sided(5, 0), sided(6, 0), sided(0, 6), sided(7, 1), sided(8, 1), sided(20, 15)], [Verdict::Even, Verdict::Won, Verdict::Lost, Verdict::Even, Verdict::Won, Verdict::Even]);
    }

    #[test]
    fn what_we_lose_stands_first() {
        let asked = |side: &str, way: &str, told, warnings| Asked { side: side.into(), way: way.into(), told, warnings, tokens: 100.0 };
        let mut all = vec![];
        for _ in 0..8 {
            all.extend([asked("ours", "check", Some(false), 0), asked("theirs", "visual", Some(false), 0), asked("theirs", "general", Some(true), 1)]);
            all.extend([asked("ours", "check", None, 0), asked("theirs", "visual", None, 0), asked("theirs", "general", None, 0)]);
        }
        let mut rows = counts(&all);
        assert_eq!((rows[0].verdict, rows[0].theirs.as_str(), rows[1].verdict, rows[2].verdict), (Verdict::Lost, "8 of 8", Verdict::Even, Verdict::Even));
        all.iter_mut().filter(|a| a.side == "ours" && a.told.is_none()).take(1).for_each(|a| a.warnings = 1);
        rows = counts(&all);
        assert_eq!((rows[1].verdict, rows[1].ours.as_str()), (Verdict::Lost, "1 of 8"));
    }

    #[test]
    fn figures_are_as_exact_as_they_are_known() {
        assert_eq!([0.0131, 0.2, 0.996, 4.11, 9.96, 31.9, 1240.2].map(figures), ["0.013", "0.20", "1.0", "4.1", "10", "32", "1240"]);
    }
}
