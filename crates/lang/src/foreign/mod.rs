//! How others say what a line of ours says: other languages for scenes, programming languages,
//! style sheets and plain English. From a line that is not understood come the lines of ours that
//! may have been meant. Each step goes by a way of writing, not by single lines, and leaves alone
//! what it does not know. Whether what comes out is right is for the compiler to say.

mod advice;
mod order;
mod settings;
mod signs;
mod space;
mod words;

use crate::arrange::ARRANGE;
use crate::build::{is_taken, Library};
use crate::eval::named_color;
use crate::pieces::{line, pieces, Piece};
use crate::{idiom, lamps, prims, shades, whereabouts};
pub(crate) use advice::{advice, measured};
use order::{aimed, count, order, places};
use settings::{across, apart, axes, bound, dwarfed, moved, settings, sides, spun, times, tinted, turned};
use signs::{brackets, clock, closed, colours, edges, letters, listed, owned, units, FORMATS};
use space::space;
use std::collections::HashSet;
pub(crate) use words::says_nothing;
use words::{spelling, words};

/// So many ways to read a line are looked into at most.
const WAYS: usize = 12;

/// What one can speak of in a film.
pub(crate) struct Known<'a> {
    pub lib: &'a Library,
    /// Names that the film gives to things and values.
    pub names: HashSet<String>,
}

type Line = Vec<Piece>;
type Step = fn(Line, &Known) -> Vec<Line>;

const STEPS: &[Step] = &[edges, owned, closed, units, brackets, letters, spelling, words, apart, moved, turned, bound, spun, tinted, settings, times, across, axes, sides, count, order, aimed, places];

/// The lines of ours that this one may be, none of them if it is one of ours itself.
pub(crate) fn readings(text: &str, known: &Known) -> Vec<String> {
    let mut all = ways(text, known);
    // `cup # up 8`: a remark for some, and for others a sign that has slipped in.
    let whole = text.split_once(" # ").filter(|(before, _)| !before.trim().is_empty() && pieces(before).0 == pieces(text).0).map(|(before, rest)| format!("{before} {rest}"));
    if let Some(whole) = whole {
        all.extend(ways(&whole, known));
        all.push(whole);
    }
    all.sort();
    all.dedup();
    all
}

