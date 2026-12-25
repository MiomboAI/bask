//! Expressions: names, arithmetic and the function library.

use crate::ast::{BinOp, Expr, Span, Unit};
use crate::error::{err, nearest, Result};
use crate::value::{Val, S};
use em_base::{color, hash, V3};
use em_field::{Bin, Graph, Input, Tex, Un};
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

/// Expression evaluator with lexical scopes.
#[derive(Default)]
pub struct Env {
    pub scopes: Vec<HashMap<String, Var>>,
    pub clock: Clock,
    /// Present while compiling a field; expressions then build graph nodes.
    pub graph: Option<Graph>,
    /// Set whenever something evaluated depended on the clock.
    pub timed: bool,
    /// Identity of the object being built; drives all randomness.
    pub seed: u64,
    /// Random draws made so far for this object.
    pub draws: u32,
}

pub const FUNCTIONS: &[&str] = &[
    "abs", "floor", "fract", "sqrt", "exp", "ln", "sin", "cos", "tan", "asin", "acos", "atan", "min", "max", "clamp",
    "mix", "step", "smooth", "pow", "len", "dot", "cross", "norm", "noise", "fbm", "ridge", "cells", "crack", "cellid",
    "ease", "osc", "key", "wobble", "rnd", "rgb", "hsv", "gray", "kelvin", "sum", "if", "smin", "boxed",
];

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
        self.scopes.last_mut().expect("a scope").insert(name.into(), Var { val, timed });
    }
    pub fn get(&self, name: &str) -> Option<&Var> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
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
            Expr::Str(s) => Val::Word(s.clone()),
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
                        x => v.push(x),
                    }
                }
                self.call(f, v, at)?
            }
        })
    }

    /// Evaluate to something numeric; a leftover word is an error.
    pub fn value(&mut self, e: &Expr, at: Span) -> Result<Val> {
        match self.eval(e, at)? {
            Val::Word(w) => self.unknown(&w, at),
            v => Ok(v),
        }
    }

    pub fn unknown<T>(&self, w: &str, at: Span) -> Result<T> {
        let names = self.scopes.iter().flat_map(|s| s.keys().map(|k| k.as_str()));
        let known = names.chain(FUNCTIONS.iter().copied()).chain(["t", "p", "n", "uv", "pi"]);
        err(at, match nearest(w, known) {
            Some(n) => format!("unknown name '{w}' (did you mean {n}?)"),
            None => format!("unknown name '{w}'"),
        })
    }

    fn lookup(&mut self, n: &str) -> Option<Val> {
        if let Some(v) = self.get(n) {
            let v = v.clone();
            self.timed |= v.timed;
            return Some(v.val);
        }
        let vec = |g: &mut Graph, i: [Input; 3]| Val::Vec(i.iter().map(|&i| S::N(g.input(i))).collect());
        if let Some(g) = &mut self.graph {
            use Input::*;
            match n {
                "p" => return Some(vec(g, [X, Y, Z])),
                "n" => return Some(vec(g, [Nx, Ny, Nz])),
                "wp" => return Some(vec(g, [Wx, Wy, Wz])),
                "uv" => return Some(Val::Vec(vec![S::N(g.input(U)), S::N(g.input(V))])),
                "id" => return Some(Val::Num(S::N(g.input(Id)), Unit::None)),
                "facing" => return Some(Val::Num(S::N(g.input(Facing)), Unit::None)),
                "t" => return Some(Val::Num(S::N(g.input(Time)), Unit::Time)),
                _ => {}
            }
        }
        match n {
            "t" => {
                self.timed = true;
                Some(Val::Num(S::K(self.clock.t), Unit::Time))
            }
            "dur" => Some(Val::Num(S::K(self.clock.dur), Unit::Time)),
            "pi" => Some(Val::k(std::f32::consts::PI)),
            _ => named_color(n).map(Val::color),
        }
    }

    // Scalar operations, folding constants when nothing is symbolic.

    fn node(&mut self, s: S) -> em_field::N {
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
        let mut g = Graph::new();
        if let S::K(v) = a {
            let k = g.k(v);
            let r = g.un(op, k);
            return S::K(g.constant(r).unwrap());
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
        let d = self.bin(Bin::Sub, a, b);
        let d = self.un(Un::Abs, d);
        let h = self.bin(Bin::Sub, k, d);
        let h = self.bin(Bin::Max, h, S::K(0.0));
        let hh = self.mul(h, h);
        let k4 = self.mul(k, S::K(4.0));
        let q = self.bin(Bin::Div, hh, k4);
        let m = self.bin(Bin::Min, a, b);
        self.bin(Bin::Sub, m, q)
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
        })
    }

    /// Component-wise operation; scalars spread over vectors and colours.
    fn zip(&mut self, a: Val, b: Val, at: Span, f: impl Fn(&mut Env, S, S) -> S) -> Result<Val> {
        for v in [&a, &b] {
            if let Val::Word(w) = v {
                return self.unknown(w, at);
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
        let f = move |e: &mut Env, x: S, y: S| match op {
            BinOp::Add => e.add(x, y),
            BinOp::Sub => e.bin(Bin::Sub, x, y),
            BinOp::Mul | BinOp::And => e.mul(x, y),
            BinOp::Div => e.bin(Bin::Div, x, y),
            BinOp::Pow => e.bin(Bin::Pow, x, y),
            BinOp::Lt => e.bin(Bin::Less, x, y),
            BinOp::Gt => e.bin(Bin::Less, y, x),
            BinOp::Or => e.bin(Bin::Max, x, y),
            BinOp::Mod => {
                let q = e.bin(Bin::Div, x, y);
                let q = e.un(Un::Floor, q);
                let q = e.mul(q, y);
                e.bin(Bin::Sub, x, q)
            }
            BinOp::Eq => {
                let d = e.bin(Bin::Sub, x, y);
                let d = e.un(Un::Abs, d);
                e.bin(Bin::Less, d, S::K(1e-6))
            }
        };
        self.zip(a, b, at, f)
    }

    fn smooth(&mut self, a: S, b: S, x: S) -> S {
        let (w, d) = (self.bin(Bin::Sub, b, a), self.bin(Bin::Sub, x, a));
        let k = self.bin(Bin::Div, d, w);
        let k = self.bin(Bin::Max, k, S::K(0.0));
        let k = self.bin(Bin::Min, k, S::K(1.0));
        let two = self.mul(k, S::K(-2.0));
        let r = self.add(two, S::K(3.0));
        let kk = self.mul(k, k);
        self.mul(kk, r)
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
            "abs" => Some(Un::Abs),
            "floor" => Some(Un::Floor),
            "sqrt" => Some(Un::Sqrt),
            "exp" => Some(Un::Exp),
            "ln" => Some(Un::Ln),
            "asin" => Some(Un::Asin),
            "acos" => Some(Un::Acos),
            "sin" => Some(Un::Sin),
            "cos" => Some(Un::Cos),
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
        let out = |s: S| Ok(Val::Num(s, Unit::None));
        match f {
            "fract" => {
                need(1, 1)?;
                self.map(a[0].clone(), at, |e, s| {
                    let fl = e.un(Un::Floor, s);
                    e.bin(Bin::Sub, s, fl)
                })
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
                out(self.bin(Bin::Less, e, x))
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
            "smin" => {
                need(3, 3)?;
                let (x, y, k) = (scalar(0)?, scalar(1)?, scalar(2)?);
                out(self.smin(x, y, k))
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
                let far = self.un(Un::Sqrt, out2);
                let near = self.bin(Bin::Min, inside, S::K(0.0));
                out(self.add(far, near))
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
            "noise" | "fbm" | "ridge" => {
                need(1, 3)?;
                let k = |i: usize, d: f32| a.get(i).map_or(Some(d), |v| v.num());
                let (Some(oct), Some(gain)) = (k(1, if f == "noise" { 1.0 } else { 5.0 }), k(2, 0.5)) else {
                    return err(at, format!("{f}() octaves and gain must be constants"));
                };
                let kind = Tex::Fbm { octaves: oct.clamp(1.0, 12.0) as u8, gain: (gain * 256.0).clamp(1.0, 255.0) as u8 };
                let v = self.texture(kind, 0, &a[0], at)?;
                if f == "ridge" {
                    let v = self.un(Un::Abs, v);
                    return out(self.bin(Bin::Sub, S::K(1.0), v));
                }
                out(v)
            }
            "cells" | "cellid" => {
                need(1, 1)?;
                out(self.texture(Tex::Cells, if f == "cells" { 0 } else { 2 }, &a[0], at)?)
            }
            "crack" => {
                need(1, 1)?;
                let (f1, f2) = (self.texture(Tex::Cells, 0, &a[0], at)?, self.texture(Tex::Cells, 1, &a[0], at)?);
                out(self.bin(Bin::Sub, f2, f1))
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
                let p = Val::Vec(vec![x, y, S::K(0.5)]);
                out(self.texture(Tex::Fbm { octaves: 2, gain: 128 }, 0, &p, at)?)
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
            _ => err(at, match nearest(f, FUNCTIONS.iter().copied()) {
                Some(n) => format!("unknown function {f}() (did you mean {n}?)"),
                None => format!("unknown function {f}()"),
            }),
        }
    }

    fn now(&mut self) -> S {
        if let Some(g) = &mut self.graph {
            return S::N(g.input(Input::Time));
        }
        self.timed = true;
        S::K(self.clock.t)
    }

    /// Output `i` of a noise at `p` (one to three components).
    fn texture(&mut self, kind: Tex, i: u8, p: &Val, at: Span) -> Result<S> {
        let mut c = p.parts();
        if c.is_empty() || c.len() > 3 {
            return err(at, "noise takes a position such as p*4");
        }
        c.resize(3, S::K(0.0));
        if c.iter().all(|s| s.known().is_some()) {
            // Outside a field: evaluate a throwaway one-point program.
            let mut g = Graph::new();
            let q = [0, 1, 2].map(|k| g.k(c[k].known().unwrap()));
            let t = g.tex(kind, q);
            let o = g.out(t, i);
            return Ok(S::K(g.compile(&[o]).eval_points(&[V3::ZERO], 0.0)[0]));
        }
        let q = [self.node(c[0]), self.node(c[1]), self.node(c[2])];
        let g = self.graph.as_mut().unwrap();
        let t = g.tex(kind, q);
        Ok(S::N(g.out(t, i)))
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
        assert_eq!(run("a = 4\nr = a % 3 + 2^3").num(), Some(9.0));
        assert_eq!(run("r = (3,4)\nr = len(r)").num(), Some(5.0));
    }

    #[test]
    fn motion_helpers_follow_the_clock() {
        assert_eq!(run("r = ease(0,2)").num(), Some(0.5));
        assert_eq!(run("r = key(0,0, 1,10, 3,20)").num(), Some(10.0));
    }
}
