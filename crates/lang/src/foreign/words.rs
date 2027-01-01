//! What is written with other words: in capitals, with a slip, in plain English.

use super::order::{is_time, NUMBERS};
use super::settings;
use super::signs::UNITS;
use super::{Known, Line, WAYS};
use crate::arrange::ARRANGE;
use crate::eval::named_color;
use crate::instead::{self, Other};
use crate::meant::sure;
use crate::pieces::Piece;
use crate::{shades, whereabouts};

/// Words that are written otherwise: in capitals, apart, together, by another name of a colour, or
/// with a slip of the hand.
pub(super) fn spelling(all: Line, known: &Known) -> Vec<Line> {
    let mut ways: Vec<Line> = vec![vec![]];
    let mut i = 0;
    while let Some(p) = all.get(i) {
        let next = all.get(i + 1).filter(|n| n.is_word() && n.spaced && p.is_word());
        let (said, used) = match next.and_then(|n| together(&p.text, &n.text, known)) {
            Some(whole) => (vec![whole], 2),
            None if p.is_word() => (otherwise(&p.text, known), 1),
            None => (vec![p.text.clone()], 1),
        };
        let with = |w: &Line, s: &String| w.iter().cloned().chain(s.split(' ').enumerate().map(|(k, s)| Piece { text: s.into(), spaced: p.spaced || k > 0 })).collect();
        ways = ways.iter().flat_map(|w| said.iter().map(move |s| with(w, s))).take(WAYS).collect();
        i += used;
    }
    ways
}

/// Two words that are one here: `tea towel`, `light blue`.
fn together(a: &str, b: &str, known: &Known) -> Option<String> {
    let [a, b] = [a, b].map(str::to_lowercase);
    let whole = [format!("{a}{b}"), format!("{a}_{b}")];
    let ours = whole.iter().find(|w| known.begins(w) || known.quality(w) || known.lib.fixtures.contains_key(w.as_str()));
    ours.cloned().or_else(|| shades::find(&whole[0]))
}

/// How a word is written here; itself if that is not known.
fn otherwise(said: &str, known: &Known) -> Vec<String> {
    let word = said.to_lowercase();
    let stop = word.starts_with('f') && word[1..].starts_with(|c: char| c.is_ascii_digit());
    if known.has(said) || said.len() < 2 || stop {
        return vec![said.into()];
    }
    // `wineGlass` and `wine-glass`
    let mut apart = String::new();
    for c in said.chars() {
        if c.is_uppercase() && !apart.is_empty() {
            apart.push('_');
        }
        apart.extend(if c == '-' { '_' } else { c }.to_lowercase());
    }
    let whole = apart.replace('_', "");
    if let Some(other) = [word.clone(), apart, whole].into_iter().find(|w| known.has(w) || instead_of(w)) {
        return vec![other];
    }
    if let Some(shade) = shades::find(&word) {
        return vec![shade];
    }
    // `brushed_steel`
    let parts: Vec<&str> = said.split(['_', '-']).collect();
    if parts.len() == 2 && parts.iter().all(|w| known.quality(w)) {
        return vec![format!("{} {}", parts[1], parts[0])];
    }
    // `bottom-left`
    if parts.len() == 2 && parts.iter().all(|w| whereabouts::is_ours(w) && !known.quality(w)) {
        return vec![parts.join(" ")];
    }
    let near = if known.one(&word).is_some() || is_foreign(&word) { vec![] } else { slipped(&word, known) };
    if near.is_empty() { vec![said.into()] } else { near }
}

fn instead_of(word: &str) -> bool {
    [instead::LINES, instead::QUALITIES, instead::SHOTS, instead::LIGHTS].iter().any(|t| instead::find(t, &[word]).is_some())
}

