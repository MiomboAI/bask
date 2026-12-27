//! Counting verdicts: how often judges were right, whether that could be luck,
//! and which pictures gave themselves away.

use super::key::{Key, Kind, Picture};
use super::odds::{above, at_least, interval};
use super::verdict::{Answer, Verdict};
use crate::args::{read, Args};
use crate::json::Json;
use std::iter::Sum;

/// Judges count as better than guessing if luck gets as far as they did in
/// fewer cases than this.
const LIMIT: f64 = 0.05;

/// Pictures that were shown together, and what those who saw them say.
struct Set {
    key: Key,
    verdicts: Vec<Verdict>,
}

pub fn score(args: &Args) -> Result<(), String> {
    let texts = args.files.iter().map(|f| Ok((f.as_str(), read(f)?))).collect::<Result<Vec<_>, String>>()?;
    say!("{}", report(&sets(&texts)?));
    Ok(())
}

/// Keys and verdicts by file: every key begins a set, and the verdicts after it
/// are about that.
fn sets(files: &[(&str, String)]) -> Result<Vec<Set>, String> {
    let mut sets: Vec<Set> = vec![];
    for (file, text) in files {
        let at = |e: String| format!("{file}: {e}");
        let j = Json::read(text).map_err(at)?;
        if Key::is(&j) {
            sets.push(Set { key: Key::read(&j).map_err(at)?, verdicts: vec![] });
            continue;
        }
        let set = sets.last_mut().ok_or_else(|| at("a verdict comes after its key".into()))?;
        set.verdicts.push(Verdict::read(file, &j, &set.key).map_err(at)?);
    }
    match sets.iter().all(|s| s.verdicts.iter().any(|v| !v.answers.is_empty())) {
        true => Ok(sets),
        false => Err("a key without an answer".into()),
    }
}

/// What the answers of one judge, or of several, add up to.
#[derive(Copy, Clone, Default)]
struct Tally {
    photos: usize,
    /// Photographs taken for renders.
    alarms: usize,
    renders: usize,
    found: usize,
    /// Pairs of a render and a photograph that one judge has seen, and in how
    /// many the render got the higher number.
    pairs: usize,
    won: f64,
    /// How many answers would be right if they had nothing to do with the
    /// pictures. Of as many renders as photographs it is half, whatever one
    /// says; where there are more of one kind, always naming that is no skill.
    luck: f64,
}

impl Tally {
    fn of(v: &Verdict, key: &Key) -> Tally {
        let about = |kind: Kind| v.answers.iter().filter(move |a| key.0[a.picture].kind == kind);
        let numbers = |kind| about(kind).map(|a| a.render).collect::<Vec<_>>();
        let taken = |kind| about(kind).filter(|a| a.says_render()).count();
        let (photos, renders) = (numbers(Kind::Photo), numbers(Kind::Render));
        let (alarms, found) = (taken(Kind::Photo), taken(Kind::Render));
        let (won, pairs) = above(&renders, &photos);
        let all = v.answers.len();
        let said = alarms + found;
        let luck = (renders.len() * said + photos.len() * (all - said)) as f64 / all.max(1) as f64;
        Tally { photos: photos.len(), alarms, renders: renders.len(), found, pairs, won, luck }
    }

    fn answers(&self) -> usize {
        self.photos + self.renders
    }
    fn right(&self) -> usize {
        self.photos - self.alarms + self.found
    }

    fn line(&self) -> String {
        let Tally { photos, alarms, renders, found, .. } = self;
        let (right, all) = (self.right(), self.answers());
        let (lo, hi) = interval(right, all);
        let share = right as f64 / all.max(1) as f64;
        let apart = if self.pairs > 0 { format!("{:.2}", self.won / self.pairs as f64) } else { "cannot be said".into() };
        format!(
            "photographs taken for renders {alarms}/{photos}, renders found {found}/{renders}, \
             right {right}/{all} = {share:.2} (95 %: {lo:.2} to {hi:.2}), told apart {apart}"
        )
    }

    /// Whether this is more than luck, and how much there is to go by.
    fn verdict(&self, pictures: usize) -> String {
        let (right, all) = (self.right(), self.answers());
        let chance = self.luck / all.max(1) as f64;
        let p = at_least(right, all, chance);
        let than = if p < LIMIT { "yes" } else { "no" };
        let p = if p < 1e-3 { format!("{p:.0e}") } else { format!("{p:.3}") };
        format!(
            "better than guessing: {than}: {right} of {all} answers about {pictures} pictures are right; guessing gets \
             {chance:.2} of them right and does as well as this with a chance of {p} (one-sided binomial test, 5 %)"
        )
    }
}

