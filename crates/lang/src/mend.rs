//! A mistake told together with the line as it should stand there. What the line may have meant
//! comes from `foreign`; here each of these lines is tried in the film. Only if a single one of them
//! makes sense is it offered, and as the line to write only if the hand slipped in the old one.
//! Whatever was said in another way, or has two meanings, is told as what it may be, and the author
//! has the choice: a wrong line would be worse than none.

use crate::build::{Library, OWN};
use crate::error::Error;
use crate::film::Film;
use crate::foreign::{advice, measured, readings, says_nothing, Known};
use crate::meant::closeness;
use crate::pieces::{pieces, Piece};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Lines that are looked into. Whoever has more mistakes in a film has to begin with some of them.
const LINES: usize = 12;
/// One definition may need another one to be seen, so many deep.
const DEEP: usize = 6;

/// What is indented under one of these is not looked at, so there any line would seem to be right.
const DEAF: &[&str] = &["film", "fade", "sound", "music"];

/// Looked through so often: with one mistake gone others come to light.
const ROUNDS: usize = 3;

/// The mistakes in the film `text`, and how the lines should read in which they are.
pub fn mend(text: &str, mut errors: Vec<Error>) -> Vec<Error> {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let mut wrong: BTreeSet<usize> = errors.iter().filter_map(|e| own(e, lines.len())).collect();
    let mut told: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut hidden: Vec<Error> = vec![];
    let mut stuck: BTreeSet<usize> = BTreeSet::new();
    for _ in 0..ROUNDS {
        // A line may speak of something that another one is to bring.
        let mut left = usize::MAX;
        while wrong.len() < left {
            left = wrong.len();
            for k in wrong.iter().copied().take(LINES).collect::<Vec<_>>() {
                let film = Lines::of(&lines, &wrong);
                let all = film.readings(k);
                let some = !all.is_empty();
                let ways: Vec<String> = all.into_iter().filter(|way| film.fits(k, way)).map(|way| film.named(k, way)).collect();
                if ways.is_empty() && some || film.block(k).len() > 1 {
                    stuck.insert(k);
                }
                if let [one] = &ways[..] {
                    lines[k] = one.clone();
                    wrong.remove(&k);
                }
                told.insert(k, ways);
            }
        }
        let film = Lines::of(&lines, &wrong);
        let whole = Film::compile(&film.text(|k| film.is_sound(k))).err().unwrap_or_default();
        // To lay out all of it may take long. What stands around a line that is still wrong may
        // not have been looked at yet.
        let near = wrong.intersection(&stuck).flat_map(|k| {
            let near = film.near(*k);
            faults(&film.text(|i| i != *k && near.contains(&i)))
        });
        let more: Vec<Error> = whole.into_iter().chain(near).collect();
        // They have to go together as well. What lacks a line that is missing is not wrong.
        let missing: HashSet<String> = wrong.iter().flat_map(|k| names(&lines[*k])).collect();
        let mut new = false;
        for e in more {
            let Some(k) = own(&e, lines.len()) else { continue };
            if told.get(&k).is_some_and(|ways| ways.len() == 1) {
                told.insert(k, vec![]);
            } else if !told.contains_key(&k) && !words(&lines[k]).any(|w| missing.contains(&w)) && wrong.insert(k) {
                hidden.push(e);
                new = true;
            }
        }
        if !new {
            break;
        }
    }
    // What came to light is told only if it can be put right: the rest may come of other mistakes.
    let found = hidden.len();
    hidden.retain(|e| told.get(&(e.span.line as usize - 1)).is_some_and(|ways| ways.len() == 1));
    errors.append(&mut hidden);
    if found > 0 {
        errors.sort_by_key(|e| (e.span.file != OWN, e.span.line, e.span.col));
    }
    for (k, mut ways) in told {
        let Some(error) = errors.iter_mut().find(|e| own(e, lines.len()) == Some(k)) else { continue };
        let line = text.lines().nth(k).unwrap_or_default();
        if ways.is_empty() {
            let film = Lines::of(&lines, &wrong);
            if let Some(better) = film.knowing(k, |known| advice(line, &error.msg, known)) {
                error.msg = better;
            }
        } else if ways.len() == 1 && slipped(line, &ways[0]) {
            error.mended = ways.pop();
        }
        if let Some(more) = measured(line) {
            error.msg += &format!("; {more}");
        }
        if !ways.is_empty() {
            error.msg += &format!("; it may be read as: {}", ways.iter().map(|w| w.trim()).collect::<Vec<_>>().join(", or: "));
        }
    }
    errors
}

