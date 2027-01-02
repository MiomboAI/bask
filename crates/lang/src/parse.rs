//! Lines to syntax tree. Recursive descent with one rule that is unusual: in
//! argument position an expression ends at the first space outside
//! parentheses, so `at -3,h*2 turn 30` needs no punctuation.

use crate::ast::*;
use crate::error::{err, Error, Result};
use crate::lexer::{lex, Line, Tok, Token};
use crate::limits;
use std::rc::Rc;

pub fn parse(src: &str, file: u16) -> std::result::Result<Vec<Stmt>, Vec<Error>> {
    parse_from(src, file, 1)
}

/// The same for a part of a file that begins at line `first` of it.
pub(crate) fn parse_from(src: &str, file: u16, first: u32) -> std::result::Result<Vec<Stmt>, Vec<Error>> {
    let lines = lex(src, file, first).map_err(|e| vec![e])?;
    let mut p = Blocks { lines: &lines, at: 0, deep: 0, errors: vec![] };
    let out = p.block(0);
    if p.errors.is_empty() {
        Ok(out)
    } else {
        Err(p.errors)
    }
}

struct Blocks<'a> {
    lines: &'a [Line],
    at: usize,
    /// Blocks around the one at hand.
    deep: usize,
    errors: Vec<Error>,
}

impl<'a> Blocks<'a> {
    /// The block that begins with `first`.
    fn inner(&mut self, first: &'a Line) -> Vec<Stmt> {
        if self.deep == limits::BLOCKS {
            self.errors.push(Error::new(first.toks[0].span, format!("blocks stand inside each other {} deep at most", limits::BLOCKS)));
            self.at = self.lines.len();
            return vec![];
        }
        self.deep += 1;
        let block = self.block(first.indent);
        self.deep -= 1;
        block
    }

    /// Statements at `indent` or deeper, until a shallower line.
    fn block(&mut self, indent: usize) -> Vec<Stmt> {
        let mut out: Vec<Stmt> = vec![];
        // How many `else if` the last statement has, while more may follow.
        let mut chain: Option<usize> = None;
        while let Some(line) = self.lines.get(self.at) {
            if line.indent < indent {
                break;
            }
            let own = line.indent;
            self.at += 1;
            let body = match self.lines.get(self.at) {
                Some(n) if n.indent > own => self.inner(n),
                _ => vec![],
            };
            let is_else = line.toks[0].tok == Tok::Name("else".into());
            // `else` closes a chain of ifs, `else if` goes on with it.
            let made = match line.toks.get(1) {
                Some(_) if is_else => statement(&line.toks[1..], body).map(|s| vec![s]),
                None if is_else => Ok(body),
                _ => statement(&line.toks, body).map(|s| vec![s]),
            };
            let made = made.unwrap_or_else(|e| {
                self.errors.push(e);
                vec![]
            });
            let forks = !(is_else && line.toks.len() == 1) && matches!(made.first().map(|s| &s.kind), Some(StmtKind::If(..)));
            if !is_else {
                chain = forks.then_some(0);
                out.extend(made);
                continue;
            }
            match chain {
                Some(limits::BRACKETS) => {
                    self.errors.push(Error::new(line.toks[0].span, format!("an if goes on with {} else at most", limits::BRACKETS)));
                    self.at = self.lines.len();
                }
                Some(n) => *last_else(out.last_mut().expect("holds the chain"), n) = made,
                None => self.errors.push(Error::new(line.toks[0].span, "else without if")),
            }
            chain = chain.filter(|_| forks).map(|n| n + 1);
        }
        out
    }
}

/// Words followed by a position or a direction.
const POINTS: &[&str] = &["at", "from", "to", "scale", "tilt", "shift"];

/// The arguments written in `s`, all placed at `span`.
pub fn words(s: &str, span: Span) -> Vec<Arg> {
    let lines = lex(s, span.file, span.line).expect("own phrases are valid");
    let Some(line) = lines.first() else { return vec![] };
    let args = Cur::new(&line.toks).args().expect("own phrases are valid");
    args.into_iter().map(|a| Arg { span, ..a }).collect()
}

/// Cursor over one line.
struct Cur<'a> {
    t: &'a [Token],
    i: usize,
    /// Brackets, calls and signs around it.
    deep: usize,
    /// Levels in the expression that was read last.
    high: usize,
}

/// The branch at the end of an `if` followed by `n` times `else if`.
fn last_else(s: &mut Stmt, n: usize) -> &mut Vec<Stmt> {
    let StmtKind::If(_, _, no) = &mut s.kind else { unreachable!("only an if has branches") };
    if n == 0 { no } else { last_else(&mut no[0], n - 1) }
}

