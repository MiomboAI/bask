//! Sorting an object's arguments. Order is free: a word is recognised by what
//! it names, a bare value fills the next open parameter.

use crate::ast::{Arg, Expr, Span};
use crate::build::{Builder, Names};
use crate::error::{err, unknown, Result};
use crate::material::{is_property, MatRef};
use crate::place::{Place, RELATIONS};
use crate::value::Val;
use em_base::V3;
use std::collections::HashMap;

/// What a parameter accepts.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Want {
    Value,
    /// A value, or a kind of thing: `from 8`, `from bottle`.
    Thing,
    /// A value seldom given, which has to be named.
    Named,
    /// Turned on by naming it.
    Switch,
    Mat,
    /// An expression over `p`.
    Field,
}

/// Arguments of one statement, sorted.
#[derive(Default)]
pub struct Got {
    pub vals: HashMap<String, Val>,
    /// Kinds of things given to named parameters.
    pub things: HashMap<String, String>,
    pub points: Vec<Vec<f32>>,
    /// The points come from a formula and lie close together.
    pub traced: bool,
    pub fields: HashMap<String, (Expr, Span)>,
    /// Material for the whole object, if named, and edits to it.
    pub mat: Option<MatRef>,
    pub edits: MatRef,
    /// Materials given to named parameters.
    pub parts: HashMap<String, MatRef>,
    pub place: Place,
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
        let mut i = 0;
        while i < args.len() {
            let Arg { e, span } = &args[i];
            let at = *span;
            i += 1;
            let Expr::Name(w) = e else {
                self.positional(head, want, points, e, at, &mut g)?;
                continue;
            };
            let next = args.get(i);
            let mut value = |b: &mut Self, what: &str| -> Result<Val> {
                i += 1;
                match next {
                    Some(a) => b.env.value(&a.e, a.span),
                    None => err(at, format!("{what} needs a value")),
                }
            };
            // The author's own names come first: `cyl r 1` in an object with a
            // radius `r` is not `cyl` with `r` of 1.
            let mine = self.env.own(w).is_some();
            let same = want.iter().find(|p| p.0 == *w);
            if let Some((name, kind)) = same.or_else(|| want.iter().find(|p| !mine && same_measure(&p.0, w))) {
                // Variables called like the parameters are handed on, as in
                // `lantern lumens` or `gear teeth size`.
                let hands_on = next.is_none_or(|a| match &a.e {
                    Expr::Name(n) => self.env.get(n).is_none() || n != w && want.iter().any(|p| p.0 == *n),
                    _ => false,
                });
                if mine && hands_on && *kind == Want::Value {
                    g.vals.insert(name.clone(), self.env.value(e, at)?);
                    continue;
                }
                match kind {
                    Want::Switch => {
                        g.vals.insert(name.clone(), Val::k(1.0));
                        // `ground sand`: a kind that is also a material.
                        if self.lib.mats.contains_key(w) {
                            g.mat = self.as_material(e);
                        }
                    }
                    Want::Thing if next.is_some_and(|a| self.kind(&a.e).is_some()) => {
                        g.things.extend(next.and_then(|a| self.kind(&a.e)).map(|k| (name.clone(), k)));
                        i += 1;
                    }
                    Want::Value | Want::Named | Want::Thing => {
                        let v = value(self, w)?;
                        g.vals.insert(name.clone(), v);
                    }
                    Want::Field => {
                        let Some(a) = next else { return err(at, format!("{w} needs an expression")) };
                        g.fields.insert(name.clone(), (a.e.clone(), a.span));
                        i += 1;
                    }
                    Want::Mat => {
                        let Some(m) = next.and_then(|a| self.as_material(&a.e)) else {
                            return err(at, format!("{w} needs a material"));
                        };
                        g.parts.insert(name.clone(), m);
                        i += 1;
                    }
                }
                continue;
            }
            match w.as_str() {
                "at" => {
                    let v = value(self, "at")?;
                    match v.nums() {
                        Some(n) if (1..=3).contains(&n.len()) => g.place.at = Some(n),
                        _ => return err(at, "at takes x,z or x,y,z"),
                    }
                    continue;
                }
                "turn" | "scale" | "tilt" | "tall" | "height" | "wide" | "width" | "length" | "size" | "gap" => {
                    let v = value(self, w)?;
                    let Some(v) = v.v3().or(v.nums().filter(|n| n.len() == 2).map(|n| V3::new(n[0], 0.0, n[1]))) else {
                        return err(at, format!("{w} takes a number"));
                    };
                    match w.as_str() {
                        "turn" => *g.place.turn.get_or_insert(0.0) += v.x,
                        "scale" => g.place.scale = v,
                        // One number leans to the right, two are x and z.
                        "tilt" => g.place.tilt = if v.x == v.z && v.x == v.y { V3::new(0.0, 0.0, -v.x) } else { v },
                        "tall" | "height" => g.place.tall = Some(v.x),
                        "wide" | "width" | "length" => g.place.wide = Some(v.x),
                        "size" => g.place.size = Some(v.x),
                        _ => g.place.gap = Some(v),
                    }
                    continue;
                }
                "with" => {
                    let Some(m) = next.and_then(|a| self.as_material(&a.e)) else {
                        return err(at, "with takes a liquid, as in: glass with water 70%");
                    };
                    i += 1;
                    let mut level = 0.8;
                    if let Some(Expr::Num(v, _)) = args.get(i).map(|a| &a.e) {
                        level = if *v > 1.0 { *v * 0.01 } else { *v };
                        i += 1;
                    }
                    g.place.with = Some((m, level));
                    continue;
                }
                "loose" => {
                    g.place.free.get_or_insert_with(Default::default);
                    continue;
                }
                "push" | "spin" | "after" | "bounce" => {
                    let v = value(self, w)?;
                    let free = g.place.free.get_or_insert_with(Default::default);
                    match (w.as_str(), v.num(), v.v3()) {
                        ("after", Some(t), _) => free.after = t,
                        ("bounce", Some(b), _) => free.bounce = Some(b),
                        ("push", None, Some(v)) => free.push = v,
                        ("spin", None, Some(v)) => free.spin = v,
                        ("after" | "bounce", ..) => return err(at, format!("{w} takes a number")),
                        _ => return err(at, format!("{w} takes x,y,z")),
                    }
                    continue;
                }
                _ => {}
            }
            if RELATIONS.contains(&w.as_str()) {
                let target = match next.map(|a| &a.e) {
                    Some(Expr::Name(n)) if names.contains_key(n) => {
                        i += 1;
                        Some(n.clone())
                    }
                    Some(Expr::Name(n)) if self.is_object(n) => {
                        return err(args[i].span, format!("no {n} in this block: it sees what stands on the same thing, nothing outside of it"));
                    }
                    Some(Expr::Name(n)) if matches!(w.as_str(), "on" | "in" | "under" | "above" | "beside") => {
                        return err(args[i].span, self.no_such(n, "object", names.keys()));
                    }
                    _ => None,
                };
                g.place.relation = Some((w.clone(), target));
                continue;
            }
            if let Some(m) = self.as_material(e) {
                if g.mat.is_some() {
                    return err(at, format!("{head} already has a material; {w} is a second one"));
                }
                g.mat = Some(m);
                continue;
            }
            if self.lib.mods.contains_key(w) {
                let mut sets = vec![];
                if let Some(Expr::Num(v, _)) = next.map(|a| &a.e) {
                    sets.push((String::new(), Val::k(*v)));
                    i += 1;
                }
                g.edits.mods.push((w.clone(), sets));
                continue;
            }
            // A setting of the material wins over a variable of the same name,
            // so a definition can hand its parameters on: `melt melt`.
            let numeric = |e: &Expr| !matches!(e, Expr::Name(n) if self.env.get(n).is_none() && crate::eval::named_color(n).is_none());
            let followed = next.is_some_and(|a| numeric(&a.e));
            let main = g.mat.as_ref().or(self.skin.main.as_ref());
            if followed && main.is_some_and(|m| self.takes(&m.name, w)) {
                let v = value(self, w)?;
                g.edits.sets.push((w.clone(), v));
                continue;
            }
            if self.env.get(w).is_some() {
                self.positional(head, want, points, e, at, &mut g)?;
                continue;
            }
            if let Some(c) = crate::eval::named_color(w) {
                g.edits.sets.push(("color".into(), Val::color(c)));
                continue;
            }
            // A property of the material, or a setting only it knows about.
            if is_property(w) || followed {
                let v = value(self, w)?;
                g.edits.sets.push((w.clone(), v));
                continue;
            }
            let known = ["at", "turn", "tilt", "scale", "tall", "wide", "size", "with", "loose", "push", "bounce"].into_iter();
            let known = known.chain(RELATIONS.iter().copied()).chain(self.lib.mats.keys().map(|s| s.as_str()));
            let known = known.chain(self.lib.mods.keys().map(|s| s.as_str())).chain(crate::eval::COLORS.iter().map(|c| c.0));
            return err(at, unknown(head, w, want.iter().map(|p| p.0.as_str()), known));
        }
        Ok(g)
    }

    /// The kind of thing an expression names.
    fn kind(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Name(n) if self.env.get(n).is_none() && self.is_object(n) => Some(n.clone()),
            _ => None,
        }
    }

    /// A value without a name in front of it.
    fn positional(&mut self, head: &str, want: &[(String, Want)], points: bool, e: &Expr, at: Span, g: &mut Got) -> Result<()> {
        // Anything that reads `p` can only be a field.
        if let Some((name, _)) = want.iter().find(|p| p.1 == Want::Field && !g.fields.contains_key(&p.0)) {
            if mentions(e, "p") {
                g.fields.insert(name.clone(), (e.clone(), at));
                return Ok(());
            }
        }
        if points && self.is_curve(e) {
            g.points.extend(self.curve(e, at)?);
            g.traced = true;
            return Ok(());
        }
        let v = self.env.value(e, at)?;
        if let Val::Color(_) = v {
            g.edits.sets.push(("color".into(), v));
            return Ok(());
        }
        if points {
            if let Val::Vec(_) = &v {
                match v.nums() {
                    Some(n) => g.points.push(n),
                    None => return err(at, "points must be constants"),
                }
                return Ok(());
            }
        }
        match want.iter().find(|p| p.1 == Want::Value && !g.vals.contains_key(&p.0)) {
            Some((name, _)) => {
                g.vals.insert(name.clone(), v);
                Ok(())
            }
            None => match g.vals.get_mut("size") {
                // `box 3 2 1` is `box 3,2,1`.
                Some(size) if want[0].0 == "size" && size.parts().len() + v.parts().len() <= 3 => {
                    *size = Val::Vec([size.parts(), v.parts()].concat());
                    Ok(())
                }
                _ => err(at, format!("{head} does not take another value here")),
            },
        }
    }

    /// The material an expression names, seen from the current definition.
    pub(crate) fn as_material(&self, e: &Expr) -> Option<MatRef> {
        let Expr::Name(n) = e else { return None };
        if let Some(m) = self.skin.parts.get(n) {
            return Some(m.clone());
        }
        self.lib.mats.contains_key(n).then(|| MatRef { name: n.clone(), ..MatRef::default() })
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
}

/// Is one word the short form of the other?
fn same_measure(a: &str, b: &str) -> bool {
    const SHORT: &[(&str, &str)] = &[("r", "radius"), ("h", "height"), ("w", "width"), ("d", "depth"), ("l", "length"), ("n", "count"), ("round", "bevel")];
    SHORT.iter().any(|p| *p == (a, b) || *p == (b, a))
}

/// Does the expression read the variable `v`?
pub fn mentions(e: &Expr, v: &str) -> bool {
    match e {
        Expr::Name(n) => n == v,
        Expr::Num(..) | Expr::Color(_) | Expr::Str(_) => false,
        Expr::Neg(a) | Expr::Member(a, _) => mentions(a, v),
        Expr::Bin(_, a, b) | Expr::Range(a, b) => mentions(a, v) || mentions(b, v),
        Expr::Call(_, a) | Expr::Tuple(a) => a.iter().any(|a| mentions(a, v)),
    }
}