/// Does the one line become the other by slips of the hand alone: letters, capitals, gaps and signs,
/// with every word in its place?
fn slipped(said: &str, meant: &str) -> bool {
    let [said, meant] = [said, meant].map(|line| {
        let parts = line.split(|c: char| !(c.is_alphanumeric() || c == '.')).map(|w| w.trim_end_matches('.').to_lowercase());
        parts.filter(|w| !w.is_empty()).collect::<Vec<String>>()
    });
    let alike = |(a, b): (&String, &String)| a == b || closeness(a, b).is_some();
    said.concat() == meant.concat() || said.len() == meant.len() && said.iter().zip(&meant).all(alike)
}

/// All that is wrong with a film. Things are laid out for a shot, and only then is it said what is
/// wrong with them.
fn faults(text: &str) -> Vec<Error> {
    let film = if text.lines().any(is_shot) { Film::compile(text) } else { Film::compile(&format!("{text}\nshot 1s")) };
    film.map_or_else(|all| all, |film| film.proofread())
}

/// The line of the author's film that this is about, counted from 0.
fn own(e: &Error, lines: usize) -> Option<usize> {
    (e.span.file == OWN).then(|| (e.span.line as usize).wrapping_sub(1)).filter(|k| *k < lines)
}

/// The lines of a film, of which some are known to be wrong.
struct Lines<'a> {
    lines: &'a [String],
    broken: &'a BTreeSet<usize>,
    read: Vec<Line>,
}

/// What is asked of each line again and again.
struct Line {
    /// How far it is indented; nothing for one that says nothing.
    indent: Option<usize>,
    /// The line that it is indented under, and the one that all this stands in.
    outer: Option<usize>,
    top: usize,
    head: Option<String>,
    /// What it defines.
    defined: Option<String>,
    names: Vec<String>,
}

