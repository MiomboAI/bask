//! Syntax tree.

use em_base::V3;

/// Where something was written: file index (0 = the user's file) and position.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub file: u16,
    pub line: u32,
    pub col: u32,
}

/// Dimension of a number. Values are stored in base units: cm, degrees,
/// seconds, kelvin, hours.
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

#[derive(Clone, Debug)]
pub struct Arg {
    pub e: Expr,
    pub span: Span,
}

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
