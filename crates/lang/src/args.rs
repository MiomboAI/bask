//! Sorting an object's arguments. Order is free: a word is recognised by what
//! it names, a bare value fills the next open parameter that takes its kind.

use crate::ast::{Arg, Expr, Span, Unit};
use crate::build::{Builder, Names, OWN};
use crate::error::{err, Error, Result};
use crate::eval::{named_color, COLORS, MIXED};
use crate::holes::Hole;
use crate::material::{amount, is_property, measure, misfit, MatRef, Sets};
use crate::meant::{no_such, unknown};
use crate::place::{Level, Place, RELATIONS};
use crate::sims::begins;
use crate::sizes::{self, Measure};
use crate::value::{Val, S};
use crate::worked::{meant, OPEN, WORKS};
use em_base::v3;
use std::collections::HashMap;

/// What a parameter accepts.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Want {
    /// A value of any kind.
    Value,
    /// A single number.
    Number,
    /// Up to so many lengths: `box 3,2,1`.
    Size(usize),
    /// Letters in quotes.
    Text,
    Color,
    /// A value, or a kind of thing: `from 8`, `from bottle`.
    Thing,
    /// A number seldom given, which has to be named.
    Named,
    /// Turned on by naming it.
    Switch,
    /// The same, to as much as the number behind it says, if there is one:
    /// `woods`, `woods 60m`.
    Amount,
    /// A material, or a colour or a treatment for the one it has.
    Mat,
    /// An expression over `p`.
    Field,
    /// One or more of them: `solid 9,9,9 A B cut C D`.
    Fields,
    /// See `holes`.
    Holes,
}

impl Want {
    /// May a value be meant for it that has no name in front?
    fn is_open(self) -> bool {
        matches!(self, Want::Value | Want::Number | Want::Size(_) | Want::Text | Want::Color)
    }

    /// Is that the kind of value it takes?
    pub fn suits(self, v: &Val) -> bool {
        match self {
            Want::Number | Want::Named | Want::Amount => matches!(v, Val::Num(..)),
            Want::Size(most) => matches!(v, Val::Num(..)) || matches!(v, Val::Vec(all) if all.len() <= most),
            Want::Text => matches!(v, Val::Text(_)),
            Want::Color => matches!(v, Val::Color(_)),
            Want::Value | Want::Thing => true,
            Want::Switch | Want::Mat | Want::Field | Want::Fields | Want::Holes => false,
        }
    }

    fn what(self) -> &'static str {
        match self {
            Want::Number | Want::Named | Want::Amount => "a number",
            Want::Size(2) => "one or two lengths",
            Want::Size(_) => "one to three lengths",
            Want::Text => "text in quotes",
            Want::Color => "a colour",
            Want::Mat => "a material, a colour or a treatment",
            Want::Field | Want::Fields => "an expression over p",
            Want::Value | Want::Thing | Want::Switch | Want::Holes => "a value",
        }
    }

    /// What it takes, and that `v` is not of that kind.
    fn refuses(self, v: &Val) -> String {
        match (self, v) {
            (Want::Size(_), Val::Vec(all)) => format!("{}, not {}", self.what(), all.len()),
            _ => format!("{}, not {}", self.what(), v.what()),
        }
    }
}

/// Where a value was written, and whether it is another one a moment later.
#[derive(Copy, Clone, Debug)]
pub struct Origin {
    pub at: Span,
    pub timed: bool,
}

/// Arguments of one statement, sorted.
#[derive(Default)]
pub struct Got {
    pub vals: HashMap<String, Val>,
    /// Where the line says so, for those that it gives a value.
    pub origins: HashMap<String, Origin>,
    /// Parameters that were turned on without a word about how much.
    pub plainly: Vec<String>,
    /// Kinds of things given to named parameters.
    pub things: HashMap<String, String>,
    pub points: Vec<Vec<f32>>,
    /// The points come from a formula and lie close together.
    pub traced: bool,
    pub fields: HashMap<String, (Expr, Span)>,
    pub holes: Vec<Hole>,
    /// Material for the whole object, if named, and edits to it.
    pub mat: Option<MatRef>,
    /// The material that goes by the same word as the kind that is asked for:
    /// `ground sand`.
    pub kind: Option<MatRef>,
    pub edits: MatRef,
    /// Materials given to named parameters; one without a name is an edit to
    /// what the parameter has.
    pub parts: HashMap<String, MatRef>,
    /// Remark by remark what was said for all of these.
    pub said: Vec<Said>,
    pub place: Place,
}

impl Got {
    fn put(&mut self, name: &str, v: Val, o: Origin) {
        self.vals.insert(name.into(), v);
        self.origins.insert(name.into(), o);
    }
}

/// One remark about a material, as it stands on the line.
#[derive(Clone)]
pub struct Said {
    pub at: Span,
    pub text: String,
    pub what: MatRef,
}

/// Words for how a thing leans and how large it is, and what their numbers
/// count.
pub(crate) const MEASURES: &[(&str, Unit)] = &[
    ("turn", Unit::Angle),
    ("tilt", Unit::Angle),
    ("scale", Unit::Percent),
    ("tall", Unit::Length),
    ("height", Unit::Length),
    ("wide", Unit::Length),
    ("width", Unit::Length),
    ("length", Unit::Length),
    ("size", Unit::Length),
    ("gap", Unit::Length),
];

/// Arguments as they were written.
pub(crate) fn written(args: &[Arg]) -> String {
    args.iter().map(|a| a.e.to_string()).collect::<Vec<_>>().join(" ")
}

/// The arguments of one line while they are sorted.
struct Line<'l> {
    head: &'l str,
    want: &'l [(String, Want)],
    /// It takes any number of points.
    points: bool,
    args: &'l [Arg],
    /// The one to be looked at next.
    i: usize,
    /// What the line can speak of.
    names: &'l Names,
    /// Words that have got their value.
    said: Vec<&'l str>,
    /// The parameter that was named last, if it takes several expressions.
    field: Option<&'l str>,
    /// Whether the value that was read last goes by the clock.
    timed: bool,
}