impl<'a> Lines<'a> {
    fn of(lines: &'a [String], broken: &'a BTreeSet<usize>) -> Lines<'a> {
        let mut read: Vec<Line> = vec![];
        // The lines that the next one may stand in.
        let mut open: Vec<usize> = vec![];
        for (i, line) in lines.iter().enumerate() {
            let text = line.trim_start();
            let indent = (!text.is_empty() && !text.starts_with("//")).then(|| line.len() - text.len());
            if let Some(own) = indent {
                while open.last().is_some_and(|o| read[*o].indent >= Some(own)) {
                    open.pop();
                }
            }
            let outer = open.last().copied().filter(|_| indent.is_some());
            let top = outer.map_or(i, |o| read[o].top);
            read.push(Line { indent, outer, top, head: head(line), defined: defined(line), names: names(line).collect() });
            if indent.is_some() {
                open.push(i);
            }
        }
        Lines { lines, broken, read }
    }

    /// What may be meant by line `k`, whether that is right or not.
    fn readings(&self, k: usize) -> Vec<String> {
        self.knowing(k, |known| readings(&self.lines[k], known))
    }

    /// What can be told with all that line `k` may speak of.
    fn knowing<T>(&self, k: usize, tell: impl FnOnce(&Known) -> T) -> T {
        let sound = self.text(|i| i != k && !self.broken.contains(&i));
        let film = Film::compile(&sound).ok();
        let none = Library::default();
        let names = self.lines.iter().enumerate().filter(|(i, _)| *i != k).flat_map(|(_, l)| names(l)).collect();
        tell(&Known { lib: film.as_ref().map_or(&none, |f| f.library()), names })
    }

    /// The text of those lines that are wanted; the others are empty. If something wanted is indented
    /// under one of these, another line stands for it: else it would belong to the one above.
    fn text(&self, wanted: impl Fn(usize) -> bool) -> String {
        let all = 0..self.lines.len();
        let over: HashSet<usize> = all.clone().filter(|i| wanted(*i)).flat_map(|i| std::iter::successors(self.outer(i), |o| self.outer(*o))).collect();
        let said = |i: usize| match &self.lines[i] {
            line if wanted(i) => line.clone(),
            line if over.contains(&i) => {
                let gap = &line[..line.len() - line.trim_start().len()];
                let shot = words(line).any(|w| w.eq_ignore_ascii_case("shot"));
                format!("{gap}{}", if shot { "shot 1s" } else { "group" })
            }
            _ => String::new(),
        };
        all.map(said).collect::<Vec<_>>().join("\n")
    }

    /// Is there nothing wrong with `way` in place of line `k`? It is tried with what it needs of
    /// the film and nothing else: all of it might take seconds.
    fn fits(&self, k: usize, way: &str) -> bool {
        let mut lines = self.lines.to_vec();
        lines[k] = way.into();
        let film = Lines::of(&lines, self.broken);
        let (needed, unmade) = film.needed(k);
        // Only a remark may say nothing.
        let says = !pieces(way).0.is_empty() || way.trim_start().starts_with("//");
        let heard = !self.outer(k).and_then(|o| head(&self.lines[o])).is_some_and(|h| DEAF.contains(&h.as_str()));
        let text = film.text(|i| needed.contains(&i));
        says && heard && faults(&unmade.map_or(text.clone(), |name| format!("{text}\n{name}"))).is_empty()
    }

    /// What line `k` needs, and the first few lines that are indented under it.
    fn near(&self, k: usize) -> HashSet<usize> {
        let (mut all, _) = self.needed(k);
        all.extend(self.block(k).take(LINES).filter(|i| self.is_sound(*i)));
        all
    }

    /// Line `k`, what it stands in, and every line that brings a name which one of these asks for.
    /// If it stands in a definition of which nobody makes one, its name comes with them: what is
    /// wrong in there shows only when one is made.
    fn needed(&self, k: usize) -> (HashSet<usize>, Option<String>) {
        let mut all = HashSet::new();
        let mut open = vec![k];
        open.extend(self.inner(k));
        // A definition is looked into only where one is made: a camera that looks at it does not.
        let mut at = k;
        let mut unmade = None;
        let mut enclosing = HashSet::new();
        for _ in 0..DEEP {
            let top = self.top(at);
            let Some(name) = self.read[top].defined.clone() else { break };
            enclosing.insert(top);
            let own = self.block(top);
            let Some(user) = (0..self.lines.len()).find(|i| !own.contains(i) && self.is_sound(*i) && makes(&self.lines[*i], &name)) else {
                let made = self.read[top].head.as_ref().is_some_and(|h| h == "def" || h == "set");
                unmade = Some(name).filter(|_| made);
                break;
            };
            open.push(user);
            at = user;
        }
        while let Some(i) = open.pop() {
            if !all.insert(i) {
                continue;
            }
            // What stands in a line that is wrong itself is seen without it.
            open.extend(std::iter::successors(self.outer(i), |o| self.outer(*o)).find(|o| self.is_sound(*o)));
            for word in words(&self.lines[i]) {
                // A thing may have the name of what defines it, and a camera looks at the thing.
                let seen = || (0..self.lines.len()).filter(|j| *j != i && self.is_sound(*j) && self.seen_from(*j, i));
                let named = seen().find(|j| self.read[*j].names.contains(&word));
                let made = seen().find(|j| self.read[*j].head.as_ref() == Some(&word));
                for j in named.into_iter().chain(made) {
                    if self.read[j].defined.is_some() && !enclosing.contains(&j) {
                        open.extend(self.block(j).filter(|b| self.is_sound(*b)));
                    } else {
                        open.push(j);
                    }
                }
            }
        }
        (all, unmade)
    }

    fn is_sound(&self, i: usize) -> bool {
        !self.broken.contains(&i)
    }

    fn indent(&self, i: usize) -> Option<usize> {
        self.read[i].indent
    }

    fn outer(&self, i: usize) -> Option<usize> {
        self.read[i].outer
    }

    fn top(&self, i: usize) -> usize {
        self.read[i].top
    }

    /// A line and all that is indented under it.
    fn block(&self, i: usize) -> std::ops::Range<usize> {
        let own = self.indent(i).unwrap_or(0);
        let end = (i + 1..self.lines.len()).find(|j| self.indent(*j).is_some_and(|n| n <= own));
        i..end.unwrap_or(self.lines.len())
    }

    /// The first two lines under this one: what is repeated may stand there, or what is cut and
    /// what cuts it.
    fn inner(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.block(i).skip(1).filter(|j| self.indent(*j).is_some() && self.is_sound(*j)).take(2)
    }

    /// Shots do not see into each other.
    fn seen_from(&self, j: usize, i: usize) -> bool {
        let top = self.top(j);
        top == j || top == self.top(i) || self.read[top].head.as_deref() != Some("shot")
    }

    /// The line `way` in place of line `k`, by the name that others know it by. If one of them is
    /// right, and speaks of a sphere, what is now a ball is still called so.
    fn named(&self, k: usize, way: String) -> String {
        let (Some(was), Some(is)) = (head(&self.lines[k]), head(&way)) else { return way };
        let asked = || (0..self.lines.len()).any(|i| i != k && self.is_sound(i) && words(&self.lines[i]).skip(1).any(|w| w == was));
        let kept = names(&way).next().is_some() || words(&way).any(|w| w == was);
        if was == is || kept || says_nothing(&was) || !was.chars().all(char::is_alphanumeric) || !asked() {
            return way;
        }
        let text = way.trim_start();
        format!("{}{was} = {text}", &way[..way.len() - text.len()])
    }
}