impl Sum for Tally {
    fn sum<I: Iterator<Item = Tally>>(all: I) -> Tally {
        all.fold(Tally::default(), |a, b| Tally {
            photos: a.photos + b.photos,
            alarms: a.alarms + b.alarms,
            renders: a.renders + b.renders,
            found: a.found + b.found,
            pairs: a.pairs + b.pairs,
            won: a.won + b.won,
            luck: a.luck + b.luck,
        })
    }
}

/// A picture with all that was said about it, in one set or in several.
struct Seen<'a> {
    picture: &'a Picture,
    names: Vec<&'a str>,
    said: Vec<(&'a str, &'a Answer)>,
}

impl Seen<'_> {
    fn suspicion(&self) -> f64 {
        self.said.iter().map(|s| s.1.render).sum::<f64>() / self.said.len() as f64
    }
}

/// Every picture that somebody has said something about, the most suspicious
/// first.
fn seen(sets: &[Set]) -> Vec<Seen<'_>> {
    let mut all: Vec<Seen> = vec![];
    for set in sets {
        for (i, p) in set.key.0.iter().enumerate() {
            let said = set.verdicts.iter().flat_map(|v| v.answers.iter().filter(|a| a.picture == i).map(|a| (v.judge.as_str(), a)));
            let mut said = said.collect::<Vec<_>>();
            if said.is_empty() {
                continue;
            }
            match all.iter_mut().find(|s| s.picture.path == p.path && !p.path.is_empty()) {
                Some(s) => {
                    s.said.append(&mut said);
                    s.names.extend((!s.names.contains(&p.name.as_str())).then_some(p.name.as_str()));
                }
                None => all.push(Seen { picture: p, names: vec![&p.name], said }),
            }
        }
    }
    all.sort_by(|a, b| b.suspicion().total_cmp(&a.suspicion()));
    all
}

