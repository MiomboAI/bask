//! What keeps physics busy in a shot. Most of it is worked out once everything
//! is in place. But things stand on heaps and on cloths, so these come to rest
//! while the shot is laid out, and whether they are too many has to be known
//! before that.

use super::{Order, Task};
use crate::ast::Span;
use crate::build::Builder;
use crate::error::{err, Result};
use crate::limits;
use std::mem::{replace, take};

/// How many things fall, on their way or into a heap, and how many flow, smoke
/// or are cloth.
#[derive(Copy, Clone, Default)]
pub(crate) struct Busy {
    fall: usize,
    stir: usize,
    /// Nothing is laid down, it is only counted.
    pub foreseen: bool,
}

impl Busy {
    pub fn with(self, more: &[Order]) -> Busy {
        let fall = more.iter().filter(|o| matches!(o.task, Task::Body(_))).count();
        let quiet = more.iter().filter(|o| matches!(&o.task, Task::Still(f) if f.quiet())).count();
        self.and(fall, more.len() - fall - quiet)
    }

    pub fn and(self, fall: usize, stir: usize) -> Busy {
        Busy { fall: self.fall + fall, stir: self.stir + stir, ..self }
    }

    /// How many of what are too many for one shot.
    fn excess(self) -> Option<(usize, usize, &'static str)> {
        let kinds = [(self.fall, limits::LOOSE, "fall"), (self.stir, limits::STIRRED, "flow, smoke or are cloth")];
        kinds.into_iter().find(|(n, most, _)| n > most)
    }

    /// The same, unless it is too much. While it is only counted that is told
    /// in the end.
    pub fn fitting(self, at: Span) -> Result<Busy> {
        match self.excess().filter(|_| !self.foreseen) {
            Some((n, most, what)) => err(at, format!("with this {n} things {what} in this shot, and {most} are the most")),
            None => Ok(self),
        }
    }
}

impl Builder<'_> {
    /// Is there room for what `n` copies want of physics? The first is made, and
    /// before it there was as much as `before`. If the others were like it and
    /// that was too much, they are gone through once with no heap and no cloth
    /// laid down, and nothing of that stays but the number.
    pub(crate) fn foresee(&mut self, before: Busy, n: usize, at: Span, mut copy: impl FnMut(&mut Self, usize)) -> Result<()> {
        let busy = self.busy;
        if before.and(n * (busy.fall - before.fall), n * (busy.stir - before.stir)).fitting(at).is_ok() {
            return Ok(());
        }
        let cache = take(self.cache);
        (self.cache.shapes, self.cache.coarse, self.cache.grain) = (cache.shapes.clone(), cache.coarse, cache.grain.clone());
        let (errors, deferred) = (take(&mut self.errors), take(&mut self.deferred));
        let (worn, standing) = (self.worn.clone(), self.standing.clone());
        let (things, rounds, refused) = (self.things, self.rounds, self.refused);
        self.busy.foreseen = true;
        for i in 1..n {
            copy(self, i);
            if self.busy.excess().is_some() {
                break;
            }
        }
        let all = replace(&mut self.busy, busy);
        (self.things, self.rounds, self.refused) = (things, rounds, refused);
        (self.worn, self.standing) = (worn, standing);
        (self.errors, self.deferred) = (errors, deferred);
        *self.cache = cache;
        Busy { foreseen: false, ..all }.fitting(at).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};

    #[test]
    fn nothing_stays_of_copies_that_were_only_counted() {
        // As many falling in each as in the first would be too much, but there are not.
        let film = "void\nrow 51\n  if i < 1\n    pile 20 ball 1\n  else if i < 2\n    drape linen 5,5\n  else\n    ball 1";
        let film = Film::compile(film).unwrap();
        let items = film.stage(0, Cache::default()).unwrap().scene(0).unwrap().items;
        let cloths: Vec<usize> = items.iter().filter(|i| i.materials[0].name == "linen").map(|i| i.shape.mesh.tri.len()).collect();
        assert!(cloths.len() == 1 && cloths[0] > 1000, "a cloth, and no board in its place: {cloths:?}");
    }
}
