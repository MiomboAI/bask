//! Expressions: names, arithmetic and the function library.

use crate::ast::{BinOp, Expr, Span, Unit};
use crate::error::{err, Result};
use crate::lexer::unit;
use crate::meant::{hint, no_such};
use crate::sizes::told;
use crate::value::{Val, S};
use em_base::{color, hash, V3};
use em_field::{Bin, Graph, Input, Pattern, Tex, Un};
use std::collections::HashMap;

/// Clock of the frame being built.
#[derive(Copy, Clone, Debug, Default)]
pub struct Clock {
    /// Seconds since the shot began, and the shot's length.
    pub t: f32,
    pub dur: f32,
}

#[derive(Clone, Debug)]
pub struct Var {
    pub val: Val,
    /// The value depends on the clock.
    pub timed: bool,
}

/// Axes 0 to 2 in the order longest, thinnest, the one between.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sides(pub [usize; 3]);

impl Default for Sides {
    fn default() -> Self {
        Sides([0, 1, 2])
    }
}

impl Sides {
    /// Order of a box's axes. Near ties go to a board lying along x.
    pub fn of(size: V3) -> Sides {
        let like = [1.06, 0.94, 1.0];
        let mut axes = [0, 1, 2];
        axes.sort_by(|&a, &b| (size[b] * like[b]).total_cmp(&(size[a] * like[a])));
        Sides([axes[0], axes[2], axes[1]])
    }
}

/// How many times its life size a pattern is painted.
#[derive(Copy, Clone, Debug)]
pub struct Coarse(pub f32);

impl Default for Coarse {
    fn default() -> Self {
        Coarse(1.0)
    }
}

/// Whose lines are being read. Values set in the film are seen by the
/// author's own definitions, never by the library's.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Voice {
    #[default]
    Film,
    Author,
    Library,
}

/// Values of the film that something was made from: name and content.
pub type Reads = Vec<(String, u64)>;

/// A result that holds as long as the values of the film it was made from.
pub struct Held<T> {
    pub made: T,
    pub reads: Reads,
}

/// Expression evaluator with lexical scopes.
#[derive(Default)]
pub struct Env {
    /// Values set in the film, outside any definition.
    film: HashMap<String, Var>,
    /// Those of them that a definition has read.
    reads: Reads,
    pub voice: Voice,
    /// Scopes of the definition or block being read.
    pub scopes: Vec<HashMap<String, Var>>,
    pub clock: Clock,
    /// Present while compiling a field; expressions then build graph nodes.
    pub graph: Option<Graph>,
    /// Whether it is for something made as it is now, a shape, and not for
    /// something that goes on, like a material.
    pub momentary: bool,
    /// Set whenever something evaluated depended on the clock.
    pub timed: bool,
    /// Identity of the object being built; drives all randomness.
    pub seed: u64,
    /// Random draws made so far for this object.
    pub draws: u32,
    /// Axes of the shape being painted: longest, thinnest, the one between.
    pub sides: Sides,
    /// Whether anything asked for them.
    pub asked_sides: bool,
    /// Lengths in the pattern being painted, against those on the shape.
    pub coarse: Coarse,
}

pub const FUNCTIONS: &[&str] = &[
    "abs", "floor", "fract", "sqrt", "exp", "ln", "sin", "cos", "tan", "asin", "acos", "atan", "angle", "min", "max", "clamp",
    "mix", "step", "smooth", "pow", "slow", "len", "dot", "cross", "norm", "noise", "fbm", "snoise", "sfbm", "ridge", "eroded", "cells", "crack", "cellid",
    "spots", "scratch", "hash", "osc", "key", "wobble", "rnd", "rgb", "hsv", "gray", "kelvin", "sum", "if", "pick", "smin",
    "rmin", "rmax", "boxed", "limb",
];

/// Those that mix a colour.
pub const MIXED: [&str; 4] = ["rgb", "hsv", "gray", "kelvin"];

/// Values that are there without anybody setting them.
const CLOCKS: [&str; 4] = ["t", "dur", "pi", "tau"];

/// Named colours an author can use without a hex code (sRGB).
pub const COLORS: &[(&str, u32)] = &[
    ("white", 0xecebe6), ("black", 0x141414), ("gray", 0x808080), ("grey", 0x808080), ("silver_gray", 0xb8b8b8),
    ("red", 0xa8201a), ("crimson", 0x8c1c2b), ("orange", 0xd9731a), ("amber", 0xd9942b), ("yellow", 0xe0b83a),
    ("mustard", 0xc29a2c), ("green", 0x3f7a3a), ("olive", 0x6b6b34), ("sage", 0x8f9d82), ("mint", 0xa9cdb8),
    ("teal", 0x2c6e70), ("cyan", 0x3fa7b5), ("blue", 0x2f558c), ("navy", 0x1d2c4a), ("indigo", 0x32346b),
    ("purple", 0x5c3a72), ("violet", 0x7a5a9c), ("pink", 0xd99aa5), ("brown", 0x5f4030), ("tan", 0xb8946a),
    ("beige", 0xd6c7ac), ("cream", 0xe9dfc8), ("ivory", 0xe8e2d2), ("terracotta", 0xb0603f), ("rust_red", 0x8a4326),
    ("charcoal", 0x2f3133), ("gold_yellow", 0xd4a537),
];

pub fn named_color(n: &str) -> Option<V3> {
    COLORS.iter().find(|c| c.0 == n).map(|c| color::hex(c.1))
}