fn report(sets: &[Set]) -> String {
    let mut lines = vec![];
    let mut tallies = vec![];
    for (set, v) in sets.iter().flat_map(|s| s.verdicts.iter().map(move |v| (s, v))) {
        let tally = Tally::of(v, &set.key);
        lines.push(format!("{}: {}", v.judge, tally.line()));
        let left = v.left_out(&set.key);
        if !left.is_empty() {
            lines.push(format!("    without an answer, and not counted: {}", left.join(" ")));
        }
        tallies.push(tally);
    }
    let all: Tally = tallies.iter().copied().sum();
    if tallies.len() > 1 {
        lines.push(format!("all {} judges: {}", tallies.len(), all.line()));
    }
    let pictures = seen(sets);
    lines.push(all.verdict(pictures.len()));
    lines.push("(told apart: how often a judge gave a render a higher number than a photograph; .5 is guessing)".into());
    lines.push("\nthe most suspicious first:".into());
    for s in &pictures {
        lines.push(format!("{:5.0}  {:6}  {}  {}", s.suspicion(), s.picture.kind.name(), s.names.join(" "), s.picture.path));
        let reasons = s.said.iter().filter(|a| !a.1.why.is_empty());
        lines.extend(reasons.map(|(judge, a)| format!("{:15}{judge} {}: {}", "", a.render, a.why)));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `r` and `p` for every render and photograph.
    fn key(kinds: &str) -> String {
        let one = |(i, k): (usize, char)| {
            let kind = if k == 'r' { "render" } else { "photo" };
            format!("\"p{i}\": {{\"kind\": \"{kind}\", \"path\": \"{kind}s/{i}\"}}")
        };
        format!("{{{}}}", kinds.chars().enumerate().map(one).collect::<Vec<_>>().join(", "))
    }
    fn verdict(numbers: &[f64]) -> String {
        let all: Vec<String> = numbers.iter().enumerate().map(|(i, n)| format!("\"p{i}\": {n}")).collect();
        format!("{{{}}}", all.join(", "))
    }
    fn told(files: &[(&str, String)]) -> String {
        report(&sets(files).unwrap_or_else(|e| panic!("{e}")))
    }

    #[test]
    fn answers_are_counted_as_before() {
        // The numbers that the script had for these which this program replaces.
        let a = verdict(&[90.0, 20.0, 50.0, 51.0, 70.0, 5.0]);
        let b = "{\"p0\": {\"render\": 40, \"why\": \"too clean\"}, \"p1\": 40, \"p3\": 0}".to_string();
        let t = told(&[("key", key("rprprp")), ("a", a), ("b", b)]);
        let lines: Vec<&str> = t.lines().collect();
        assert!(lines[0].starts_with("a: photographs taken for renders 1/3, renders found 2/3, right 4/6 = 0.67 (95 %: 0.30 to 0.90), told apart 0.89"), "{t}");
        assert!(lines[1].starts_with("b: photographs taken for renders 0/2, renders found 0/1, right 2/3 = 0.67"), "{t}");
        assert!(lines[1].ends_with("told apart 0.75"), "{t}");
        assert_eq!(lines[2], "    without an answer, and not counted: p2 p4 p5");
        // Of each judge's own pairs: 8 of 9 and one and a half of two.
        assert!(lines[3].starts_with("all 2 judges: photographs taken for renders 1/5, renders found 2/4, right 6/9") && lines[3].ends_with("told apart 0.86"), "{t}");
        let list: Vec<&str> = lines.iter().skip_while(|l| !l.starts_with("the most")).skip(1).copied().collect();
        assert_eq!(list[..3], ["   70  render  p4  renders/4", "   65  render  p0  renders/0", "               b 40: too clean"]);
        assert_eq!((list[3], list.len()), ("   50  render  p2  renders/2", 7));
    }

    #[test]
    fn luck_is_told_from_skill() {
        let best = |right: usize| {
            // 15 renders, then 15 photographs; the last ones are mistaken.
            let numbers: Vec<f64> = (0..30).map(|i| if (i < 15) == (i < right) { 90.0 } else { 10.0 }).collect();
            told(&[("key", key(&("r".repeat(15) + &"p".repeat(15)))), ("a", verdict(&numbers))])
        };
        assert!(best(30).contains("better than guessing: yes: 30 of 30 answers about 30 pictures are right; guessing gets 0.50 of them right and does as well as this with a chance of 9e-10 "), "{}", best(30));
        assert!(best(20).contains("better than guessing: yes: 20 of 30") && best(20).contains("0.049"), "{}", best(20));
        assert!(best(19).contains("better than guessing: no: 19 of 30") && best(19).contains("0.100"), "{}", best(19));
    }

    #[test]
    fn naming_the_more_frequent_kind_is_no_skill() {
        let t = told(&[("key", key("rppppppppp")), ("a", verdict(&[0.0; 10]))]);
        assert!(t.contains("right 9/10 = 0.90") && t.contains("told apart 0.50"), "{t}");
        assert!(t.contains("better than guessing: no") && t.contains("guessing gets 0.90 of them"), "{t}");
        let t = told(&[("key", key("rrr")), ("a", verdict(&[60.0; 3]))]);
        assert!(t.contains("told apart cannot be said") && t.contains("better than guessing: no"), "{t}");
    }

    #[test]
    fn judges_may_have_seen_different_sets() {
        let t = told(&[("k1", key("rp")), ("a", verdict(&[80.0, 10.0])), ("k2", key("pp")), ("b", verdict(&[60.0, 30.0]))]);
        assert!(t.contains("all 2 judges: photographs taken for renders 1/3, renders found 1/1"), "{t}");
        assert!(t.contains("3 of 4 answers about 3 pictures"), "{t}");
        // The photograph that both have seen.
        assert!(t.ends_with("   80  render  p0  renders/0\n   60  photo   p0  photos/0\n   20  photo   p1  photos/1"), "{t}");
    }

    #[test]
    fn files_out_of_place_are_told() {
        let v = || verdict(&[1.0]);
        let e = |files: &[(&str, String)]| sets(files).err().unwrap();
        assert_eq!(e(&[("a", v()), ("key", key("r"))]), "a: a verdict comes after its key");
        assert_eq!(e(&[("key", key("r"))]), "a key without an answer");
        assert_eq!(e(&[("key", key("r")), ("a", "{".into())]), "a: line 1: a name in quotes is missing");
        assert_eq!(e(&[("key", key("r")), ("a", verdict(&[1.0, 2.0]))]), "a: p1 is not in the key");
    }
}
