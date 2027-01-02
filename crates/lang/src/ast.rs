//! Syntax tree.

use em_base::{color, V3};
use std::fmt::{Display, Formatter};

/// Where something was written: file index (0 = the user's file) and position.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub file: u16,
    pub line: u32,
    pub col: u32,
}

/// Dimension of a number. Values are stored in base units: cm, degrees,
/// seconds, kelvin, hours, grams, millilitres.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    None,
    Length,
    Angle,
    Time,
    Kelvin,
    Percent,
    FStop,
    Clock,
    Rate,
    Mass,
    Volume,
}

impl Unit {
    /// Can a length be told in it? Shares are of something else that is long.
    pub(crate) fn is_long(self) -> bool {
        matches!(self, Unit::None | Unit::Length | Unit::Percent)
    }

    /// How one writes `v` of it, given in base units.
    fn written(self, v: f32) -> String {
        // Units that are a fraction of the base one leave dust behind.
        let v = (v as f64 * 1e4).round() / 1e4;
        match self {
            Unit::None => format!("{v}"),
            Unit::Length => format!("{v}cm"),
            Unit::Angle => format!("{v}deg"),
            Unit::Time => format!("{v}s"),
            Unit::Kelvin => format!("{v}K"),
            Unit::Percent => format!("{}%", (v * 1e4).round() / 1e2),
            Unit::FStop => format!("f{v}"),
            Unit::Clock => format!("{}:{:02}", v as u32, (v.fract() * 60.0).round()),
            Unit::Rate => format!("{v}fps"),
            Unit::Mass => format!("{v}g"),
            Unit::Volume => format!("{v}ml"),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Lt,
    Gt,
    /// At most, at least.
    Le,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

#[derive(Clone, Debug)]
pub enum Expr {
    Num(f32, Unit),
    Color(V3),
    Name(String),
    /// `"quoted text"`
    Str(String),
    Neg(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// `a,b,c` or `3x4x5`
    Tuple(Vec<Expr>),
    /// `a..b`: a random value in the interval, fixed per object.
    Range(Box<Expr>, Box<Expr>),
    /// `v.x`
    Member(Box<Expr>, String),
}

impl Expr {
    /// How much a parameter is whose default this is, `off|240m`, if it is turned
    /// on and nobody says how much.
    pub fn usual(&self) -> Option<&Expr> {
        match self {
            Expr::Bin(BinOp::Or, a, b) if matches!(&**a, Expr::Name(n) if n == OFF) => Some(b),
            _ => None,
        }
    }

    /// The least and the most that a number or a range of numbers can be, where
    /// one sees it without working it out.
    pub fn span(&self) -> Option<(f32, f32)> {
        match self {
            Expr::Num(v, _) => Some((*v, *v)),
            Expr::Neg(a) => a.span().map(|(lo, hi)| (-hi, -lo)),
            Expr::Range(a, b) => {
                let ((a, b), (c, d)) = (a.span()?, b.span()?);
                Some((a.min(c), b.max(d)))
            }
            _ => None,
        }
    }

    /// The expressions it is made of.
    pub fn parts(&self) -> Vec<&Expr> {
        match self {
            Expr::Num(..) | Expr::Color(_) | Expr::Name(_) | Expr::Str(_) => vec![],
            Expr::Neg(a) | Expr::Member(a, _) => vec![a],
            Expr::Bin(_, a, b) | Expr::Range(a, b) => vec![a, b],
            Expr::Call(_, a) | Expr::Tuple(a) => a.iter().collect(),
        }
    }

    /// Does it begin with a minus?
    fn is_less(&self) -> bool {
        matches!(self, Expr::Neg(_)) || matches!(self, Expr::Num(v, _) if *v < 0.0)
    }

    /// As it is written beside something that binds so strongly.
    fn beside(&self, binds: u8) -> String {
        let own = match self {
            Expr::Bin(op, ..) => op.binds(),
            Expr::Range(..) | Expr::Tuple(_) => 0,
            _ => return self.to_string(),
        };
        if own < binds { format!("({self})") } else { self.to_string() }
    }
}

impl BinOp {
    /// How strongly it binds what stands beside it: from left to right among equals.
    pub(crate) fn binds(self) -> u8 {
        match self {
            BinOp::Or => 1,
            BinOp::And => 2,
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne => 3,
            BinOp::Add | BinOp::Sub => 4,
            BinOp::Mul | BinOp::Div | BinOp::Mod => 5,
            BinOp::Pow => 6,
        }
    }

    fn sign(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Pow => "^",
            BinOp::Lt => "<",
            BinOp::Gt => ">",
            BinOp::Le => "<=",
            BinOp::Ge => ">=",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::And => "&",
            BinOp::Or => "|",
        }
    }
}

/// As its author would have written it, to be quoted in what is said about it.
impl Display for Expr {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let list = |v: &[Expr]| v.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(",");
        match self {
            Expr::Num(v, unit) => write!(f, "{}", unit.written(*v)),
            Expr::Color(c) => {
                let [r, g, b] = [c.x, c.y, c.z].map(|c| (color::linear_to_srgb(c) * 255.0).round() as u8);
                if [r, g, b].iter().all(|c| c % 17 == 0) {
                    return write!(f, "#{:x}{:x}{:x}", r / 17, g / 17, b / 17);
                }
                write!(f, "#{r:02x}{g:02x}{b:02x}")
            }
            Expr::Name(n) => write!(f, "{n}"),
            Expr::Str(s) => write!(f, "\"{s}\""),
            Expr::Neg(a) => write!(f, "-{}", a.beside(u8::MAX)),
            Expr::Bin(BinOp::Pow, a, b) if a.is_less() => write!(f, "({a})^{}", b.beside(BinOp::Pow.binds() + 1)),
            Expr::Bin(op, a, b) => write!(f, "{}{}{}", a.beside(op.binds()), op.sign(), b.beside(op.binds() + 1)),
            Expr::Call(n, a) => write!(f, "{n}({})", list(a)),
            Expr::Tuple(a) => write!(f, "{}", list(a)),
            Expr::Range(a, b) => write!(f, "{a}..{b}"),
            Expr::Member(a, m) => write!(f, "{}.{m}", a.beside(u8::MAX)),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Arg {
    pub e: Expr,
    pub span: Span,
}

/// The default of a parameter that is turned on by its name.
pub const OFF: &str = "off";

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub default: Option<Expr>,
}

/// `head arg arg ...` with an optional indented block.
#[derive(Clone, Debug)]
pub struct Cmd {
    pub head: String,
    pub args: Vec<Arg>,
    pub body: Vec<Stmt>,
    /// `name = head ...`
    pub bind: Option<String>,
}

impl Cmd {
    /// Add `name value` to its arguments.
    pub fn set(&mut self, name: &str, value: f32, at: Span) {
        self.args.extend([Expr::Name(name.into()), Expr::Num(value, Unit::None)].map(|e| Arg { e, span: at }));
    }
}

/// What a definition other than `mat` and `mod` makes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// `def`
    Object,
    /// `set`: a place around the subject.
    Place,
    /// `fixture`: something for a `light` statement to set up.
    Fixture,
}

#[derive(Clone, Debug)]
pub struct Def {
    pub name: String,
    pub params: Vec<Param>,
    /// After the colon: the default material of a `def`, the parent of a `mat`.
    pub base: Vec<Arg>,
    pub body: Vec<Stmt>,
    pub role: Role,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Let(String, Expr),
    Cmd(Cmd),
    Def(std::rc::Rc<Def>),
    Mat(std::rc::Rc<Def>),
    /// A treatment that can be added to any material (`wet`, `worn`).
    Mod(std::rc::Rc<Def>),
    For(String, Expr, Vec<Stmt>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

impl Stmt {
    /// What it makes: the name given to that, or else its kind.
    pub fn word(&self) -> &str {
        match &self.kind {
            StmtKind::Cmd(c) => c.bind.as_ref().unwrap_or(&c.head),
            StmtKind::Let(name, _) | StmtKind::For(name, ..) => name,
            StmtKind::Def(d) | StmtKind::Mat(d) | StmtKind::Mod(d) => &d.name,
            StmtKind::If(..) => "if",
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::parse::words;

    #[test]
    fn what_was_written_can_be_quoted() {
        for w in ["12.5cm", "30deg", "f2.8", "70%", "17:30", "#8a2a18", "#b22", "\"A B\"", "-h*2,3", "2..5", "sin(t,1)", "a.b", "3200K"] {
            assert_eq!(words(w, Default::default())[0].e.to_string(), w);
        }
        assert_eq!(words("85mm", Default::default())[0].e.to_string(), "8.5cm");
    }
}
