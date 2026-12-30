//! Where the definitions of the library stand in its files. There are some six hundred, and a film
//! needs a few dozen. What it does not need shall cost it nothing, so they are found while the
//! program is built.

use crate::ast::{Def, Span, StmtKind};
use crate::film::STD;
use crate::lexicon::Kind;
use crate::parse::parse_from;
use em_base::hash;
use std::rc::Rc;

/// What the first line of a definition begins with, and what it defines.
const HEADS: [(&str, Kind); 5] =
    [("def ", Kind::Thing), ("mat ", Kind::Material), ("mod ", Kind::Treatment), ("set ", Kind::Place), ("fixture ", Kind::Light)];
/// If the next line begins with this, it is a look.
const LOOK: &str = "  look ";

/// The lines of a definition, down to those of the next one.
#[derive(Copy, Clone)]
struct Passage {
    kind: Kind,
    file: u16,
    line: u32,
    /// Where it begins in the text of its file.
    start: usize,
    /// Where its name begins there, and where that ends.
    name: (usize, usize),
}

/// How many definitions there are.
pub(crate) const COUNT: usize = FOUND.1;
static ALL: [Passage; COUNT] = *FOUND.0.first_chunk().unwrap();
const FOUND: ([Passage; MOST], usize) = found();
/// Room for all of them; if it runs out, the program does not build.
const MOST: usize = 1000;

/// Look through all files.
const fn found() -> ([Passage; MOST], usize) {
    let mut all = [Passage { kind: Kind::Thing, file: 0, line: 0, start: 0, name: (0, 0) }; MOST];
    let (mut n, mut file) = (0, 0);
    while file < STD.len() {
        let text = STD[file].1.as_bytes();
        let (mut at, mut line) = (0, 1);
        while at < text.len() {
            let next = next_line(text, at);
            if text[at].is_ascii_alphabetic() {
                let mut h = 0;
                while !goes_on(text, at, HEADS[h].0) {
                    h += 1;
                    assert!(h < HEADS.len(), "the library has definitions and nothing else");
                }
                let kind = if goes_on(text, next, LOOK) { Kind::Look } else { HEADS[h].1 };
                let name = at + HEADS[h].0.len();
                all[n] = Passage { kind, file: file as u16 + 1, line, start: at, name: (name, end_of_name(text, name)) };
                n += 1;
            }
            (at, line) = (next, line + 1);
        }
        file += 1;
    }
    (all, n)
}

const fn next_line(text: &[u8], mut at: usize) -> usize {
    // The search is spent almost wholly in this loop, and the compiler, which carries it out,
    // would take twice as long with a call in it.
    let end = text.len();
    while at < end && text[at] != b'\n' {
        at += 1;
    }
    at + 1
}

const fn end_of_name(text: &[u8], mut at: usize) -> usize {
    while at < text.len() && (text[at].is_ascii_alphanumeric() || text[at] == b'_') {
        at += 1;
    }
    at
}

/// Does the text go on with `words` from there?
const fn goes_on(text: &[u8], at: usize, words: &str) -> bool {
    let words = words.as_bytes();
    let mut i = 0;
    while i < words.len() && at + i < text.len() && text[at + i] == words[i] {
        i += 1;
    }
    i == words.len()
}

/// Their numbers by name: each stands at the first free place from `place` on.
static BY_NAME: [u16; ROOM] = by_name();
const ROOM: usize = 2 * MOST;
const FREE: u16 = u16::MAX;

const fn by_name() -> [u16; ROOM] {
    let mut all = [FREE; ROOM];
    let mut n = 0;
    while n < COUNT {
        let mut at = place(ALL[n].kind, ALL[n].name());
        while all[at] != FREE {
            at = (at + 1) % ROOM;
        }
        all[at] = n as u16;
        n += 1;
    }
    all
}

const fn place(kind: Kind, name: &str) -> usize {
    (hash::bytes64(name.as_bytes()) as usize).wrapping_add(kind as usize) % ROOM
}

/// The number of the definition of this name and kind.
pub(crate) fn find(kind: Kind, name: &str) -> Option<usize> {
    let from = place(kind, name);
    let there = (0..ROOM).map(|k| BY_NAME[(from + k) % ROOM]).take_while(|&n| n != FREE);
    there.map(usize::from).find(|&n| ALL[n].kind == kind && ALL[n].name() == name)
}

/// The names of all definitions of a kind, and where they stand.
pub(crate) fn names<'a>(kind: Kind) -> impl Iterator<Item = (&'a str, Span)> {
    ALL.iter().filter(move |p| p.kind == kind).map(|p| (p.name(), p.span()))
}

/// Read a definition. No film has to be told of mistakes in it: a test reads them all.
pub(crate) fn read(number: usize) -> Rc<Def> {
    let p = &ALL[number];
    let next = ALL.get(number + 1).filter(|n| n.file == p.file);
    let end = next.map_or(p.text().len(), |n| n.start);
    let read = parse_from(&p.text()[p.start..end], p.file, p.line).unwrap_or_else(|e| panic!("{e:?}"));
    let (StmtKind::Def(d) | StmtKind::Mat(d) | StmtKind::Mod(d)) = &read[0].kind else { unreachable!("{} is no definition", p.name()) };
    d.clone()
}

impl Passage {
    /// The whole of its file.
    const fn text(&self) -> &'static str {
        STD[self.file as usize - 1].1
    }

    const fn name(&self) -> &'static str {
        self.text().split_at(self.name.1).0.split_at(self.name.0).1
    }

    fn span(&self) -> Span {
        Span { file: self.file, line: self.line, col: 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Role;
    use crate::look::is_look;
    use crate::parse::parse;

    #[test]
    fn every_definition_is_found_and_reads_alone_as_it_does_in_its_file() {
        let mut n = 0;
        for (i, (_, text)) in STD.iter().enumerate() {
            for s in parse(text, i as u16 + 1).unwrap() {
                let (kind, d) = match &s.kind {
                    StmtKind::Mat(d) => (Kind::Material, d),
                    StmtKind::Mod(d) => (Kind::Treatment, d),
                    StmtKind::Def(d) if is_look(d) => (Kind::Look, d),
                    StmtKind::Def(d) if d.role == Role::Place => (Kind::Place, d),
                    StmtKind::Def(d) if d.role == Role::Fixture => (Kind::Light, d),
                    StmtKind::Def(d) => (Kind::Thing, d),
                    _ => panic!("{s:?} is no definition"),
                };
                assert_eq!(find(kind, &d.name), Some(n), "{} in {}", d.name, STD[i].0);
                assert_eq!(ALL[n].span(), d.span);
                // With all its lines and columns, which messages cite.
                assert_eq!(format!("{:?}", read(n)), format!("{d:?}"));
                n += 1;
            }
        }
        let listed = [Kind::Thing, Kind::Material, Kind::Treatment, Kind::Place, Kind::Light, Kind::Look].map(|k| names(k).count());
        assert_eq!((n, listed.iter().sum()), (COUNT, COUNT));
        assert!(find(Kind::Thing, "oak").is_none() && find(Kind::Material, "").is_none());
    }
}