/// The name that a line defines.
fn defined(line: &str) -> Option<String> {
    let (said, _) = pieces(line);
    let defines = said.first().is_some_and(|p| ["def", "mat", "mod", "set", "fixture"].contains(&p.text.as_str()));
    said.get(1).filter(|_| defines).map(|p| p.text.clone())
}

/// The words of a line.
fn words(line: &str) -> impl Iterator<Item = String> {
    pieces(line).0.into_iter().filter(Piece::is_word).map(|p| p.text)
}

/// Is one of these made by the line, or several? `mark`, `a = mark`, `row 3 mark` and `drop mark`.
fn makes(line: &str, name: &str) -> bool {
    let (said, _) = pieces(line);
    said.iter().enumerate().any(|(i, p)| p.is(name) && (i < 2 || !said[i - 1].is_word()))
}

/// What a line begins with, behind the name that it gives.
fn head(line: &str) -> Option<String> {
    let (said, _) = pieces(line);
    let named = said.get(1).is_some_and(|p| p.is("=")) as usize * 2;
    said.into_iter().nth(named).filter(Piece::is_word).map(|p| p.text)
}

fn is_shot(line: &str) -> bool {
    head(line).is_some_and(|h| h == "shot")
}

/// Names that a line gives to things and values.
fn names(line: &str) -> impl Iterator<Item = String> {
    let (said, _) = pieces(line);
    let first = said.first().map_or(String::new(), |p| p.text.clone());
    let all = match first.as_str() {
        "def" | "mat" | "mod" | "set" | "fixture" => said.iter().skip(1).take_while(|p| !p.is(":")).filter(|p| p.is_word()).map(|p| p.text.clone()).collect(),
        "for" => said.get(1).map(|p| p.text.clone()).into_iter().collect(),
        _ if said.get(1).is_some_and(|p| p.is("=")) => vec![first],
        _ => said.windows(2).filter(|w| w[0].is("as")).map(|w| w[1].text.clone()).collect::<Vec<_>>(),
    };
    all.into_iter()
}
