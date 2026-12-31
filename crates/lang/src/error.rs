//! Diagnostics. One line each, so fixing a mistake costs few tokens.

use crate::ast::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub span: Span,
    pub msg: String,
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn err<T>(span: Span, msg: impl Into<String>) -> Result<T> {
    Err(Error { span, msg: msg.into() })
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = if self.span.file == 0 { "" } else { "std " };
        write!(f, "{file}{}:{} {}", self.span.line, self.span.col, self.msg)
    }
}
