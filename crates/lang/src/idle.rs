//! What a film says in vain. A picture has one camera and is taken in one place:
//! of several lines about these the last one counts, and those of a shot more than
//! those of the film. And a line may say nothing at all.

use crate::ast::{Def, Role, Span, Stmt, StmtKind};
use crate::build::Library;
use crate::error::Error;
use crate::index;
use crate::lexicon::Kind;

/// What means nothing without a word behind it, and how it could go on. `sun`,
/// `haze` and `music` mean something.
const BARE: [(&str, &str); 2] = [("camera", "camera low 85mm on mug"), ("look", "look faded")];

/// The lines about camera and place that no shot goes by, and those that say
/// nothing. Those in `common` hold for all `shots` that have none of their own.
pub(crate) fn idle(common: &[Stmt], shots: &[&[Stmt]], is_place: impl Fn(&str) -> bool) -> Vec<Error> {
    let kinds: [(&str, &dyn Fn(&str) -> bool); 2] = [("camera", &|w| w == "camera"), ("place", &is_place)];
    let mut all = vec![];
    for (what, is) in kinds {
        let about = |of: &[Stmt]| -> Vec<Span> {
            of.iter().filter(|s| matches!(&s.kind, StmtKind::Cmd(c) if is(&c.head))).map(|s| s.span).collect()
        };
        let mut told = |at: &Span, why: String| all.push(Error::new(*at, format!("this {what} is never seen: {why}")));
        for of in [common].iter().chain(shots) {
            if let [others @ .., last] = &about(of)[..] {
                others.iter().for_each(|at| told(at, format!("line {} has another one", last.line)));
            }
        }
        if let Some(last) = about(common).last().filter(|_| shots.iter().all(|s| !about(s).is_empty())) {
            told(last, "every shot has its own".into());
        }
    }
    for s in common.iter().chain(shots.iter().copied().flatten()) {
        let StmtKind::Cmd(c) = &s.kind else { continue };
        if let Some((what, such)) = BARE.iter().find(|b| b.0 == c.head && c.args.is_empty() && c.body.is_empty()) {
            all.push(Error::new(s.span, format!("{what} by itself says nothing: {such}")));
        }
    }
    all
}
/// Definitions of the film with nothing in them. What is used in their place would be missing without
/// a word.
pub(crate) fn hollow(lib: &Library) -> Vec<Error> {
    let told = |d: &Def| {
        let role = match d.role {
            Role::Place => "set",
            Role::Fixture => "fixture",
            Role::Object => "def",
        };
        let there = d.role == Role::Place && index::find(Kind::Place, &d.name).is_some();
        let other = if there { format!("; the place that there is stands by itself: {}", d.name) } else { String::new() };
        Error::new(d.span, format!("{role} {} says nothing: what it is made of is indented below it{other}", d.name))
    };
    [&lib.defs, &lib.sets, &lib.fixtures].into_iter().flat_map(|s| s.own()).filter(|d| d.body.is_empty()).map(|d| told(d)).collect()
}