impl<'l> Line<'l> {
    fn here(&self) -> &'l Arg {
        &self.args[self.i]
    }

    fn next(&self) -> Option<&'l Arg> {
        self.args.get(self.i + 1)
    }

    /// The word at the cursor, if it is one.
    fn word(&self) -> Option<&'l str> {
        match self.args.get(self.i).map(|a| &a.e) {
            Some(Expr::Name(n)) => Some(n),
            _ => None,
        }
    }

    fn wants(&self, name: &str) -> Option<Want> {
        self.want.iter().find(|p| p.0 == name).map(|p| p.1)
    }

    /// Note that `word`, as written at `at`, gets its value. A second one
    /// would leave the first without effect.
    fn once(&mut self, word: &'l str, at: Span) -> Result<()> {
        if self.said.contains(&word) {
            return err(at, self.twice(word));
        }
        self.said.push(word);
        Ok(())
    }

    fn twice(&self, word: &str) -> String {
        format!("{} is given two values for {word}", self.head)
    }

    /// A number behind that of a place, as in `mug at 3 12`, may belong to it or
    /// be a size: refuse to choose.
    fn parted(&self) -> Result<()> {
        let is_number = |e: &Expr| matches!(e, Expr::Num(_, Unit::None | Unit::Length)) || matches!(e, Expr::Neg(k) if matches!(**k, Expr::Num(..)));
        match &self.args[self.i.saturating_sub(2)..=self.i] {
            [Arg { e: Expr::Name(w), .. }, a, b] if ["at", "turn", "tilt", "scale"].contains(&w.as_str()) && is_number(&a.e) && is_number(&b.e) => {
                let joined = if w == "turn" { String::new() } else { format!(", {w} {},{} is one place", a.e, b.e) };
                err(b.span, format!("is {} a size? Then it comes first: {} {0} {w} {}{joined}", b.e, self.head, a.e))
            }
            _ => Ok(()),
        }
    }

    /// The remark that ends at the cursor and began at argument `from`.
    fn remark(&self, from: usize, what: MatRef) -> Said {
        Said { at: self.args[from].span, text: written(&self.args[from..self.i]), what }
    }
}