fn statement(t: &[Token], body: Vec<Stmt>) -> Result<Stmt> {
    let span = t[0].span;
    let mut c = Cur::new(t);
    let Tok::Name(head) = &t[0].tok else {
        return err(span, match (&t[0].tok, t.get(1).map(|n| &n.tok)) {
            (Tok::Num(n, Unit::FStop), Some(Tok::Op("="))) => format!("f{n} is how far a lens is open, so no name for a thing: call it a{n}"),
            (Tok::Num(..), Some(Tok::Name(what))) => {
                let one = what.strip_suffix('s').filter(|one| !["s", "e"].iter().any(|end| one.ends_with(end))).unwrap_or(what);
                format!("a line starts with a word; several of a thing are, say: row 3 {one}")
            }
            _ => "a line starts with a word".into(),
        });
    };
    c.i = 1;
    let kind = match head.as_str() {
        "def" | "set" | "fixture" | "mat" | "mod" if t.len() > 1 => {
            let name = c.name("a name")?;
            let mut params = vec![];
            while let Some(Tok::Name(n)) = c.peek() {
                let n = n.clone();
                c.i += 1;
                let default = if c.eat("=") { Some(c.expr(false)?) } else { None };
                params.push(Param { name: n, default });
            }
            let base = if c.eat(":") { c.args()? } else { vec![] };
            c.end()?;
            let role = match head.as_str() {
                "set" => Role::Place,
                "fixture" => Role::Fixture,
                _ => Role::Object,
            };
            let d = Rc::new(Def { name, params, base, body, role, span });
            match head.as_str() {
                "mat" => StmtKind::Mat(d),
                "mod" => StmtKind::Mod(d),
                _ => StmtKind::Def(d),
            }
        }
        "for" => {
            let var = c.name("a loop variable")?;
            if let Some(Tok::Name(n)) = c.peek() {
                if n == "in" {
                    c.i += 1;
                }
            }
            let e = c.expr(true)?;
            c.end()?;
            StmtKind::For(var, e, body)
        }
        "if" => {
            let e = c.expr(true)?;
            c.end()?;
            StmtKind::If(e, body, vec![])
        }
        "must" => {
            if !body.is_empty() {
                return err(span, "must stands on a line of its own");
            }
            let args = c.rule_args()?;
            c.end()?;
            StmtKind::Cmd(Cmd { head: head.clone(), args, body, bind: None })
        }
        _ if matches!(t.get(1), Some(Token { tok: Tok::Op("="), .. })) => {
            c.i = 2;
            if c.i >= t.len() {
                return err(span, format!("{head} = what?"));
            }
            // `x = a + b` is a value, `cup = mug blue` places an object.
            let whole = c.expr(true).and_then(|e| c.end().map(|_| e));
            let far = c.i;
            match (whole, &t[2].tok) {
                (Ok(e), _) if body.is_empty() => StmtKind::Let(head.clone(), e),
                (whole, Tok::Name(h)) => {
                    c.i = 3;
                    let args = c.args().and_then(|a| c.end().map(|_| a));
                    match (args, whole) {
                        (Ok(args), _) => StmtKind::Cmd(Cmd { head: h.clone(), args, body, bind: Some(head.clone()) }),
                        // It is meant as that in which more of it makes sense.
                        (Err(_), Err(e)) if far > c.i => return Err(e),
                        (Err(e), _) => return Err(e),
                    }
                }
                (Err(e), _) => return Err(e),
                (Ok(_), _) => return err(span, "a value cannot have a block"),
            }
        }
        _ => {
            let args = c.args()?;
            c.end()?;
            StmtKind::Cmd(Cmd { head: head.clone(), args, body, bind: None })
        }
    };
    Ok(Stmt { kind, span })
}

fn binary(op: &str) -> Option<BinOp> {
    Some(match op {
        "|" | "||" => BinOp::Or,
        "&" | "&&" => BinOp::And,
        "<" => BinOp::Lt,
        ">" => BinOp::Gt,
        "<=" => BinOp::Le,
        ">=" => BinOp::Ge,
        "==" => BinOp::Eq,
        "!=" => BinOp::Ne,
        "+" => BinOp::Add,
        "-" => BinOp::Sub,
        "*" => BinOp::Mul,
        "/" => BinOp::Div,
        "%" => BinOp::Mod,
        "^" => BinOp::Pow,
        _ => return None,
    })
}

