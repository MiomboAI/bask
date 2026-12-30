//! What a film says in vain. A picture has one camera and is taken in one place:
//! of several lines about these the last one counts, and those of a shot more than
//! those of the film.

use crate::ast::{Span, Stmt, StmtKind};
use crate::error::Error;

/// The lines about camera and place that no shot goes by. Those in `common` hold
/// for all `shots` that have none of their own.
pub(crate) fn idle(common: &[Stmt], shots: &[&[Stmt]], is_place: impl Fn(&str) -> bool) -> Vec<Error> {
    let kinds: [(&str, &dyn Fn(&str) -> bool); 2] = [("camera", &|w| w == "camera"), ("place", &is_place)];
    let mut all = vec![];
    for (what, is) in kinds {
        let about = |of: &[Stmt]| -> Vec<Span> {
            of.iter().filter(|s| matches!(&s.kind, StmtKind::Cmd(c) if is(&c.head))).map(|s| s.span).collect()
        };
        let mut told = |at: &Span, why: String| all.push(Error { span: *at, msg: format!("this {what} is never seen: {why}") });
        for of in [common].iter().chain(shots) {
            if let [others @ .., last] = &about(of)[..] {
                others.iter().for_each(|at| told(at, format!("line {} has another one", last.line)));
            }
        }
        if let Some(last) = about(common).last().filter(|_| shots.iter().all(|s| !about(s).is_empty())) {
            told(last, "every shot has its own".into());
        }
    }
    all
}