impl Builder<'_> {
    pub(crate) fn arguments(
        &mut self,
        head: &str,
        want: &[(String, Want)],
        points: bool,
        args: &[Arg],
        names: &Names,
    ) -> Result<Got> {
        let mut g = Got::default();
        let mut l = Line { head, want, points, args, i: 0, names, said: vec![], field: None, timed: false };
        while l.i < args.len() {
            l.parted()?;
            // Own names come first: `cyl r 1` in an object with a radius `r`
            // is not `cyl` with `r` of 1. Then those about the place; what a
            // thing can be made of has the most.
            let known = self.parameter(&mut l, &mut g)?
                || self.posture(&mut l, &mut g)?
                || self.worked(&mut l, &mut g)?
                || self.relation(&mut l, &mut g)?
                || self.dress(&mut l, &mut g)?
                || self.positional(&mut l, &mut g)?
                || self.setting(&mut l, &mut g)?;
            if !known {
                return self.stranger(&l);
            }
        }
        Ok(g)
    }

    /// The value behind the word at the cursor.
    fn value(&mut self, l: &mut Line, word: &str) -> Result<Val> {
        let Some(a) = l.next() else { return err(l.here().span, format!("{word} needs a value behind it")) };
        l.i += 2;
        self.read(l, a)
    }

    fn read(&mut self, l: &mut Line, a: &Arg) -> Result<Val> {
        let (v, timed) = self.env.tracked(|env| env.value(&a.e, a.span))?;
        l.timed = timed;
        Ok(v)
    }

    /// The same for a number that counts in `unit`; one with another unit is
    /// a slip.
    fn measure(&mut self, l: &mut Line, word: &str, unit: Unit) -> Result<Val> {
        let counts = match unit {
            Unit::Angle => "degrees",
            Unit::Length => "a length",
            Unit::Time => "seconds",
            _ => "a number, 1 being as it is",
        };
        match l.next().filter(|a| is_odd(&a.e, unit)) {
            Some(a) => err(a.span, format!("{word} takes {counts}, not {}", a.e)),
            None => self.value(l, word),
        }
    }

    /// One of the parameters, with what is said about it.
    fn parameter(&mut self, l: &mut Line, g: &mut Got) -> Result<bool> {
        let Some(w) = l.word() else { return Ok(false) };
        let (here, next) = (l.here(), l.next());
        let at = here.span;
        let mine = self.env.own(w).is_some();
        let same = l.want.iter().find(|p| p.0 == *w);
        // `cyl h h` in an object with a height `h`: the next value is that of
        // the radius, so this must be meant by name.
        let twice = || {
            let next_open = l.want.iter().find(|p| p.1.is_open() && !g.vals.contains_key(&p.0));
            matches!(next, Some(Arg { e: Expr::Name(n), .. }) if n == w) && next_open.is_some_and(|p| !same_measure(&p.0, w))
        };
        let short = || l.want.iter().find(|p| same_measure(&p.0, w)).filter(|_| !mine || twice());
        let Some(p @ (name, kind)) = same.or_else(short) else { return Ok(false) };
        let valued = !matches!(kind, Want::Switch | Want::Mat | Want::Holes);
        // What it has been told already may be a setting of its material too,
        // and `rock wet` without a number asks for the treatment.
        let told = l.said.contains(&name.as_str()) && self.dressed_in(g, w);
        let treated = valued && !mine && self.lib.mods.contains_key(w) && !self.is_followed(l);
        if told || treated {
            return Ok(false);
        }
        // Variables called like the parameters are handed on, as in
        // `lantern lumens`, `gear teeth size` or `title say 2*high`.
        let hands_on = next.is_none_or(|a| match &a.e {
            Expr::Name(n) => self.env.get(n).is_none() || n != w && l.wants(n).is_some(),
            Expr::Str(_) => false,
            _ => *kind == Want::Text,
        });
        if valued {
            l.once(name, at)?;
        }
        if mine && hands_on && kind.is_open() {
            let v = self.read(l, here)?;
            l.i += 1;
            return give(g, p, v, Origin { at, timed: l.timed }).map(|_| true);
        }
        match kind {
            Want::Switch => {
                // A variable of that name says whether it is on.
                let set = self.env.own(w).map(|v| v.val.clone()).filter(|v| v.num().is_some());
                g.vals.insert(name.clone(), set.unwrap_or(Val::k(1.0)));
                if self.lib.mats.contains_key(w) {
                    g.kind = self.as_material(&l.here().e);
                }
                l.i += 1;
            }
            Want::Amount if !next.is_some_and(|a| self.is_amount(&a.e, l)) => {
                g.plainly.push(name.clone());
                l.i += 1;
            }
            Want::Thing if next.is_some_and(|a| self.kind(&a.e).is_some()) => {
                g.things.extend(next.and_then(|a| self.kind(&a.e)).map(|k| (name.clone(), k)));
                l.i += 2;
            }
            Want::Field | Want::Fields => {
                let Some(a) = next else { return err(at, format!("{w} needs an expression")) };
                g.fields.insert(name.clone(), (a.e.clone(), a.span));
                l.field = Some(name.as_str()).filter(|_| *kind == Want::Fields);
                l.i += 2;
            }
            Want::Holes => {
                let (holes, used) = self.holes(&l.args[l.i + 1..], at)?;
                g.holes.extend(holes);
                l.i += 1 + used;
            }
            Want::Mat => {
                let from = l.i;
                l.i += 1;
                let Some(m) = self.remark(l)? else {
                    let (at, not) = next.map_or((at, String::new()), |a| (a.span, format!(", not {}", a.e)));
                    return err(at, format!("{w} takes {}{not}", kind.what()));
                };
                g.said.push(l.remark(from, m.clone()));
                let all = g.parts.entry(name.clone()).or_default();
                *all = std::mem::take(all).over(m).map_err(|two| Error::new(at, format!("{w} is given two materials, {two}")))?;
            }
            // `say HELLO` is an easy slip.
            Want::Text if !next.is_some_and(|a| self.has_value(&a.e)) => {
                let (at, letters) = next.map_or((at, "A".into()), |a| (a.span, a.e.to_string()));
                return err(at, format!("{w} takes text in quotes: {w} \"{letters}\""));
            }
            _ => {
                let v = self.value(l, w)?;
                give(g, p, v, Origin { at: next.map_or(at, |a| a.span), timed: l.timed })?;
            }
        }
        Ok(true)
    }

    /// One remark about a material: its name, a treatment, or a colour.
    fn remark(&mut self, l: &mut Line) -> Result<Option<MatRef>> {
        let Some(Arg { e, span }) = l.args.get(l.i) else { return Ok(None) };
        if let Some(m) = self.as_material(e) {
            l.i += 1;
            return Ok(Some(m));
        }
        if let Some(t) = self.treatment(l)? {
            return Ok(Some(MatRef { mods: vec![t], ..MatRef::default() }));
        }
        if !self.has_value(e) {
            return Ok(None);
        }
        let c = self.env.value(e, *span)?;
        Ok(matches!(c, Val::Color(_)).then(|| {
            l.i += 1;
            MatRef { sets: vec![("color".into(), c)], ..MatRef::default() }
        }))
    }

    /// A treatment, how much of it, and what else is said about it: `stained
    /// .3 stain #a33`.
    fn treatment(&mut self, l: &mut Line) -> Result<Option<(String, Sets)>> {
        let Some(def) = l.word().and_then(|w| self.lib.mods.get(w)).cloned() else { return Ok(None) };
        let mut sets = vec![];
        if let Some(Arg { e: e @ Expr::Num(v, _), span }) = l.next() {
            let Some(first) = def.params.first() else {
                return err(*span, format!("{} is so or not, there is no {e} of it", def.name));
            };
            // Whoever wrote it knows best what it takes.
            if self.is_authors() && def.span.file != OWN {
                sizes::check(&def.name, &[*v], amount(first), None, *span, false)?;
            }
            sets.push((String::new(), Val::k(*v)));
            l.i += 1;
        }
        l.i += 1;
        let further = |n: &str| def.params.iter().skip(1).any(|p| p.name == n);
        while let Some(n) = l.word().filter(|n| further(n) && l.wants(n).is_none() && self.is_followed(l)) {
            sets.push((n.into(), self.value(l, n)?));
        }
        Ok(Some((def.name.clone(), sets)))
    }

    /// How it leans, how large it is, what it holds and whether it is let go.
    fn posture(&mut self, l: &mut Line, g: &mut Got) -> Result<bool> {
        let Some(w) = l.word() else { return Ok(false) };
        let (at, p) = (l.here().span, &mut g.place);
        if let Some((_, unit)) = MEASURES.iter().find(|m| m.0 == w) {
            if w != "turn" {
                l.once(w, at)?;
            }
            let v = self.measure(l, w, *unit)?.nums().unwrap_or_default();
            let (from, timed) = (l.args[l.i - 1].span, l.timed);
            if *unit == Unit::Length && self.is_authors() {
                let measure = if w == "gap" { Measure::Place } else { Measure::Length };
                sizes::check(w, &v, measure, None, from, timed)?;
            }
            match (w, &v[..]) {
                ("turn", [a]) => *p.turn.get_or_insert(0.0) += a,
                // One number leans to the right, two are x and z.
                ("tilt", [a]) => p.tilt = v3(0.0, 0.0, -a),
                ("tilt", [x, z] | [x, 0.0, z]) => p.tilt = v3(*x, 0.0, *z),
                ("tilt", _) => return err(at, "tilt takes degrees to the right, or about x and z: tilt 5, tilt 10,0"),
                // It may stand mirrored, but not on its head: that is below its foot.
                ("scale", [y] | [_, y, _]) if *y < 0.0 || v.contains(&0.0) && !timed => {
                    return err(from, format!("scale {}: 1 is as it is, more is larger; tilt 180 turns it over", l.args[l.i - 1].e));
                }
                ("scale", [k]) => p.scale = v3(*k, *k, *k),
                ("scale", [x, y, z]) => p.scale = v3(*x, *y, *z),
                ("scale", _) => return err(at, "scale takes one number, or one each for x, y and z"),
                ("gap", [d]) => p.gap = Some(v3(*d, *d, *d)),
                ("gap", [x, z]) => p.gap = Some(v3(*x, 0.0, *z)),
                ("gap", [x, y, z]) => p.gap = Some(v3(*x, *y, *z)),
                ("tall" | "height", [d]) => p.tall = Some(*d),
                ("wide" | "width" | "length", [d]) => p.wide = Some(*d),
                ("size", [d]) => p.size = Some(*d),
                _ => return err(at, format!("{w} takes a single number")),
            }
            return Ok(true);
        }
        match w {
            "at" => {
                l.once(w, at)?;
                match self.measure(l, w, Unit::Length)?.nums() {
                    Some(n) if n.len() <= 3 => {
                        sizes::check(w, &n, Measure::Place, None, l.args[l.i - 1].span, false)?;
                        p.at = Some(n);
                    }
                    _ => return err(at, "at takes x,z or x,y,z"),
                }
            }
            "with" => {
                l.once(w, at)?;
                p.with = Some(self.contents(l)?);
            }
            "loose" => {
                p.free.get_or_insert_with(Default::default);
                l.i += 1;
            }
            "push" | "spin" | "after" | "bounce" => {
                l.once(w, at)?;
                let v = if w == "after" { self.measure(l, w, Unit::Time)? } else { self.value(l, w)? };
                let free = p.free.get_or_insert_with(Default::default);
                match (w, v.num(), v.v3()) {
                    ("after", Some(t), _) => free.after = begins(t, at)?,
                    ("bounce", Some(b), _) => free.bounce = Some(b),
                    ("push", None, Some(v)) => free.push = v,
                    ("spin", None, Some(v)) => free.spin = v,
                    ("after" | "bounce", ..) => return err(at, format!("{w} takes a number")),
                    _ => return err(at, format!("{w} takes x,y,z")),
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// What is done to the whole of it, unless what it is made of has a setting of
    /// that name.
    fn worked(&mut self, l: &mut Line, g: &mut Got) -> Result<bool> {
        let Some(&(w, unit, or)) = l.word().and_then(|w| WORKS.iter().find(|m| m.0 == w)).filter(|m| !self.dressed_in(g, m.0)) else { return Ok(false) };
        let at = l.here().span;
        l.once(w, at)?;
        let v = match or.filter(|_| !l.next().is_some_and(|a| self.is_amount(&a.e, l))) {
            Some(v) => {
                l.i += 1;
                Some(v)
            }
            None => self.measure(l, w, unit)?.num(),
        };
        let Some(v) = v else { return err(at, format!("{w} takes a single number")) };
        let said = w == "hollow" && l.word() == Some(OPEN) && l.wants(OPEN).is_none();
        l.i += said as usize;
        // In something that may be open itself it is so when that is.
        let open = said && self.env.own(OPEN).is_none_or(|v| v.val.num() != Some(0.0));
        g.place.worked.push(meant(w, v, open).or_else(|msg| err(at, msg))?);
        Ok(true)
    }

    /// `with tea 70%`, `with water 4cm`: the liquid, and how full it is.
    fn contents(&mut self, l: &mut Line) -> Result<(MatRef, Level)> {
        let Some(m) = l.next().and_then(|a| self.own_material(&a.e).or_else(|| self.library_material(&a.e))) else {
            return err(l.here().span, "with takes a liquid, as in: glass with water 70%; a thing has a line of its own, as in: flower in vase");
        };
        l.i += 2;
        let Some(a) = l.args.get(l.i).filter(|a| self.is_amount(&a.e, l)) else { return Ok((m, Level::default())) };
        let v = self.env.value(&a.e, a.span)?;
        l.i += 1;
        match (v.num(), v.unit()) {
            (Some(d), Unit::Length) if d >= 0.0 => Ok((m, Level::Deep(d))),
            (Some(k), Unit::Percent) if (0.0..=1.0).contains(&k) => Ok((m, Level::Share(k))),
            // 70 can only be a percentage.
            (Some(k), Unit::None) if (0.0..=100.0).contains(&k) => Ok((m, Level::Share(if k > 1.0 { k * 0.01 } else { k }))),
            _ => err(a.span, format!("{} says how full it is, up to 100%: with {0} 70%", m.name)),
        }
    }

    /// Can this tell how much there is of what stands before it?
    fn is_amount(&self, e: &Expr, l: &Line) -> bool {
        match e {
            Expr::Name(n) => l.wants(n).is_none() && self.env.get(n).is_some_and(|v| matches!(v.val, Val::Num(..))),
            Expr::Call(f, _) => !MIXED.contains(&f.as_str()),
            Expr::Num(..) | Expr::Neg(_) | Expr::Bin(..) | Expr::Range(..) | Expr::Member(..) => true,
            Expr::Color(_) | Expr::Str(_) | Expr::Tuple(_) => false,
        }
    }

    /// `left mug`, `on table`: where it stands as seen from something else.
    fn relation(&mut self, l: &mut Line, g: &mut Got) -> Result<bool> {
        let Some(w) = l.word().filter(|w| RELATIONS.contains(w)) else { return Ok(false) };
        let target = match l.next() {
            Some(Arg { e: Expr::Name(n), .. }) if l.names.contains_key(n) => Some(n.clone()),
            Some(Arg { e: Expr::Name(n), span }) if self.is_object(n) => {
                return err(*span, format!("no {n} in this block: it sees what stands on the same thing, nothing outside of it"));
            }
            Some(Arg { e: Expr::Name(n), span }) if matches!(w, "on" | "in" | "under" | "above" | "beside") => {
                return err(*span, no_such("object", n, l.names.keys()));
            }
            None if matches!(w, "on" | "in") => return err(l.here().span, format!("{w} what?")),
            _ => None,
        };
        let at = l.here().span;
        l.i += 1 + target.is_some() as usize;
        g.place.relate(w, target).map_err(|msg| Error::new(at, msg))?;
        Ok(true)
    }

    /// What the whole of it is made of: a material, treatments, settings that
    /// the material takes.
    fn dress(&mut self, l: &mut Line, g: &mut Got) -> Result<bool> {
        let Some(w) = l.word() else { return Ok(false) };
        let from = l.i;
        if let Some(m) = self.as_material(&l.here().e) {
            if g.mat.is_some() {
                return err(l.here().span, format!("{} already has a material; {w} is a second one", l.head));
            }
            l.i += 1;
            g.said.push(l.remark(from, m.clone()));
            g.mat = Some(m);
            return Ok(true);
        }
        // A setting of the material wins over a variable of the same name, so
        // a definition can hand its parameters on: `melt melt`. It wins over a
        // treatment too: `rockface wet 30` is wet up to there.
        if self.dressed_in(g, w) && self.is_followed(l) {
            return self.setting(l, g);
        }
        let Some(t) = self.treatment(l)? else { return Ok(false) };
        g.said.push(l.remark(from, MatRef { mods: vec![t.clone()], ..MatRef::default() }));
        g.edits.mods.push(t);
        Ok(true)
    }

    /// Is `w` a setting that the material of the thing knows, or that whose
    /// place this one takes?
    fn dressed_in(&self, g: &Got, w: &str) -> bool {
        let main = g.mat.as_ref().or(g.kind.as_ref()).cloned().unwrap_or_else(|| self.skin.main());
        self.takes(&main.name, w) || main.instead.is_some_and(|m| self.takes(&m, w))
    }

    /// A setting of the material with its value: a property, or one that only
    /// the material knows about.
    fn setting(&mut self, l: &mut Line, g: &mut Got) -> Result<bool> {
        let Some(w) = l.word().filter(|w| is_property(w) || self.is_followed(l)) else { return Ok(false) };
        let from = l.i;
        let v = self.value(l, w)?;
        let at = l.args[from + 1].span;
        if w == "color" {
            in_steps(&v, at)?;
        }
        if let Some(takes) = misfit(w, &v) {
            return err(at, format!("{w} takes {takes}, not {}", v.what()));
        }
        if let Some(v) = v.nums().filter(|_| self.is_authors()) {
            sizes::check(w, &v, measure(w), None, at, l.timed)?;
        }
        set(l, g, from, w, v)?;
        Ok(true)
    }

    /// A value without a name in front of it.
    fn positional(&mut self, l: &mut Line, g: &mut Got) -> Result<bool> {
        let here @ Arg { e, span: at } = l.here();
        if !self.has_value(e) {
            return Ok(false);
        }
        l.i += 1;
        // Anything that reads `p` can only be a field: one more of those behind
        // `cut`, or else of the first.
        let field = l.want.iter().find(|p| l.field.map_or(matches!(p.1, Want::Field | Want::Fields), |f| p.0 == f));
        if let Some((name, kind)) = field.filter(|_| mentions(e, "p")) {
            match g.fields.get_mut(name) {
                None => drop(g.fields.insert(name.clone(), (e.clone(), *at))),
                Some((all, _)) if *kind == Want::Fields => *all = both(all, e),
                Some(_) => return err(*at, format!("{} takes one expression over p, and {e} is a second one", l.head)),
            }
            return Ok(true);
        }
        if l.points && self.is_curve(e) {
            g.points.extend(self.curve(e, *at)?);
            g.traced = true;
            return Ok(true);
        }
        let v = self.read(l, here)?;
        let from = Origin { at: *at, timed: l.timed };
        if let Val::Color(_) = v {
            in_steps(&v, *at)?;
            // Something with a colour of its own knows better where it goes.
            if l.wants("color").is_some_and(|w| w.suits(&v)) {
                l.once("color", *at)?;
                g.put("color", v, from);
                return Ok(true);
            }
            return set(l, g, l.i - 1, "color", v).map(|_| true);
        }
        if l.points && matches!(v, Val::Vec(_)) {
            let Some(point) = v.nums() else { return err(*at, "points must be constants") };
            g.points.push(point);
            return Ok(true);
        }
        let mut open = l.want.iter().filter(|p| p.1.is_open() && !g.vals.contains_key(&p.0));
        if let Some((name, kind)) = open.clone().find(|p| p.1.suits(&v)) {
            if matches!(kind, Want::Size(_)) && is_odd(e, Unit::Length) {
                return err(*at, format!("{} takes lengths, not {e}", l.head));
            }
            l.said.push(name);
            g.put(name, v, from);
            return Ok(true);
        }
        // `cyl 3,10` is `cyl 3 10`.
        if let Val::Vec(each) = &v {
            let numbers: Vec<_> = open.by_ref().filter(|p| p.1 == Want::Number).take(each.len()).map(|p| p.0.as_str()).collect();
            if numbers.len() == each.len() {
                l.said.extend(&numbers);
                numbers.into_iter().zip(each).for_each(|(name, x)| g.put(name, Val::Num(*x, Unit::None), from));
                return Ok(true);
            }
        }
        // `box 3 2 1` is `box 3,2,1`.
        if let Some(kind @ Want::Size(most)) = l.wants("size") {
            if is_odd(e, Unit::Length) {
                return err(*at, format!("{} takes lengths, not {e}", l.head));
            }
            let said = g.vals.get("size").map_or(vec![], Val::parts);
            let all = [said, v.parts()].concat();
            if all.len() > most {
                return err(*at, format!("{} takes {}", l.head, kind.refuses(&Val::Vec(all))));
            }
            if !v.parts().is_empty() {
                g.vals.insert("size".into(), Val::Vec(all));
                g.origins.entry("size".into()).and_modify(|o| o.timed |= l.timed);
                return Ok(true);
            }
        }
        let takes: Vec<&str> = l.want.iter().filter(|p| p.1.suits(&v)).map(|p| p.0.as_str()).collect();
        err(*at, match &takes[..] {
            [] => format!("{} takes no {}, so not {e}", l.head, if let Val::Text(_) = v { "text" } else { "bare value" }),
            all => format!("{} has no use for {e} here; its values are {}", l.head, all.join(" ")),
        })
    }

    /// Say that the word at the cursor means nothing here, and what would.
    fn stranger(&self, l: &Line) -> Result<Got> {
        let Arg { e, span } = l.here();
        let w = e.to_string();
        let before = l.i.checked_sub(1).map(|i| &l.args[i].e);
        if let Some(Expr::Name(r)) = before.filter(|b| matches!(b, Expr::Name(r) if RELATIONS.contains(&r.as_str()))) {
            return err(*span, format!("{r} of what? {}", no_such("object", &w, l.names.keys())));
        }
        let place = MEASURES.iter().map(|m| m.0).chain(WORKS.iter().map(|m| m.0)).chain(["at", "with", "loose", "push", "bounce"]).chain(RELATIONS.iter().copied());
        let made = self.lib.mats.keys().chain(self.lib.mods.keys()).chain(COLORS.iter().map(|c| c.0));
        err(*span, unknown(l.head, &w, l.want.iter().map(|p| p.0.as_str()), place.chain(made)))
    }

    /// Does a value stand behind the word at the cursor?
    fn is_followed(&self, l: &Line) -> bool {
        l.next().is_some_and(|a| self.has_value(&a.e))
    }

    /// Everything but a word that stands for nothing.
    pub(crate) fn has_value(&self, e: &Expr) -> bool {
        !matches!(e, Expr::Name(n) if !self.env.knows(n) && named_color(n).is_none())
    }

    /// The kind of thing an expression names.
    fn kind(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Name(n) if self.env.get(n).is_none() && self.is_object(n) => Some(n.clone()),
            _ => None,
        }
    }

    /// The material an expression names, seen from the current definition.
    pub(crate) fn as_material(&self, e: &Expr) -> Option<MatRef> {
        self.own_material(e).or_else(|| self.library_material(e).map(|m| self.skin.dress(m)))
    }

    /// A material that goes by this name in the definition.
    fn own_material(&self, e: &Expr) -> Option<MatRef> {
        let Expr::Name(n) = e else { return None };
        self.skin.part(n).cloned()
    }

    /// The same for all definitions, as it is by itself.
    pub(crate) fn library_material(&self, e: &Expr) -> Option<MatRef> {
        let Expr::Name(n) = e else { return None };
        self.lib.mats.contains_key(n).then(|| MatRef::named(n))
    }
}

/// Set property `name` of the material by the words from argument `from` on.
fn set(l: &Line, g: &mut Got, from: usize, name: &str, v: Val) -> Result<()> {
    if g.edits.sets.iter().any(|s| s.0 == name) {
        return err(l.args[from].span, l.twice(name));
    }
    let one = MatRef { sets: vec![(name.into(), v)], ..MatRef::default() };
    g.edits.sets.extend(one.sets.iter().cloned());
    g.said.push(l.remark(from, one));
    Ok(())
}

/// A surface gives back no more than comes: whoever says 255 counts otherwise.
fn in_steps(colour: &Val, at: Span) -> Result<()> {
    const FULL: f32 = 20.0;
    let counted = matches!(colour, Val::Color(parts) if parts.iter().any(|p| matches!(p, S::K(v) if *v > FULL)));
    if counted { err(at, "rgb takes from 0 to 1 of each colour, not up to 255") } else { Ok(()) }
}

/// Expressions side by side, as if they had been written `(a, b)`.
fn both(all: &Expr, one: &Expr) -> Expr {
    let each = |e: &Expr| if let Expr::Tuple(v) = e { v.clone() } else { vec![e.clone()] };
    Expr::Tuple([each(all), each(one)].concat())
}

/// Set a parameter to a value of the kind it takes.
fn give(g: &mut Got, (name, kind): &(String, Want), v: Val, o: Origin) -> Result<()> {
    let v = match (kind, v.parts()[..].try_into()) {
        (Want::Color, Ok(c)) => Val::Color(c),
        _ => v,
    };
    if !kind.suits(&v) {
        return err(o.at, format!("{name} takes {}", kind.refuses(&v)));
    }
    g.put(name, v, o);
    Ok(())
}

/// Is a number in it written with a unit other than this one?
pub(crate) fn is_odd(e: &Expr, unit: Unit) -> bool {
    match e {
        Expr::Num(_, u) => *u != Unit::None && *u != unit,
        Expr::Tuple(v) => v.iter().any(|e| is_odd(e, unit)),
        Expr::Range(a, b) => is_odd(a, unit) || is_odd(b, unit),
        _ => false,
    }
}

/// Walks the arguments of the statements that have a vocabulary of their own
/// (camera, light, look).
pub(crate) struct Cursor<'c> {
    args: &'c [Arg],
    i: usize,
}

impl<'c> Cursor<'c> {
    pub fn new(args: &'c [Arg]) -> Cursor<'c> {
        Cursor { args, i: 0 }
    }
    pub fn next(&mut self) -> Option<&'c Arg> {
        self.i += 1;
        self.args.get(self.i - 1)
    }
    pub fn peek(&self) -> Option<&'c Expr> {
        self.args.get(self.i).map(|a| &a.e)
    }
    /// The next argument if it is a word for which `f` has an answer.
    pub fn word<T>(&mut self, f: impl Fn(&str) -> Option<T>) -> Option<T> {
        let Some(Expr::Name(w)) = self.peek() else { return None };
        let found = f(w)?;
        self.i += 1;
        Some(found)
    }
    /// The next argument's value, for the setting `what`.
    pub fn value(&mut self, b: &mut Builder, what: &str, at: Span) -> Result<Val> {
        let Some(a) = self.next() else { return err(at, format!("{what} needs a value")) };
        b.env.value(&a.e, a.span)
    }
    /// The next argument as numbers.
    pub fn numbers(&mut self, b: &mut Builder, what: &str, at: Span) -> Result<Vec<f32>> {
        self.value(b, what, at)?.nums().map_or(err(at, format!("{what} needs a number")), Ok)
    }

    pub fn number(&mut self, b: &mut Builder, what: &str, at: Span) -> Result<f32> {
        match self.numbers(b, what, at)?[..] {
            [n] => Ok(n),
            _ => err(at, format!("{what} takes one number")),
        }
    }
}