impl<'a> Cur<'a> {
    fn new(t: &'a [Token]) -> Cur<'a> {
        Cur { t, i: 0, deep: 0, high: 0 }
    }

    /// Read what stands in a bracket or behind a sign.
    fn inside(&mut self, read: impl FnOnce(&mut Self) -> Result<Expr>) -> Result<Expr> {
        if self.deep == limits::BRACKETS {
            return err(self.span(), format!("brackets stand inside each other {} deep at most", limits::BRACKETS));
        }
        self.deep += 1;
        let read = read(self);
        self.deep -= 1;
        read
    }

    /// An expression has been made of others, of which the highest has so
    /// many levels.
    fn on(&mut self, high: usize) -> Result<()> {
        self.high = high + 1;
        if self.high > limits::SIGNS {
            return err(self.span(), format!("an expression has {} signs in a row at most", limits::SIGNS));
        }
        Ok(())
    }

    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i).map(|t| &t.tok)
    }
    fn span(&self) -> Span {
        let last = &self.t[self.t.len() - 1];
        self.t.get(self.i).map_or(last.span, |t| t.span)
    }
    fn eat(&mut self, op: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Op(o)) if *o == op);
        self.i += hit as usize;
        hit
    }
    fn name(&mut self, what: &str) -> Result<String> {
        match self.peek() {
            Some(Tok::Name(n)) => {
                let n = n.clone();
                self.i += 1;
                Ok(n)
            }
            _ => err(self.span(), format!("expected {what}")),
        }
    }
    fn end(&self) -> Result<()> {
        match self.t.get(self.i) {
            None => Ok(()),
            Some(t) => err(t.span, format!("did not expect {} here", describe(&t.tok))),
        }
    }
    fn args(&mut self) -> Result<Vec<Arg>> {
        let mut out: Vec<Arg> = vec![];
        while self.i < self.t.len() && self.peek() != Some(&Tok::Op(":")) {
            // `close on mug, low`: a comma between arguments says nothing.
            if self.eat(",") {
                continue;
            }
            let span = self.span();
            let point = out.last().is_some_and(|a| matches!(&a.e, Expr::Name(n) if POINTS.contains(&n.as_str())));
            // `at 3 0 4`: three numbers behind such a word can be nothing else.
            if point && self.numbers() == 3 {
                let each = (0..3).map(|_| self.expr(false)).collect::<Result<_>>()?;
                out.push(Arg { e: Expr::Tuple(each), span });
                continue;
            }
            let mut e = self.expr(false)?;
            // `at 3, 4`: after a word that takes a point, a comma joins even
            // with a space behind it.
            if point {
                while self.i + 1 < self.t.len() && self.eat(",") {
                    let next = self.level(1, false)?;
                    e = match e {
                        Expr::Tuple(mut v) => {
                            v.push(next);
                            Expr::Tuple(v)
                        }
                        first => Expr::Tuple(vec![first, next]),
                    };
                }
            }
            // `size=3` and `size 3` are the same setting.
            if matches!(e, Expr::Name(_)) && self.i < self.t.len() {
                self.eat("=");
            }
            out.push(Arg { e, span });
        }
        Ok(out)
    }

    /// Arguments of a `must` rule, where comparison operators may stand between spaces.
    fn rule_args(&mut self) -> Result<Vec<Arg>> {
        let mut out = vec![];
        while self.i < self.t.len() {
            let span = self.span();
            if let Some(Tok::Op(op)) = self.peek() {
                if matches!(*op, "<" | ">" | "<=" | ">=" | "==" | "!=") {
                    out.push(Arg { e: Expr::Name((*op).into()), span });
                    self.i += 1;
                    continue;
                }
            }
            out.push(Arg { e: self.expr(false)?, span });
        }
        Ok(out)
    }

    /// How many plain numbers stand here in a row, with spaces between them.
    fn numbers(&self) -> usize {
        let mut i = self.i;
        let next = std::iter::from_fn(|| {
            i += (self.t.get(i)?.tok == Tok::Op("-")) as usize + 1;
            let is_number = matches!(self.t.get(i - 1)?.tok, Tok::Num(_, Unit::None | Unit::Length));
            (is_number && self.t.get(i).is_none_or(|t| t.spaced)).then_some(())
        });
        next.count()
    }

    /// One expression. With `loose`, spaces around operators are fine.
    fn expr(&mut self, loose: bool) -> Result<Expr> {
        let mut v = vec![self.range(loose)?];
        let mut high = self.high;
        while self.tight(loose) && self.peek() == Some(&Tok::Op(",")) {
            if !loose && self.t.get(self.i + 1).is_none_or(|t| t.spaced) {
                break;
            }
            self.i += 1;
            v.push(self.range(loose)?);
            high = high.max(self.high);
        }
        if v.len() == 1 {
            return Ok(v.remove(0));
        }
        self.on(high)?;
        Ok(Expr::Tuple(v))
    }

    /// `a` or `a..b`.
    fn range(&mut self, loose: bool) -> Result<Expr> {
        let a = self.level(1, loose)?;
        if self.tight(loose) && self.eat("..") {
            let high = self.high;
            let b = self.level(1, loose)?;
            self.on(high.max(self.high))?;
            return Ok(Expr::Range(a.into(), b.into()));
        }
        Ok(a)
    }

    /// May the token at the cursor continue the current expression?
    fn tight(&self, loose: bool) -> bool {
        loose || self.t.get(self.i).is_some_and(|t| !t.spaced)
    }

    fn level(&mut self, min: u8, loose: bool) -> Result<Expr> {
        let mut a = self.unary(loose)?;
        let mut high = self.high;
        while self.tight(loose) {
            let Some(Tok::Op(o)) = self.peek() else { break };
            let Some(op) = binary(o) else { break };
            if op.binds() < min {
                break;
            }
            self.i += 1;
            let b = self.level(op.binds() + 1, loose)?;
            self.on(high.max(self.high))?;
            high = self.high;
            a = Expr::Bin(op, a.into(), b.into());
        }
        self.high = high;
        Ok(a)
    }

    fn unary(&mut self, loose: bool) -> Result<Expr> {
        // A sign belongs to what it touches: `ev +1` says 1 and that it is more.
        if self.t.get(self.i + 1).is_some_and(|t| !t.spaced) && self.eat("+") {
            return self.inside(|c| c.unary(loose));
        }
        if self.eat("-") {
            // As on paper, `-x^2` is less than nothing.
            let e = self.inside(|c| c.level(BinOp::Pow.binds(), loose))?;
            self.on(self.high)?;
            return Ok(match e {
                Expr::Num(v, u) => Expr::Num(-v, u),
                e => Expr::Neg(e.into()),
            });
        }
        if self.eat("!") {
            let e = self.inside(|c| c.unary(loose))?;
            self.on(self.high)?;
            return Ok(Expr::Bin(BinOp::Eq, e.into(), Expr::Num(0.0, Unit::None).into()));
        }
        let mut e = self.atom()?;
        while matches!(self.t.get(self.i), Some(Token { tok: Tok::Op("."), spaced: false, .. })) {
            self.i += 1;
            self.on(self.high)?;
            e = Expr::Member(e.into(), self.name("x, y or z")?);
        }
        Ok(e)
    }

    fn atom(&mut self) -> Result<Expr> {
        let span = self.span();
        let Some(t) = self.t.get(self.i) else {
            return err(span, "line ends too early");
        };
        self.i += 1;
        self.high = 1;
        Ok(match &t.tok {
            Tok::Num(v, u) => Expr::Num(*v, *u),
            Tok::Dims(d) => Expr::Tuple(d.iter().map(|&v| Expr::Num(v, Unit::Length)).collect()),
            Tok::Color(c) => Expr::Color(*c),
            Tok::Str(s) => Expr::Str(s.clone()),
            Tok::Name(n) => {
                if matches!(self.t.get(self.i), Some(Token { tok: Tok::Op("("), spaced: false, .. })) {
                    self.i += 1;
                    let (mut args, mut high) = (vec![], 0);
                    while !self.eat(")") {
                        args.push(self.inside(|c| c.range(true))?);
                        high = high.max(self.high);
                        if !self.eat(",") && self.peek() != Some(&Tok::Op(")")) {
                            return err(self.span(), format!("expected , or ) in {n}(...)"));
                        }
                    }
                    self.on(high)?;
                    Expr::Call(n.clone(), args)
                } else {
                    Expr::Name(n.clone())
                }
            }
            Tok::Op("(") => {
                let e = self.inside(|c| c.expr(true))?;
                if !self.eat(")") {
                    return err(self.span(), "missing )");
                }
                e
            }
            Tok::Op(o) if binary(o).is_some() => {
                return err(span, format!("'{o}' has a space beside it: write a{o}b or (a {o} b)"));
            }
            t => return err(span, format!("did not expect {} here", describe(t))),
        })
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Num(v, _) => format!("{v}"),
        Tok::Dims(_) => "a size".into(),
        Tok::Color(_) => "a colour".into(),
        Tok::Name(n) => format!("'{n}'"),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Op(o) => format!("'{o}'"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(s: &str) -> Cmd {
        match parse(s, 0).unwrap().remove(0).kind {
            StmtKind::Cmd(c) => c,
            k => panic!("{k:?}"),
        }
    }

    #[test]
    fn spaces_separate_arguments() {
        let c = cmd("mug blue at -3,h*2 turn 30 size .9..1.1");
        assert_eq!(c.args.len(), 7);
        assert!(matches!(&c.args[2].e, Expr::Tuple(v) if v.len() == 2));
        assert!(matches!(&c.args[6].e, Expr::Range(..)));
        let c = cmd("mug scale .9..1.1,1,.9..1.1");
        assert!(matches!(&c.args[1].e, Expr::Tuple(v) if v.len() == 3 && matches!(v[2], Expr::Range(..))));
    }

    #[test]
    fn commas_between_words_are_ignored_but_join_points() {
        let c = cmd("camera close on mug, low, push");
        assert_eq!(c.args.len(), 5);
        let c = cmd("mug at 3, h*2 turn 30");
        assert_eq!(c.args.len(), 4);
        assert!(matches!(&c.args[1].e, Expr::Tuple(v) if v.len() == 2));
    }

    #[test]
    fn a_power_comes_before_the_minus_in_front_of_it() {
        for (s, same) in [("-x^2", "-(x^2)"), ("-(x+1)^2*3", "-((x+1)^2)*3"), ("2^-x^2", "2^(-(x^2))"), ("-p.x^2", "-(p.x^2)"), ("(-x)^2", "(-x)^2"), ("(-2)^2", "(-2)^2"), ("2*-3", "2*-3")] {
            let [a, b] = [s, same].map(|s| format!("{:?}", cmd(&format!("ball {s}")).args[0].e));
            assert_eq!(a, b, "{s}");
            assert_eq!(format!("{:?}", cmd(&format!("ball {}", cmd(&format!("ball {s}")).args[0].e)).args[0].e), a, "{s} as it is quoted");
        }
    }

    #[test]
    fn blocks_follow_indentation() {
        let p = parse("table oak\n  mug blue\n  plate\n    egg\nlamp\n", 0).unwrap();
        assert_eq!(p.len(), 2);
        let StmtKind::Cmd(t) = &p[0].kind else { panic!() };
        assert_eq!(t.body.len(), 2);
    }

    #[test]
    fn values_and_bound_objects_differ() {
        assert!(matches!(parse("r = h * .4 + 1", 0).unwrap()[0].kind, StmtKind::Let(..)));
        assert_eq!(cmd("cup = mug blue on table").bind.as_deref(), Some("cup"));
    }

    #[test]
    fn else_if_chains() {
        let p = parse("if a\n  x\nelse if b\n  y\nelse\n  z\n  w\n", 0).unwrap();
        let StmtKind::If(_, yes, no) = &p[0].kind else { panic!() };
        let StmtKind::If(_, y, z) = &no[0].kind else { panic!() };
        assert_eq!([p.len(), yes.len(), no.len(), y.len(), z.len()], [1, 1, 1, 1, 2]);
        assert!(parse("if a\n  x\nelse\n  y\nelse\n  z\n", 0).is_err());
        assert!(parse("ball\nelse\n  z\n", 0).is_err());
    }

    #[test]
    fn a_sign_belongs_to_its_number() {
        for (line, wanted) in [("look ev +1", 1.0), ("look ev -1", -1.0), ("look ev +.5", 0.5), ("look ev=+2", 2.0)] {
            let c = cmd(line);
            assert!(matches!(c.args[..], [_, Arg { e: Expr::Num(v, _), .. }] if v == wanted), "{line}: {:?}", c.args);
        }
        assert!(matches!(&cmd("mug at +3,-4").args[1].e, Expr::Tuple(v) if matches!(v[..], [Expr::Num(x, _), Expr::Num(z, _)] if (x, z) == (3.0, -4.0))));
        assert!(matches!(cmd("mug turn 3+4").args[1].e, Expr::Bin(BinOp::Add, ..)));
        assert_eq!(cmd("mug turn 3 +4").args.len(), 3, "as with minus");
    }

    #[test]
    fn errors_name_the_place() {
        let e = parse("mug at 3 + 4", 0).unwrap_err();
        assert_eq!((e[0].span.line, e[0].span.col), (1, 10));
        assert!(e[0].msg.contains("space"));
    }
}
