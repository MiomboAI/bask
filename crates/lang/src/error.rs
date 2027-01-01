//! Diagnostics. One line each, so fixing a mistake costs few tokens, and where it is known what
//! was meant a second one that only has to be put in place.

use crate::ast::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub span: Span,
    pub msg: String,
    /// The whole line put right, as it should stand in the film, where there is no doubt about it.
    pub mended: Option<String>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn new(span: Span, msg: impl Into<String>) -> Error {
        Error { span, msg: msg.into(), mended: None }
    }
}

pub fn err<T>(span: Span, msg: impl Into<String>) -> Result<T> {
    Err(Error::new(span, msg))
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let file = if self.span.file == 0 { "" } else { "std " };
        write!(f, "{file}{}:{} {}", self.span.line, self.span.col, self.msg)?;
        self.mended.iter().try_for_each(|line| write!(f, "\n  write: {}", line.trim()))
    }
}