impl Env {
    pub fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }
    pub fn pop(&mut self) {
        self.scopes.pop();
    }
    pub fn set(&mut self, name: &str, val: Val, timed: bool) {
        self.scopes.last_mut().unwrap_or(&mut self.film).insert(name.into(), Var { val, timed });
    }
    /// Forget all values set here but those of these names.
    pub fn keep(&mut self, wanted: impl Fn(&str) -> bool) {
        if let Some(s) = self.scopes.last_mut() {
            s.retain(|n, _| wanted(n));
        }
    }
    /// A value set by those whose lines are being read.
    pub fn own(&self, name: &str) -> Option<&Var> {
        let film = || self.film.get(name).filter(|_| self.voice == Voice::Film);
        self.scopes.iter().rev().find_map(|s| s.get(name)).or_else(film)
    }
    /// A value that can be seen from here.
    pub fn get(&self, name: &str) -> Option<&Var> {
        self.own(name).or_else(|| self.film.get(name).filter(|_| self.voice == Voice::Author))
    }

    /// Does the name stand for a value here?
    pub fn knows(&self, name: &str) -> bool {
        self.get(name).is_some() || CLOCKS.contains(&name)
    }

    /// Begin to note which values of the film are read; returns the notes so
    /// far, for `noted`.
    pub fn note(&mut self) -> Reads {
        std::mem::take(&mut self.reads)
    }
    /// What was read since `note`.
    pub fn noted(&mut self, before: Reads) -> Reads {
        let reads = std::mem::replace(&mut self.reads, before);
        reads.iter().for_each(|(n, k)| self.read(n, *k));
        reads
    }
    fn read(&mut self, name: &str, key: u64) {
        if !self.reads.iter().any(|r| r.0 == name) {
            self.reads.push((name.into(), key));
        }
    }
    /// An earlier result, if the film's values are still those it was made from.
    pub fn recall<T: Clone>(&mut self, h: Option<&Held<T>>) -> Option<T> {
        let h = h.filter(|h| h.reads.iter().all(|(n, k)| self.film.get(n).is_some_and(|v| v.val.key() == *k)))?;
        h.reads.iter().for_each(|(n, k)| self.read(n, *k));
        Some(h.made.clone())
    }

    /// Evaluate and report whether the result depends on the clock.
    pub fn tracked<T>(&mut self, f: impl FnOnce(&mut Env) -> Result<T>) -> Result<(T, bool)> {
        let before = std::mem::replace(&mut self.timed, false);
        let v = f(self);
        let timed = std::mem::replace(&mut self.timed, before);
        self.timed |= timed;
        Ok((v?, timed))
    }

    /// Next random number in [0, 1) for the current object.
    pub fn draw(&mut self) -> f32 {
        self.draws += 1;
        hash::unit(hash::combine(hash::combine(self.seed as u32, (self.seed >> 32) as u32), self.draws))
    }

    pub fn eval(&mut self, e: &Expr, at: Span) -> Result<Val> {
        Ok(match e {
            Expr::Num(v, u) => Val::Num(S::K(*v), *u),
            Expr::Color(c) => Val::color(*c),
            Expr::Str(s) => Val::Text(s.clone()),
            Expr::Name(n) => match self.lookup(n) {
                Some(v) => v,
                None => Val::Word(n.clone()),
            },
            Expr::Neg(a) => {
                let v = self.eval(a, at)?;
                self.map(v, at, |s, x| s.un(Un::Neg, x))?
            }
            Expr::Bin(op, a, b) => {
                let (a, b) = (self.eval(a, at)?, self.eval(b, at)?);
                self.binary(*op, a, b, at)?
            }
            Expr::Tuple(v) => {
                let mut out = vec![];
                for x in v {
                    let x = self.eval(x, at)?;
                    match x {
                        Val::Word(w) => return self.unknown(&w, at),
                        Val::Text(s) => return err(at, format!("\"{s}\" is text, which has no place among numbers")),
                        x => out.extend(x.parts()),
                    }
                }
                Val::Vec(out)
            }
            Expr::Range(a, b) => {
                let (a, b) = (self.eval(a, at)?, self.eval(b, at)?);
                let k = self.draw();
                self.mix(a, b, S::K(k), at)?
            }
            Expr::Member(a, m) => {
                let v = self.eval(a, at)?;
                if let Val::Word(w) = &v {
                    return self.unknown(w, at);
                }
                let i = match m.as_str() {
                    "x" | "r" | "u" => 0,
                    "y" | "g" | "v" => 1,
                    "z" | "b" => 2,
                    _ => return err(at, format!("no component .{m}")),
                };
                match v.parts().get(i) {
                    Some(&s) => Val::Num(s, Unit::None),
                    None => return err(at, format!("{} has no .{m}", v.what())),
                }
            }
            Expr::Call(f, args) => {
                let mut v = Vec::with_capacity(args.len());
                for a in args {
                    match self.eval(a, at)? {
                        Val::Word(w) => return self.unknown(&w, at),
                        Val::Text(s) if f != "pick" => return err(at, format!("{f}() takes numbers, not the text \"{s}\"")),
                        x => v.push(x),
                    }
                }
                self.call(f, v, at)?
            }
        })
    }

    /// Evaluate to something numeric; a leftover word is an error, and so is a
    /// number without end. Only a formula over points may have such places.
    pub fn value(&mut self, e: &Expr, at: Span) -> Result<Val> {
        match self.eval(e, at)? {
            Val::Word(w) => self.unknown(&w, at),
            v if self.graph.is_some() || v.is_finite() => Ok(v),
            v => self.endless(e, &v, at),
        }
    }

    /// Tell why `e`, which came to `v`, is no number.
    fn endless<T>(&mut self, e: &Expr, v: &Val, at: Span) -> Result<T> {
        // Of a list only the one that is none.
        let e = match (e, v.parts().iter().position(|s| s.known().is_some_and(|k| !k.is_finite()))) {
            (Expr::Tuple(all), Some(i)) if all.len() == v.parts().len() => &all[i],
            _ => e,
        };
        let (_, timed) = self.tracked(|env| env.eval(e, at))?;
        let when = if timed { format!(" at {} s", told(self.clock.t)) } else { String::new() };
        let why = match self.divisor(e, at) {
            Some(d) if d.parts().is_empty() && !matches!(d, Expr::Name(_)) => "nothing can be divided by 0".to_string(),
            Some(d) => format!("{d} is 0 there, and nothing can be divided by that; max({d},.01) is more"),
            None => "it is too large".to_string(),
        };
        err(at, format!("{e} is no number{when}: {why}"))
    }

    /// What something in the expression is divided by though it is nothing.
    fn divisor<'a>(&mut self, e: &'a Expr, at: Span) -> Option<&'a Expr> {
        match e {
            Expr::Bin(BinOp::Div | BinOp::Mod, _, d) if self.eval(d, at).is_ok_and(|v| v.nums().is_some_and(|v| v.contains(&0.0))) => Some(d),
            _ => e.parts().into_iter().find_map(|e| self.divisor(e, at)),
        }
    }

    pub fn unknown<T>(&self, w: &str, at: Span) -> Result<T> {
        if ["p", "n", "uv"].contains(&w) {
            return err(at, format!("'{w}' only has a value in materials, fields and after where"));
        }
        let film = Some(&self.film).filter(|_| self.voice != Voice::Library);
        let names = self.scopes.iter().chain(film).flat_map(|s| s.keys().map(|k| k.as_str()));
        let known = names.chain(FUNCTIONS.iter().copied()).chain(CLOCKS).chain(["p", "n", "uv"]);
        err(at, no_such("name", w, known))
    }

    fn lookup(&mut self, n: &str) -> Option<Val> {
        if let Some(v) = self.own(n).cloned() {
            self.timed |= v.timed;
            return Some(v.val);
        }
        let Coarse(coarse) = self.coarse;
        let vec = |g: &mut Graph, i: [Input; 3]| Val::Vec(i.iter().map(|&i| S::N(g.input(i))).collect());
        let times = |g: &mut Graph, i: Input, k: f32| {
            let (i, k) = (g.input(i), g.k(k));
            S::N(g.mul(i, k))
        };
        let place = |g: &mut Graph, i: &[Input]| Val::Vec(i.iter().map(|&i| times(g, i, 1.0 / coarse)).collect());
        if let Some(g) = &mut self.graph {
            use Input::*;
            match n {
                "p" => return Some(place(g, &[X, Y, Z])),
                "grain" => {
                    self.asked_sides = true;
                    return Some(place(g, &self.sides.0.map(|a| [X, Y, Z][a])));
                }
                "endgrain" => {
                    self.asked_sides = true;
                    let n = g.input([Nx, Ny, Nz][self.sides.0[0]]);
                    return Some(Val::Num(S::N(g.un(Un::Abs, n)), Unit::None));
                }
                "n" => return Some(vec(g, [Nx, Ny, Nz])),
                "wp" => return Some(vec(g, [Wx, Wy, Wz])),
                "uv" => return Some(place(g, &[U, V])),
                "u" => return Some(Val::Num(times(g, U, 1.0 / coarse), Unit::None)),
                "id" => return Some(Val::Num(S::N(g.input(Id)), Unit::None)),
                "facing" => return Some(Val::Num(S::N(g.input(Facing)), Unit::None)),
                "up" => return Some(Val::Num(S::N(g.input(Up)), Unit::None)),
                "curve" => return Some(Val::Num(times(g, Curve, coarse), Unit::None)),
                "t" if !self.momentary => return Some(Val::Num(S::N(g.input(Time)), Unit::Time)),
                _ => {}
            }
        }
        if let Some(v) = self.get(n).cloned() {
            self.timed |= v.timed;
            self.read(n, v.val.key());
            return Some(v.val);
        }
        match n {
            "t" => {
                self.timed = true;
                Some(Val::Num(S::K(self.clock.t), Unit::Time))
            }
            "dur" => Some(Val::Num(S::K(self.clock.dur), Unit::Time)),
            "pi" => Some(Val::k(std::f32::consts::PI)),
            "tau" => Some(Val::k(std::f32::consts::TAU)),
            _ => match unit(n) {
                // `n*mm`
                Some((k, Unit::Length)) => Some(Val::Num(S::K(k), Unit::Length)),
                _ => named_color(n).map(Val::color),
            },
        }
    }

    // Scalar operations, folding constants when nothing is symbolic.

    pub fn node(&mut self, s: S) -> em_field::N {
        match s {
            S::N(n) => n,
            S::K(v) => self.graph.as_mut().expect("symbolic value outside a field").k(v),
        }
    }
    fn lift(&self, n: em_field::N) -> S {
        match self.graph.as_ref().and_then(|g| g.constant(n)) {
            Some(v) => S::K(v),
            None => S::N(n),
        }
    }
    pub fn un(&mut self, op: Un, a: S) -> S {
        if let S::K(v) = a {
            let r = match op {
                Un::Neg => -v,
                Un::Abs => v.abs(),
                Un::Floor => v.floor(),
                Un::Sqrt => v.max(0.0).sqrt(),
                Un::Exp => v.exp(),
                Un::Slow => v,
                Un::Ln => v.max(f32::MIN_POSITIVE).ln(),
                Un::Sin => v.sin(),
                Un::Cos => v.cos(),
                Un::Asin => v.clamp(-1.0, 1.0).asin(),
                Un::Acos => v.clamp(-1.0, 1.0).acos(),
                Un::Ease => {
                    let k = v.clamp(0.0, 1.0);
                    k * k * (3.0 - 2.0 * k)
                }
                Un::EaseSlope => {
                    let k = v.clamp(0.0, 1.0);
                    6.0 * k * (1.0 - k)
                }
                Un::EaseBend => (6.0 - 12.0 * v) * (v > 0.0 && v < 1.0) as u8 as f32,
            };
            return S::K(if r == 0.0 { 0.0 } else { r });
        }
        let a = self.node(a);
        let r = self.graph.as_mut().unwrap().un(op, a);
        self.lift(r)
    }
    pub fn bin(&mut self, op: Bin, a: S, b: S) -> S {
        if let (S::K(x), S::K(y)) = (a, b) {
            return S::K(match op {
                Bin::Add => x + y,
                Bin::Sub => x - y,
                Bin::Mul => x * y,
                Bin::Div => x / y,
                Bin::Min => x.min(y),
                Bin::Max => x.max(y),
                Bin::Pow => x.max(0.0).powf(y),
                Bin::Atan2 => x.atan2(y),
                Bin::Less => (x < y) as u8 as f32,
            });
        }
        let (a, b) = (self.node(a), self.node(b));
        let r = self.graph.as_mut().unwrap().bin(op, a, b);
        self.lift(r)
    }
    /// `c > 0 ? a : b`
    fn select(&mut self, c: S, a: S, b: S) -> S {
        if let S::K(v) = c {
            return if v > 0.0 { a } else { b };
        }
        let (c, a, b) = (self.node(c), self.node(a), self.node(b));
        let r = self.graph.as_mut().unwrap().select(c, a, b);
        self.lift(r)
    }
    /// Polynomial smooth minimum with blend radius `k`.
    fn smin(&mut self, a: S, b: S, k: S) -> S {
        if let (S::K(a), S::K(b), S::K(k)) = (a, b, k) {
            let mut g = Graph::new();
            let [a, b, k] = [a, b, k].map(|v| g.k(v));
            let r = g.soft(a, b, k);
            return S::K(g.constant(r).unwrap());
        }
        let [a, b, k] = [a, b, k].map(|s| self.node(s));
        let r = self.graph.as_mut().unwrap().soft(a, b, k);
        self.lift(r)
    }
    /// The smaller or the larger of two with an arc of radius `r` for the edge between them.
    /// Or else the largest radius that there is room for.
    fn rounded(&mut self, a: S, b: S, r: S, smaller: bool) -> std::result::Result<S, f32> {
        if let (S::K(a), S::K(b)) = (a, b) {
            return Ok(S::K(if smaller { a.min(b) } else { a.max(b) }));
        }
        let [a, b, radius] = [a, b, r].map(|s| self.node(s));
        let g = self.graph.as_mut().unwrap();
        // Two together leave free what is in neither.
        let [a, b] = [a, b].map(|n| if smaller { g.un(Un::Neg, n) } else { n });
        let room = g.room(a, b);
        if matches!(r, S::K(r) if r > room * 1.0001) {
            return Err(room);
        }
        let n = g.round(a, b, radius);
        let n = if smaller { g.un(Un::Neg, n) } else { n };
        Ok(self.lift(n))
    }
    pub fn mul(&mut self, a: S, b: S) -> S {
        self.bin(Bin::Mul, a, b)
    }
    pub fn add(&mut self, a: S, b: S) -> S {
        self.bin(Bin::Add, a, b)
    }

    fn map(&mut self, v: Val, at: Span, f: impl Fn(&mut Env, S) -> S) -> Result<Val> {
        Ok(match v {
            Val::Num(s, u) => Val::Num(f(self, s), u),
            Val::Vec(v) => Val::Vec(v.into_iter().map(|s| f(self, s)).collect()),
            Val::Color(c) => Val::Color(c.map(|s| f(self, s))),
            Val::Word(w) => return self.unknown(&w, at),
            Val::Text(_) => return err(at, "text in quotes has no number"),
        })
    }

    /// Component-wise operation; scalars spread over vectors and colours.
    fn zip(&mut self, a: Val, b: Val, at: Span, f: impl Fn(&mut Env, S, S) -> S) -> Result<Val> {
        for v in [&a, &b] {
            match v {
                Val::Word(w) => return self.unknown(w, at),
                Val::Text(_) => return err(at, format!("cannot combine {} with {}: text is only compared, as in say==\"A\"", a.what(), b.what())),
                _ => {}
            }
        }
        if let (Val::Num(x, u), Val::Num(y, w)) = (&a, &b) {
            let r = f(self, *x, *y);
            return Ok(Val::Num(r, if *u == Unit::None || *u == Unit::Percent { *w } else { *u }));
        }
        let (x, y) = (a.parts(), b.parts());
        let n = x.len().max(y.len());
        let spread = |v: &[S], i: usize| if v.len() == 1 { v[0] } else { v[i] };
        if (x.len() != n && x.len() != 1) || (y.len() != n && y.len() != 1) {
            return err(at, format!("cannot combine {} with {}", a.what(), b.what()));
        }
        let r: Vec<S> = (0..n).map(|i| f(self, spread(&x, i), spread(&y, i))).collect();
        Ok(match (&a, &b) {
            (Val::Color(_), _) | (_, Val::Color(_)) => Val::Color([r[0], r[1], r[2]]),
            _ => Val::Vec(r),
        })
    }

    pub fn mix(&mut self, a: Val, b: Val, k: S, at: Span) -> Result<Val> {
        self.zip(a, b, at, |e, x, y| {
            let d = e.bin(Bin::Sub, y, x);
            let m = e.mul(d, k);
            e.add(x, m)
        })
    }

    fn binary(&mut self, op: BinOp, a: Val, b: Val, at: Span) -> Result<Val> {
        // `navy-blue` is one colour to whoever writes it, and black to a computer.
        let less = |x: &[S; 3], y: &[S; 3]| x.iter().zip(y).any(|(x, y)| matches!((x, y), (S::K(x), S::K(y)) if x < y));
        if matches!((op, &a, &b), (BinOp::Sub, Val::Color(x), Val::Color(y)) if less(x, y)) {
            return err(at, "one colour less another is less than nothing; one of them is enough, or a mixture: mix(navy,blue,.5)");
        }
        // The opposite of a comparison is one minus it.
        let (op, not) = match op {
            BinOp::Le => (BinOp::Gt, true),
            BinOp::Ge => (BinOp::Lt, true),
            BinOp::Ne => (BinOp::Eq, true),
            op => (op, false),
        };
        let plain = move |e: &mut Env, x: S, y: S| match op {
            BinOp::Add => e.add(x, y),
            BinOp::Sub => e.bin(Bin::Sub, x, y),
            BinOp::Mul | BinOp::And => e.mul(x, y),
            BinOp::Div => e.bin(Bin::Div, x, y),
            BinOp::Pow if y.known() == Some(2.0) => e.square(x),
            BinOp::Pow => e.bin(Bin::Pow, x, y),
            BinOp::Lt => {
                let d = e.bin(Bin::Sub, y, x);
                e.above(d)
            }
            BinOp::Gt => {
                let d = e.bin(Bin::Sub, x, y);
                e.above(d)
            }
            BinOp::Or => e.bin(Bin::Max, x, y),
            BinOp::Mod => {
                let q = e.bin(Bin::Div, x, y);
                let q = e.un(Un::Floor, q);
                let q = e.mul(q, y);
                e.bin(Bin::Sub, x, q)
            }
            _ => {
                let d = e.bin(Bin::Sub, x, y);
                let d = e.un(Un::Abs, d);
                e.bin(Bin::Less, d, S::K(1e-6))
            }
        };
        let f = move |e: &mut Env, x: S, y: S| {
            let v = plain(e, x, y);
            if not { e.bin(Bin::Sub, S::K(1.0), v) } else { v }
        };
        match (&a, &b) {
            (Val::Text(x), Val::Text(y)) if op == BinOp::Eq => Ok(Val::k(((x == y) != not) as u8 as f32)),
            _ => self.zip(a, b, at, f),
        }
    }

    fn dot(&mut self, a: &[S], b: &[S]) -> S {
        let mut sum = S::K(0.0);
        for (&x, &y) in a.iter().zip(b) {
            let m = self.mul(x, y);
            sum = self.add(sum, m);
        }
        sum
    }

    fn call(&mut self, f: &str, a: Vec<Val>, at: Span) -> Result<Val> {
        let need = |lo: usize, hi: usize| -> Result<()> {
            if a.len() < lo || a.len() > hi {
                let n = if lo == hi { format!("{lo}") } else { format!("{lo} to {hi}") };
                return err(at, format!("{f}() takes {n} arguments, not {}", a.len()));
            }
            Ok(())
        };
        let scalar = |i: usize| -> Result<S> {
            match a.get(i) {
                Some(Val::Num(s, _)) => Ok(*s),
                Some(v) => err(at, format!("{f}() argument {} should be a number, not {}", i + 1, v.what())),
                None => err(at, format!("{f}() needs argument {}", i + 1)),
            }
        };
        let un = match f {
            "sqrt" => Some(Un::Sqrt),
            "exp" => Some(Un::Exp),
            "ln" => Some(Un::Ln),
            "asin" => Some(Un::Asin),
            "acos" => Some(Un::Acos),
            "sin" => Some(Un::Sin),
            "cos" => Some(Un::Cos),
            "slow" => Some(Un::Slow),
            _ => None,
        };
        if let Some(op) = un {
            need(1, 1)?;
            // Angles written with a unit are degrees; bare numbers are radians.
            let deg = a[0].unit() == Unit::Angle && matches!(op, Un::Sin | Un::Cos);
            return self.map(a[0].clone(), at, |e, s| {
                let s = if deg { e.mul(s, S::K(std::f32::consts::PI / 180.0)) } else { s };
                e.un(op, s)
            });
        }
        if let Some(v) = self.pattern(f, &a, at) {
            return v;
        }
        let out = |s: S| Ok(Val::Num(s, Unit::None));
        match f {
            "abs" => {
                need(1, 1)?;
                self.map(a[0].clone(), at, |e, s| e.abs(s))
            }
            "fract" => {
                need(1, 1)?;
                self.map(a[0].clone(), at, |e, s| e.fract(s))
            }
            "floor" => {
                need(1, 1)?;
                self.map(a[0].clone(), at, |e, s| e.floor(s))
            }
            "tan" => {
                need(1, 1)?;
                let x = scalar(0)?;
                let (s, c) = (self.un(Un::Sin, x), self.un(Un::Cos, x));
                out(self.bin(Bin::Div, s, c))
            }
            "atan" => {
                need(1, 2)?;
                let b = if a.len() == 2 { scalar(1)? } else { S::K(1.0) };
                let x = scalar(0)?;
                out(self.bin(Bin::Atan2, x, b))
            }
            "angle" => {
                // Around the vertical axis, from the front to the right.
                need(1, 1)?;
                let [x, _, z] = a[0].parts()[..] else { return err(at, "angle() takes a point: angle(p)") };
                out(self.bin(Bin::Atan2, x, z))
            }
            "min" | "max" | "pow" => {
                need(2, 8)?;
                let op = match f {
                    "min" => Bin::Min,
                    "max" => Bin::Max,
                    _ => Bin::Pow,
                };
                let mut it = a.into_iter();
                let mut acc = it.next().unwrap();
                for v in it {
                    acc = self.zip(acc, v, at, |e, x, y| e.bin(op, x, y))?;
                }
                Ok(acc)
            }
            "clamp" => {
                need(1, 3)?;
                let lo = if a.len() > 1 { scalar(1)? } else { S::K(0.0) };
                let hi = if a.len() > 2 { scalar(2)? } else { S::K(1.0) };
                self.map(a[0].clone(), at, |e, s| {
                    let s = e.bin(Bin::Max, s, lo);
                    e.bin(Bin::Min, s, hi)
                })
            }
            "mix" => {
                need(3, 3)?;
                let k = scalar(2)?;
                self.mix(a[0].clone(), a[1].clone(), k, at)
            }
            "step" => {
                need(2, 2)?;
                let (e, x) = (scalar(0)?, scalar(1)?);
                let d = self.bin(Bin::Sub, x, e);
                out(self.above(d))
            }
            "smooth" => {
                need(3, 3)?;
                let (x, y, z) = (scalar(0)?, scalar(1)?, scalar(2)?);
                out(self.smooth(x, y, z))
            }
            "if" => {
                need(3, 3)?;
                let c = scalar(0)?;
                self.zip(a[1].clone(), a[2].clone(), at, |e, x, y| e.select(c, x, y))
            }
            "pick" => {
                // One of a list, counted from 0, and round again after the last.
                need(2, 64)?;
                match a[0].num() {
                    Some(k) => Ok(a[1 + k.max(0.0) as usize % (a.len() - 1)].clone()),
                    None => err(at, "pick() goes by a number that is known beforehand: pick(rnd(3),\"A\",\"B\",\"C\")"),
                }
            }
            "smin" => {
                need(3, 3)?;
                let (x, y, k) = (scalar(0)?, scalar(1)?, scalar(2)?);
                out(self.smin(x, y, k))
            }
            "rmin" | "rmax" => {
                need(3, 3)?;
                let (x, y, r) = (scalar(0)?, scalar(1)?, scalar(2)?);
                self.rounded(x, y, r, f == "rmin").map_or_else(|room| err(at, format!("no room for an arc of that radius: it takes up to {room} here")), out)
            }
            "boxed" => {
                // Signed distance to a box of the given size, centred on 0.
                need(2, 2)?;
                let (p, size) = (a[0].parts(), a[1].parts());
                if p.len() != 3 || (size.len() != 3 && size.len() != 1) {
                    return err(at, "boxed(p, size) takes a point and a size");
                }
                let (mut out2, mut inside) = (S::K(0.0), S::K(-1e9));
                for i in 0..3 {
                    let half = self.mul(size[i.min(size.len() - 1)], S::K(0.5));
                    let q = self.un(Un::Abs, p[i]);
                    let q = self.bin(Bin::Sub, q, half);
                    inside = self.bin(Bin::Max, inside, q);
                    let q = self.bin(Bin::Max, q, S::K(0.0));
                    let q = self.mul(q, q);
                    out2 = self.add(out2, q);
                }
                // Over its edges it is no more than three times as far as over the highest
                // face. How far it is never comes to nothing: so only the faces are a surface.
                let (far, over) = (self.un(Un::Sqrt, out2), self.mul(inside, S::K(3.0)));
                let far = self.bin(Bin::Max, far, S::K(1e-9));
                let over = self.bin(Bin::Max, inside, over);
                out(self.bin(Bin::Min, far, over))
            }
            "limb" => {
                // Signed distance to a round limb from `a` to `b` that thins
                // from one radius to the other.
                need(5, 5)?;
                let (p, from, to) = (a[0].parts(), a[1].parts(), a[2].parts());
                if p.len() != 3 || from.len() != 3 || to.len() != 3 {
                    return err(at, "limb(p, from, to, r1, r2) takes three points and two radii");
                }
                let (r1, r2) = (scalar(3)?, scalar(4)?);
                let minus = |e: &mut Self, x: &[S], y: &[S]| -> Vec<S> { (0..3).map(|i| e.bin(Bin::Sub, x[i], y[i])).collect() };
                let (q, axis) = (minus(self, &p, &from), minus(self, &to, &from));
                let (along, whole) = (self.dot(&q, &axis), self.dot(&axis, &axis));
                let k = self.bin(Bin::Div, along, whole);
                let k = self.bin(Bin::Min, k, S::K(1.0));
                let k = self.bin(Bin::Max, k, S::K(0.0));
                let foot: Vec<S> = axis.iter().map(|x| self.mul(*x, k)).collect();
                let off = minus(self, &q, &foot);
                let d2 = self.dot(&off, &off);
                let d = self.un(Un::Sqrt, d2);
                let widen = self.bin(Bin::Sub, r2, r1);
                let r = self.mul(widen, k);
                let r = self.add(r1, r);
                out(self.bin(Bin::Sub, d, r))
            }
            "sum" => {
                need(1, 1)?;
                let v = a[0].parts();
                let ones = vec![S::K(1.0); v.len()];
                out(self.dot(&v, &ones))
            }
            "len" => {
                // len(v), or the length of separate components: len(p.x,p.z).
                need(1, 4)?;
                let v: Vec<S> = a.iter().flat_map(|v| v.parts()).collect();
                let d = self.dot(&v, &v);
                out(self.un(Un::Sqrt, d))
            }
            "dot" => {
                need(2, 2)?;
                out(self.dot(&a[0].parts(), &a[1].parts()))
            }
            "norm" => {
                need(1, 1)?;
                let v = a[0].parts();
                let d = self.dot(&v, &v);
                let l = self.un(Un::Sqrt, d);
                let l = self.bin(Bin::Max, l, S::K(1e-9));
                self.map(a[0].clone(), at, |e, s| e.bin(Bin::Div, s, l))
            }
            "cross" => {
                need(2, 2)?;
                let (x, y) = (a[0].parts(), a[1].parts());
                if x.len() != 3 || y.len() != 3 {
                    return err(at, "cross() takes two 3-vectors");
                }
                let mut c = |i: usize, j: usize| {
                    let (l, r) = (self.mul(x[i], y[j]), self.mul(x[j], y[i]));
                    self.bin(Bin::Sub, l, r)
                };
                Ok(Val::Vec(vec![c(1, 2), c(2, 0), c(0, 1)]))
            }
            // Motion helpers.
            "ease" => {
                need(2, 3)?;
                let x = if a.len() == 3 { scalar(2)? } else { self.now() };
                let (from, to) = (scalar(0)?, scalar(1)?);
                out(self.smooth(from, to, x))
            }
            "osc" => {
                need(1, 2)?;
                let t = self.now();
                let w = scalar(0)?;
                let ph = if a.len() > 1 { scalar(1)? } else { S::K(0.0) };
                let x = self.mul(t, w);
                let x = self.add(x, ph);
                let x = self.mul(x, S::K(std::f32::consts::TAU));
                out(self.un(Un::Sin, x))
            }
            "wobble" => {
                need(1, 2)?;
                let t = self.now();
                let w = scalar(0)?;
                let x = self.mul(t, w);
                let y = if a.len() > 1 { scalar(1)? } else { S::K((self.seed % 97) as f32) };
                out(self.texture(Tex::Layers { pattern: Pattern::Fbm, octaves: 2, gain: 128 }, 0, vec![x, y, S::K(0.5)]))
            }
            "key" => {
                // key(t0,v0, t1,v1, ...): smooth interpolation through keys.
                if a.len() < 4 || a.len() % 2 == 1 {
                    return err(at, "key() takes time,value pairs: key(0,0, 2,5, 4,3)");
                }
                let t = self.now();
                let mut v = a[1].clone();
                for w in a.chunks(2).collect::<Vec<_>>().windows(2) {
                    let (Val::Num(t0, _), Val::Num(t1, _)) = (&w[0][0], &w[1][0]) else {
                        return err(at, "key() times must be numbers");
                    };
                    let k = self.smooth(*t0, *t1, t);
                    v = self.mix(v, w[1][1].clone(), k, at)?;
                }
                Ok(v)
            }
            "rnd" => {
                need(0, 2)?;
                let k = S::K(self.draw());
                match a.len() {
                    0 => out(k),
                    1 => self.mix(Val::k(0.0), a[0].clone(), k, at),
                    _ => self.mix(a[0].clone(), a[1].clone(), k, at),
                }
            }
            "rgb" => {
                need(3, 3)?;
                Ok(Val::Color([scalar(0)?, scalar(1)?, scalar(2)?]))
            }
            "gray" => {
                need(1, 1)?;
                Ok(Val::Color([scalar(0)?; 3]))
            }
            "hsv" => {
                need(3, 3)?;
                let (h, s, v) = (scalar(0)?, scalar(1)?, scalar(2)?);
                let mut c = |shift: f32| {
                    // Smooth hue wheel: v * (1 - s + s * clamp(|((h + shift) mod 1) * 6 - 3| - 1))
                    let x = self.add(h, S::K(shift));
                    let fl = self.un(Un::Floor, x);
                    let x = self.bin(Bin::Sub, x, fl);
                    let x = self.mul(x, S::K(6.0));
                    let x = self.add(x, S::K(-3.0));
                    let x = self.un(Un::Abs, x);
                    let x = self.add(x, S::K(-1.0));
                    let x = self.bin(Bin::Max, x, S::K(0.0));
                    let x = self.bin(Bin::Min, x, S::K(1.0));
                    let x = self.add(x, S::K(-1.0));
                    let x = self.mul(x, s);
                    let x = self.add(x, S::K(1.0));
                    self.mul(x, v)
                };
                Ok(Val::Color([c(0.0), c(2.0 / 3.0), c(1.0 / 3.0)]))
            }
            "kelvin" => {
                need(1, 1)?;
                match a[0].num() {
                    Some(k) => Ok(Val::color(color::blackbody(k))),
                    None => err(at, "kelvin() takes a constant"),
                }
            }
            _ => err(at, format!("unknown function {f}(){}", hint(f, FUNCTIONS.iter().copied()))),
        }
    }

    fn now(&mut self) -> S {
        if let Some(g) = self.graph.as_mut().filter(|_| !self.momentary) {
            return S::N(g.input(Input::Time));
        }
        self.timed = true;
        S::K(self.clock.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::StmtKind;
    use crate::parse::parse;

    fn run(src: &str) -> Val {
        let mut e = Env { clock: Clock { t: 1.0, dur: 4.0 }, ..Env::default() };
        e.push();
        for s in parse(src, 0).unwrap() {
            let StmtKind::Let(n, x) = s.kind else { panic!() };
            let v = e.value(&x, s.span).unwrap();
            e.set(&n, v, false);
        }
        e.get("r").unwrap().val.clone()
    }

    #[test]
    fn arithmetic_spreads_over_vectors_and_keeps_units() {
        assert_eq!(run("r = 2 + 3 * 4").num(), Some(14.0));
        assert_eq!(run("r = (1,2,3) * 2").nums().unwrap(), [2.0, 4.0, 6.0]);
        assert_eq!(run("r = 2m / 4").unit(), Unit::Length);
        assert_eq!((run("r = 3*inch").num(), run("r = 3*inch").unit()), (Some(7.62), Unit::Length));
        assert_eq!(run("a = 4\nr = a % 3 + 2^3").num(), Some(9.0));
        assert_eq!(run("r = (3,4)\nr = len(r)").num(), Some(5.0));
    }

    #[test]
    fn comparisons_in_the_usual_spellings() {
        for (src, want) in [
            ("3>=3", 1.0),
            ("3 >= 4", 0.0),
            ("2<=3", 1.0),
            ("2!=2", 0.0),
            ("!(2>1)", 0.0),
            ("1<2 && 2<3", 1.0),
            ("1>2 || 2<3", 1.0),
        ] {
            assert_eq!(run(&format!("r = {src}")).num(), Some(want), "{src}");
        }
    }

    #[test]
    fn texts_are_compared_and_nothing_else() {
        for (src, want) in [("\"A\"==\"A\"", 1.0), ("\"A\"==\"B\"", 0.0), ("\"A\"!=\"\"", 1.0), ("!(\"\"!=\"\")", 1.0)] {
            assert_eq!(run(&format!("r = {src}")).num(), Some(want), "{src}");
        }
        let mut e = Env::default();
        for src in ["\"A\"+1", "\"A\"==1", "\"A\"<\"B\"", "(1,\"A\")", "len(\"A\")", "-\"A\""] {
            let StmtKind::Let(_, x) = parse(&format!("r = {src}"), 0).unwrap().remove(0).kind else { panic!() };
            assert!(e.value(&x, Span::default()).is_err(), "{src}");
        }
    }

    #[test]
    fn a_list_of_anything_can_be_picked_from() {
        assert_eq!(run("r = pick(1.9,\"A\",\"B\",\"C\")"), Val::Text("B".into()));
        assert_eq!(run("r = pick(4,3,5,7)").num(), Some(5.0));
        assert_eq!(run("r = pick(0,red,2)"), Val::color(named_color("red").unwrap()));
    }

    /// As everybody expects: `noise` and `fbm` fill 0 to 1 around a half.
    #[test]
    fn noises_run_from_zero_to_one_and_signed_ones_about_zero() {
        for (f, least) in [("noise", 0.1), ("fbm", 0.1), ("snoise", 0.2), ("sfbm", 0.2)] {
            let at = |i: usize| run(&format!("r = {f}(({},{},{}))", i as f32 * 1.37, i as f32 * 0.71, i as f32 * 2.93)).num().unwrap();
            let v: Vec<f32> = (0..2000).map(at).collect();
            let mean = v.iter().sum::<f32>() / v.len() as f32;
            let spread = (v.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
            let half = if f.starts_with('s') { 0.0 } else { 0.5 };
            assert!((mean - half).abs() < 0.03 && spread > least, "{f}: {mean} +- {spread}");
            let outside = v.iter().filter(|v| (**v - half).abs() > if half > 0.0 { 0.5 } else { 1.0 }).count();
            assert!(outside < 10, "{f}: {outside} beyond its range, spread {spread}");
        }
    }

    #[test]
    fn motion_helpers_follow_the_clock() {
        assert_eq!(run("r = ease(0,2)").num(), Some(0.5));
        assert_eq!(run("r = key(0,0, 1,10, 3,20)").num(), Some(10.0));
    }

    #[test]
    fn scalar_unary_ops_match_graph_folding() {
        let ops = [
            Un::Neg, Un::Abs, Un::Floor, Un::Sqrt, Un::Exp, Un::Slow, Un::Ln,
            Un::Sin, Un::Cos, Un::Asin, Un::Acos, Un::Ease, Un::EaseSlope, Un::EaseBend,
        ];
        let mut env = Env::default();
        for op in ops {
            for &x in &[-1.5f32, -0.25, 0.0, 0.35, 1.0, 2.4] {
                let mut g = Graph::new();
                let k = g.k(x);
                let r = g.un(op, k);
                let want = g.constant(r).unwrap();
                let got = env.un(op, S::K(x)).known().unwrap();
                assert_eq!(got.to_bits(), want.to_bits(), "{op:?}({x}): {got} vs {want}");
            }
        }
    }
}