/// Is it a word that one of the steps below knows what to do with?
fn is_foreign(word: &str) -> bool {
    let phrases = [BEGINNING, ARTICLES, LEADING, FILLING, PLACE].into_iter().flatten().chain(WHERE.iter().map(|w| &w.0));
    let numbers = NUMBERS.iter().map(|n| n.0).chain(UNITS.iter().map(|u| u.0));
    phrases.flat_map(|p| p.split(' ')).chain(settings::names()).chain(numbers).any(|w| w == word)
}

/// The words that were meant by one with a slip in it.
fn slipped(word: &str, known: &Known) -> Vec<String> {
    let lib = known.lib;
    let shelves = [&lib.defs, &lib.mats, &lib.mods, &lib.looks, &lib.sets, &lib.fixtures];
    let words = shelves.into_iter().flat_map(|s| s.keys()).chain(whereabouts::words().map(|w| w as &str)).chain(known.names.iter().map(|n| n.as_str()));
    sure(word, words).into_iter().map(String::from).collect()
}

/// Words that say nothing here. The first are left out at the beginning of a line only, `LEADING`
/// only further on, and all but `FILLING` only if something comes behind them.
const BEGINNING: &[&str] = &["the", "there is", "there are", "it is", "it's", "with", "add", "create", "place", "put", "make", "draw", "insert", "spawn", "show", "use", "render", "new", "let", "var", "const", "object", "mesh", "prop", "model"];
const ARTICLES: &[&str] = &["a", "an"];
const LEADING: &[&str] = &["made of", "made from", "made out of", "that is", "which is", "is", "are", "has", "having", "colored", "coloured", "in color", "in colour"];
const FILLING: &[&str] = &["standing", "sitting", "lying", "resting", "placed", "located", "positioned", "center true", "centre true", "true"];

/// Is it a word that is left out?
pub(crate) fn says_nothing(word: &str) -> bool {
    [BEGINNING, ARTICLES, LEADING, FILLING].into_iter().flatten().any(|w| *w == word)
}

/// In front of a place these say only that it is one.
const PLACE: &[&str] = &["scene", "background", "backdrop", "setting", "location", "environment", "place", "in", "room", "inside"];
/// The point that others have a name for.
const MIDDLE: &[&str] = &["in the center", "in the centre", "in the middle", "at the center", "at the centre", "at the middle", "at the origin", "in center", "in centre", "at center", "at centre", "at origin", "on center", "centered", "centred"];
/// Other words for where a thing is.
const WHERE: &[(&str, &str)] = &[("upon", "on"), ("atop", "on"), ("ontop of", "on"), ("ontop", "on"), ("on top", "on"), ("onto", "on"), ("above of", "above"), ("underneath", "under"), ("alongside", "beside"), ("adjacent to", "beside"), ("inside of", "in")];
/// What stands in a cup or a bowl. A line that has one of these in front of a thing does not say
/// what the thing is made of: a coffee table is not.
pub(super) const POURED: &[&str] = &["water", "soda", "coffee", "tea", "wine", "whitewine", "rose", "beer", "whisky", "cola", "honey", "syrup", "oil", "ink", "milk", "juice", "cream", "chocolate", "caramel", "soap", "ice", "air", "bubble", "crystal"];

/// Words of other languages, and those that say nothing.
pub(super) fn words(mut all: Line, known: &Known) -> Vec<Line> {
    if all.len() > 1 && all[0].is("cone") {
        all[0].text = "cylinder".into();
        all.extend([Piece::new("top"), Piece::new("0")]);
    }
    let mut ways: Vec<Line> = vec![vec![]];
    let mut i = 0;
    let mut head = String::new();
    while let Some(p) = all.get(i) {
        let ahead = all[i..].iter().take_while(|p| p.is_word()).take(5).map(|p| p.text.as_str()).collect();
        let here = Spot { known, all: &all, i, ahead, head: &head, alone: all.len() == 1, first: ways[0].is_empty(), said: &ways[0] };
        if here.is_open() {
            return vec![];
        }
        let (said, used) = here.said_here();
        let begun = said[0].split(' ').next().filter(|w| head.is_empty() && known.begins(w)).map(String::from);
        let piece = |s: &str| s.split(' ').filter(|s| !s.is_empty()).enumerate().map(|(k, s)| Piece { text: s.into(), spaced: p.spaced || k > 0 }).collect::<Line>();
        ways = ways.iter().flat_map(|w| said.iter().map(|s| [w.clone(), piece(s)].concat())).take(WAYS).collect();
        head = begun.unwrap_or(head);
        i += used;
    }
    // Some say how high a cylinder is before they say how wide.
    let bare = |k: usize| all.get(k).is_some_and(|p| p.number().is_some());
    let second = if all.get(2).is_some_and(|p| p.is(",")) { 3 } else { 2 };
    if all.first().is_some_and(|p| p.is("cylinder")) && bare(1) && bare(second) {
        let mut other = ways[0].clone();
        other[1].text = all[second].text.clone();
        other[second].text = all[1].text.clone();
        ways.push(other);
    }
    ways
}