fn ways(text: &str, known: &Known) -> Vec<String> {
    let (said, remark) = pieces(text);
    let said = listed(colours(said));
    let indent = &text[..text.len() - text.trim_start().len()];
    // What a definition begins with has a grammar by itself, and so has a formula.
    let defines = said.first().is_some_and(|p| ["def", "mat", "mod", "set", "fixture", "for", "if", "else"].contains(&p.text.as_str()));
    let (name, rest) = named(said.clone());
    let body = rest.clone();
    let mut ways = vec![rest];
    // `set kitchen` makes a place of one's own.
    if said.len() == 2 && said[0].is("set") && known.lib.sets.contains_key(&said[1].text) {
        ways[0].remove(0);
    }
    if !defines {
        for step in STEPS {
            ways = ways.into_iter().flat_map(|w| step(w, known)).take(WAYS).collect();
        }
    }
    ways.retain(|w| keeps(&said[name.len()..], w));
    let mut ways: Vec<Line> = ways.into_iter().flat_map(|w| space(&body, w)).filter(|w| !dwarfed(w, known)).collect();
    ways.iter_mut().for_each(|w| drop(w.splice(0..0, name.clone())));
    let remark = remark.map_or(String::new(), |r| format!("// {}", r.trim_start_matches(['#', '/', '*', ' '])));
    let written = |w: Line| [line(&w), remark.clone()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("  ");
    // With nothing but wider gaps it is the same line.
    let same = |w: &String| w.split_whitespace().eq(text.split_whitespace());
    ways.into_iter().map(written).filter(|w| !same(w)).map(|w| format!("{indent}{w}")).collect()
}

/// The name that a line gives, with its sign, and what it is given to: `let hero = mug`.
fn named(mut said: Line) -> (Line, Line) {
    // `row=3 mug` names nothing.
    let sign = said.iter().position(|p| p.is("=")).filter(|k| *k > 0 && !ARRANGE.contains(&said[0].text.as_str()) && said.len() > k + 1 && said[k - 1].is_word());
    let (from, to) = match sign {
        Some(1) => (0, 2),
        Some(2) if ["let", "var", "const", "local", "auto"].iter().any(|w| said[0].is(w)) => (1, 3),
        _ => (0, 0),
    };
    let rest = said.split_off(to);
    (said.split_off(from), rest)
}

/// Is every number of the line in the other one too, and every text? A diameter may have become a
/// radius, and a part of 1 so many in a hundred.
fn keeps(said: &[Piece], other: &[Piece]) -> bool {
    let numbers = |all: &[Piece]| all.iter().flat_map(|p| p.numbers()).collect::<Vec<f32>>();
    let mut left = numbers(other);
    let clocks = said.iter().enumerate().filter(|(k, p)| clock(p, said.get(k + 1)).is_some()).map(|(k, _)| k).collect::<Vec<_>>();
    let plain: Line = said.iter().enumerate().filter(|(k, p)| !clocks.contains(k) && !FORMATS.iter().any(|f| p.is(f.0))).map(|(_, p)| p.clone()).collect();
    let all = numbers(&plain).into_iter().filter(|v| *v != 0.0).all(|v| {
        let alike = |o: f32| [0.5, 100.0].iter().any(|k| (v * k - o).abs() <= 2e-3 * o.abs());
        left.iter().position(|o| *o == v).or_else(|| left.iter().position(|o| alike(*o))).map(|i| left.remove(i)).is_some()
    });
    let text = line(other);
    // `"tomato"` may have become a colour in numbers.
    let shade = |t: &str| shades::any(t).is_some_and(|s| text.contains(&s));
    all && said.iter().filter(|p| p.is_text()).map(|p| p.text.trim_matches('"')).all(|t| text.contains(t) || shade(t))
}

impl Known<'_> {
    /// Can it be made, one or several of it?
    fn thing(&self, w: &str) -> bool {
        self.lib.defs.contains_key(w) || prims::find(w).is_some() || lamps::find(w).is_some()
    }
    /// Can a line begin with it?
    fn begins(&self, w: &str) -> bool {
        self.thing(w) || self.lib.sets.contains_key(w) || is_taken(w) || idiom::is_head(w)
    }
    /// Does it say what a thing is made of or looks like?
    fn quality(&self, w: &str) -> bool {
        self.lib.mats.contains_key(w) || self.lib.mods.contains_key(w) || named_color(w).is_some()
    }
    /// Does it say anything anywhere?
    fn has(&self, w: &str) -> bool {
        self.names.contains(w) || self.begins(w) || self.quality(w) || self.lib.looks.contains_key(w) || self.lib.fixtures.contains_key(w) || whereabouts::is_ours(w)
    }
    /// The one thing of which so many are wanted: a stack is not what is meant by three books.
    fn each<'w>(&self, w: &'w str) -> Option<&'w str> {
        w.strip_suffix('s').filter(|one| self.thing(one)).or_else(|| self.one(w))
    }
    /// The one thing of which it is several.
    fn one<'w>(&self, w: &'w str) -> Option<&'w str> {
        let ends = [w.strip_suffix('s'), w.strip_suffix("es")];
        ends.into_iter().flatten().find(|one| !self.thing(w) && self.thing(one)).or(IRREGULAR.iter().find(|i| i.0 == w).map(|i| i.1))
    }
}

/// Things that do not end in `s` where there are several.
const IRREGULAR: &[(&str, &str)] = &[("knives", "knife"), ("leaves", "dryleaf"), ("cherries", "cherry"), ("strawberries", "strawberry"), ("blueberries", "blueberry"), ("raspberries", "raspberry"), ("daisies", "daisy"), ("poppies", "poppy"), ("dice", "dice")];