/// Is one word the short form of the other?
fn same_measure(a: &str, b: &str) -> bool {
    const SHORT: &[(&str, &str)] = &[("r", "radius"), ("h", "height"), ("w", "width"), ("d", "depth"), ("l", "length"), ("n", "count"), ("round", "bevel")];
    SHORT.iter().any(|p| *p == (a, b) || *p == (b, a))
}

/// Does the expression read the variable `v`?
pub fn mentions(e: &Expr, v: &str) -> bool {
    matches!(e, Expr::Name(n) if n == v) || e.parts().into_iter().any(|e| mentions(e, v))
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::Aabb;
    use em_scene::Item;

    fn faults(src: &str) -> Vec<String> {
        let faults = Film::compile(src).map_or_else(|e| e, |f| f.proofread());
        faults.into_iter().map(|e| e.msg).collect()
    }

    fn built(src: &str) -> Vec<Item> {
        assert_eq!(faults(src), [""; 0], "{src}");
        Film::compile(src).unwrap().stage(0, Cache::default()).unwrap().scene(0).unwrap().items
    }

    /// The box around everything that is made of `mat`.
    fn extent(all: &[Item], mat: &str) -> Aabb {
        let corners = all.iter().flat_map(|i| {
            let m = &i.shape.mesh;
            let of = move |t: &usize| i.materials[(m.slot_of(*t) as usize).min(i.materials.len() - 1)].name == mat;
            (0..m.tri.len()).filter(of).flat_map(move |t| m.tri[t].map(|k| i.xf[0].point(m.p[k as usize])))
        });
        corners.fold(Aabb::EMPTY, |b, p| b.union(&Aabb::new(p, p)))
    }

    #[test]
    fn a_variable_called_like_a_switch_sets_it() {
        let faces = |serif: u8| {
            let def = format!("def sign heavy=1\n  serif = {serif}\n  bold = heavy\n  text \"HO\" 9 serif bold");
            built(&format!("{def}\nsign heavy 0\nvoid"))[0].shape.mesh.p.len()
        };
        let plain = |how: &str| built(&format!("text \"HO\" 9 {how}\nvoid"))[0].shape.mesh.p.len();
        assert_eq!([faces(0), faces(1)], [plain(""), plain("serif")]);
        assert_ne!(faces(0), faces(1));
    }

    #[test]
    fn three_numbers_behind_at_are_a_place() {
        let at = |src: &str| built(&format!("void\n{src}\nshot 2s from 0 20 -60 on it"))[0].xf[0].o;
        assert_eq!(at("it = ball 2 at 5 0 -5cm"), at("it = ball 2 at 5,0,-5"));
        assert_eq!(at("it = ball 2 at 5 -3 1 blue turn 3"), at("it = ball 2 at 5,-3,1 blue turn 3"));
        // Four are none, and what comes behind a whole one is a size.
        assert!(faults("void\nball at 1 2 3 4\nshot 2s").len() == 1);
        assert_eq!(at("it = ball at 5,1 2"), at("it = ball 2 at 5,1"));
    }

    #[test]
    fn a_things_own_parameters_come_first() {
        // All of these mean something else to a thing that has none of the name.
        let def = "def chest cover=leather size=3 left=1 row=2 worn=0 : oak\n  box size cover\n  box left,row,1+worn at 0,size,0";
        let all = built(&format!("{def}\nchest cover gold size 5 left 2 row 4 worn 3\nvoid"));
        let (lid, body) = (extent(&all, "gold"), extent(&all, "oak"));
        assert!((lid.size().y - 5.0).abs() < 1e-3 && (body.size().y - 4.0).abs() < 1e-3 && (body.size().z - 4.0).abs() < 1e-3, "{lid:?} {body:?}");
        // Elsewhere on the line these words are what they always are.
        assert!((extent(&built(&format!("{def}\nball 1\nchest right ball\nvoid")), "leather").lo.x - 1.0) > 0.0);
        for (words, part) in [("cover #8a2a18", "leather"), ("cover red", "leather"), ("cover dusty", "leather"), ("cover steel", "steel")] {
            assert!(!extent(&built(&format!("{def}\nchest {words}\nvoid")), part).is_empty(), "{words}");
        }
        assert!(faults(&format!("{def}\nchest cover 5"))[0].contains("cover takes a material, a colour or a treatment, not 5"));
        // Without its number the word is the treatment it is elsewhere.
        assert_eq!(faults(&format!("{def}\nchest worn at 4,0\nrock 9 wet at 30,0")), [""; 0]);
    }

    #[test]
    fn texts_and_numbers_and_colours_find_their_own_parameters() {
        let def = "def tag h=2 ink=#111111 say=\"A\" : oak\n  box h,1,1\n  if say==\"B\"\n    ball 1 gold\n  if say==\"A\"\n    ball 1 paper\n  ball .5 copper color ink";
        let say = |words: &str| {
            let all = built(&format!("{def}\ntag {words}\nvoid"));
            (extent(&all, "gold").is_empty(), extent(&all, "paper").is_empty(), extent(&all, "oak").size().x.round())
        };
        assert_eq!(say(""), (true, false, 2.0));
        for words in ["say \"B\" 4", "\"B\" 4", "4 \"B\"", "#f00 \"B\" h 4", "ink red say \"B\" h 4"] {
            assert_eq!(say(words), (false, true, 4.0), "{words}");
        }
        for (words, answer) in [
            ("say B", "say takes text in quotes: say \"B\""),
            ("say 3", "say takes text in quotes, not a number"),
            ("h \"B\"", "h takes a number"),
            ("h red", "h takes a number, not a colour"),
            ("ink 3", "ink takes a colour"),
            ("4 5", "tag has no use for 5"),
            ("\"A\" \"B\"", "its values are say"),
        ] {
            let told = faults(&format!("{def}\ntag {words}"));
            assert!(told.len() == 1 && told[0].contains(answer), "{words}: {told:?}");
        }
    }

    #[test]
    fn a_vessel_is_as_full_as_is_said() {
        let level = |with: &str| extent(&built(&format!("lvl = .4\ntumbler with {with}\nvoid")), "tea").hi.y;
        let half = level("tea 50%");
        for with in ["tea .5", "tea 50", "tea lvl+.1", "tea 1-.5", "tea min(.5,lvl+9)"] {
            assert!((level(with) - half).abs() < 1e-3, "{with}");
        }
        assert!(level("tea lvl") < half && level("tea .3..0.4") < half && level("tea") > half);
        let deep = level("tea 6cm") - level("tea 4cm");
        assert!((deep - 2.0).abs() < 0.05, "{deep}");
        // What follows need not be a level.
        assert!((level("tea turn 30") - level("tea")).abs() < 1e-3);
        for (with, answer) in [("tea 150%", "up to 100%"), ("tea 3deg", "with tea 70%"), ("tea -1", "with tea 70%"), ("tea 90cm", "cm deep inside"), ("oakk", "takes a liquid"), ("", "takes a liquid")] {
            let told = faults(&format!("tumbler with {with}"));
            assert!(told.len() == 1 && told[0].contains(answer), "{with}: {told:?}");
        }
    }

    #[test]
    fn a_unit_that_does_not_fit_is_a_slip() {
        for (words, answer) in [
            ("turn 30cm", "turn takes degrees, not 30cm"),
            ("tall 20%", "tall takes a length, not 20%"),
            ("at 3deg,4", "at takes a length"),
            ("scale 2cm", "scale takes a number"),
            ("tilt 1,2,3", "tilt takes degrees"),
            ("wide 1,2", "wide takes a single number"),
        ] {
            let told = faults(&format!("mug {words}"));
            assert!(told.len() == 1 && told[0].contains(answer), "{words}: {told:?}");
        }
        assert!(faults("mug turn 30deg tall 12cm scale 90% at 3cm,-20mm").is_empty());
    }

    #[test]
    fn a_bare_number_with_a_unit_that_does_not_fit_is_told() {
        for (line, answer) in [
            ("ball 3s", "is a length, not 3s"),
            ("box 3s,2,2", "box takes lengths, not 3s,2,2"),
            ("cyl 3 20deg", "is a length, not 20deg"),
            ("candle h 3s", "h is a length, not 3s"),
            ("sun 7s", "a time of day: sun 30, sun 17:30, not 7s"),
            ("sun f1.4", "not f1.4"),
            ("sun up 20cm", "up takes degrees, not 20cm"),
            ("haze 40s", "how far one can see: haze 80m, not 40s"),
            ("wind 3cm left", "wind 3, not 3cm"),
            ("wind 200m/s", "wind is 200: it is in m/s, and a storm has 25"),
            ("light 85mm left", "light takes stops (-1) or a temperature (3200K), not"),
        ] {
            let told = faults(line);
            assert!(told.len() == 1 && told[0].contains(answer), "{line}: {told:?}");
        }
        for fine in ["ball 30mm", "box 3cm,2,20mm", "sun 30deg left", "sun 17:30", "sun up 20 around -30deg", "haze 2km", "wind 3 left", "wind 3m/s left", "wind left 3 m/s", "wind 20km/h", "light 3200K left", "light -1 left"] {
            assert!(faults(fine).is_empty(), "{fine}: {:?}", faults(fine));
        }
    }

    #[test]
    fn a_second_place_adds_to_the_first_or_is_refused() {
        let at = |line: &str| extent(&built(&format!("t = box 60,20,40 oak\nbox 4 steel on t at 9,0\nball 1 gold {line}\nvoid")), "gold");
        let [one, other] = ["on t left box", "left box on t"].map(at);
        assert!((one.lo - other.lo).len() < 1e-3 && one.lo.y > 19.9 && one.hi.x < 7.0, "{one:?} {other:?}");
        let told = faults("box 4\nmug\nball 1 left box behind mug");
        assert!(told.len() == 1 && told[0].contains("one place: left box, or behind mug"), "{told:?}");
    }

    #[test]
    fn nothing_is_given_two_values_in_silence() {
        for (words, answer) in [
            ("red blue", "two values for color"),
            ("h 4 h 5", "two values for h"),
            ("5 h 6", "two values for h"),
            ("tall 5 tall 6", "two values for tall"),
            ("at 1,2 at 3,4", "two values for at"),
            ("rough .2 rough .4", "two values for rough"),
            ("color 3", "color takes a colour, such as red or #a97, not a number"),
            ("rough red", "rough takes a number, not a colour"),
            ("on", "on what?"),
            ("with tea with milk", "two values for with"),
        ] {
            let told = faults(&format!("table\n  mug {words}"));
            assert!(told.len() == 1 && told[0].contains(answer), "{words}: {told:?}");
        }
        assert!(faults("mug rough .4 color #a97 5 turn 20 turn 10").is_empty());
    }

    #[test]
    fn a_title_reaches_the_back_of_a_book() {
        let letters = |say: &str| extent(&built(&format!("book cover red {say}\nvoid")), "gold").size().max_comp();
        let named = letters("say \"ANNALS\"");
        assert!(named > 2.0 && named == letters("\"ANNALS\""), "{named}");
        assert!(named > 1.3 * letters("say \"AN\""));
    }

    #[test]
    fn a_kind_is_a_material_only_to_what_has_one() {
        let def = "def yard oak=off gold=off : steel\n  box 9,1,9\n  if oak\n    ball 1 copper\ndef post oak=off\n  if oak\n    box 1 linen\n";
        let all = built(&format!("{def}yard oak\npost oak at 30,0\nvoid"));
        let mut names: Vec<&str> = all.iter().flat_map(|i| i.materials.iter().map(|m| m.name.as_str())).collect();
        names.sort();
        assert_eq!(names, ["copper", "linen", "oak"]);
    }
}