/// A word of a line that is gone through from left to right.
struct Spot<'a> {
    known: &'a Known<'a>,
    all: &'a [Piece],
    i: usize,
    /// The word and those that follow it.
    ahead: Vec<&'a str>,
    /// What the line is about, if it has been said already.
    head: &'a str,
    /// Whether it is all that there is.
    alone: bool,
    /// Whether only words that say nothing stand before it.
    first: bool,
    /// What has been made of those before it.
    said: &'a [Piece],
}

impl<'a> Spot<'a> {
    /// How many words the phrase has with which the line goes on here.
    fn begins(&self, phrase: &str) -> Option<usize> {
        let words: Vec<&str> = phrase.split(' ').collect();
        let same = self.ahead.len() >= words.len() && words.iter().zip(&self.ahead).all(|(a, b)| b.eq_ignore_ascii_case(a));
        same.then_some(words.len())
    }

    fn is(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.all[self.i].is(w))
    }

    /// The word behind it, if it is one of those.
    fn next(&self, fits: impl Fn(&str) -> bool) -> bool {
        self.ahead.get(1).is_some_and(|w| fits(w))
    }

    /// Is nothing known that says the same? Of some things nothing can be made here, and which of
    /// several is meant shows only if nothing else is said.
    fn is_open(&self) -> bool {
        let Some((other, n)) = self.row() else { return false };
        let begins = self.ahead.first().is_some_and(|w| self.known.begins(w));
        match other.same.len() {
            0 => n > 1 && !self.counted() || self.alone && !begins,
            // The ground is not put somewhere.
            1 => ["ground", "sky"].iter().any(|w| other.same[0].split(' ').next() == Some(w)) && self.all.iter().any(|p| p.is("at")),
            _ => self.first && !begins && self.i + n < self.all.len(),
        }
    }

    /// Is it said how many of it there are?
    fn counted(&self) -> bool {
        let number = |p: &Piece| !p.numbers().is_empty() || NUMBERS.iter().any(|n| p.is(n.0));
        self.i.checked_sub(1).is_some_and(|k| number(&self.all[k]))
    }

    /// What the table for this place has for the words here.
    fn row(&self) -> Option<(&'static Other, usize)> {
        let table: &'static [Other] = match self.head {
            "" => instead::LINES,
            "shot" | "camera" => instead::SHOTS,
            "light" => instead::LIGHTS,
            head if whereabouts::is_statement(head) => instead::REST,
            _ => instead::QUALITIES,
        };
        // A thing may be named further down as well.
        let thing = |(o, _): &(&'static Other, usize)| !self.first && o.same.iter().all(|s| !s.contains(' ')) && !whereabouts::is_ours(self.ahead[0]);
        instead::find(table, &self.ahead).or_else(|| instead::find(instead::LINES, &self.ahead).filter(thing))
    }

    /// The same, if something else can be said for them. Before it is known what a line is about
    /// it may be a quality.
    fn other(&self) -> Option<(&'static Other, usize)> {
        let before = if self.all.iter().any(|p| p.is("shot")) { instead::SHOTS } else { instead::QUALITIES };
        let (other, n) = self.row().or_else(|| instead::find(before, &self.ahead).filter(|_| self.head.is_empty() && !self.alone))?;
        let word = self.ahead[0];
        let ours = if self.first { self.known.begins(word) } else { self.known.has(word) && !(self.head == "light" && word == "spot") };
        // On what, or on whom?
        let open = other.same == ["on"] && self.ahead.len() == n;
        (!other.same.is_empty() && (n > 1 || !ours) && !open).then_some((other, n))
    }

    /// How many words here say nothing.
    fn empty(&self) -> Option<usize> {
        let known = self.known;
        // `spring,a` is a list, and in `60 40 a 1.6` stood something else.
        let article = self.is(ARTICLES) && self.ahead.len() > 1 && (self.first || self.all[self.i].spaced);
        let leading = BEGINNING.iter().filter(|_| self.first).chain(ARTICLES.iter().filter(|_| article)).chain(LEADING.iter().filter(|_| !self.first)).filter_map(|w| self.begins(w)).filter(|n| self.i + n < self.all.len());
        let filling = FILLING.iter().filter_map(|w| self.begins(w)).chain(leading).max();
        // `scene kitchen`, `kitchen scene`
        let before = self.first && self.next(|w| known.lib.sets.contains_key(w));
        let behind = !self.first && self.i + 1 == self.all.len() && known.lib.sets.contains_key(self.head);
        let place = self.is(PLACE) && (before || behind);
        filling.or((place || self.joins()).then_some(1))
    }

    /// Does the word only join what stands on both sides of it?
    fn joins(&self) -> bool {
        // `rack mug to plate`, `on mug for 3s`
        let racked = self.is(&["to"]) && self.said.iter().any(|w| w.is("rack"));
        let lasts = self.is(&["for"]) && self.head == "shot" && self.all.get(self.i + 1).is_some_and(is_time);
        // `wind from left`, `title "A" at the top`, `sound of rain`
        let its = |w: &&str| whereabouts::behind(w).iter().any(|b| b.split(' ').next() == Some(self.head));
        let between = self.is(&["from", "at", "in", "on", "of", "the"]) && ["wind", "title", "sound", "music"].contains(&self.head) && self.ahead.iter().skip(1).find(|w| **w != "the").is_some_and(its);
        // `mug in red`, `mug of steel`, `row of 5 mug`
        let coloured = self.is(&["in"]) && !self.first && self.next(|w| named_color(w).is_some());
        let made = self.is(&["of"]) && (ARRANGE.contains(&self.head) || self.next(|w| self.known.quality(w)) && !self.pours());
        racked || lasts || between || coloured || made
    }

    /// `cup of tea`
    fn pours(&self) -> bool {
        self.is(&["of"]) && self.next(|w| POURED.contains(&w)) && self.said.last().is_some_and(|l| self.known.thing(&l.text))
    }

    /// What is said here in our words, or what may be, and for how many words of the line.
    fn said_here(&self) -> (Vec<&'a str>, usize) {
        let itself = self.all[self.i].text.as_str();
        if self.ahead.is_empty() || self.known.names.contains(itself) {
            return (vec![itself], 1);
        }
        if let Some(n) = self.empty() {
            return (vec![""], n);
        }
        if let Some((o, n)) = self.other() {
            // `rain sound` is no rain: another word may be what the line is about.
            let itself = (n == 1 && self.first && self.ahead.len() > 1).then_some(itself);
            return (o.same.iter().copied().chain(itself).collect(), n);
        }
        if let Some((to, n)) = WHERE.iter().find_map(|(from, to)| Some((*to, self.begins(from)?))) {
            return (vec![to], n);
        }
        match MIDDLE.iter().filter_map(|w| self.begins(w)).max().filter(|_| self.known.thing(self.head)) {
            Some(n) => (vec!["at 0,0"], n),
            None => (vec![if self.pours() { "with" } else { itself }], 1),
        }
    }
}
