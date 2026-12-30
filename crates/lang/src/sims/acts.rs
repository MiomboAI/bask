//! What the simulations of a shot do, for whoever asks about it instead of
//! watching: what falls, when it lands and where it ends up, what is poured and
//! where that comes down, what rises and what stirs.

use super::bodies::Cast;
use super::{Order, Physics, Task};
use crate::group::{Group, Solid};
use crate::listed::Listed;
use em_base::V3;
use em_sim::RATE;
use std::collections::HashSet;
use std::rc::Rc;

/// What one statement sets going. Times are those of the scene.
pub(crate) struct Act {
    /// What the statement has made, as it is before anything moves.
    pub thing: Listed,
    pub from: f32,
    pub until: f32,
    pub way: Way,
    /// The statement: its bodies have the same.
    tags: Vec<u64>,
}

pub(crate) enum Way {
    /// Bodies get somewhere. If any of them falls, the first lands at that time.
    /// In the end their middles are at `last`, and they lie `still` or not.
    Goes { lands: Option<f32>, still: bool, last: Vec<V3> },
    /// Liquid of that name comes down there.
    Pours { liquid: Rc<str>, foot: V3 },
    /// Steam or smoke goes up.
    Rises,
    /// Cloth moves in the air.
    Stirs,
}

impl Act {
    pub fn falls(&self) -> bool {
        matches!(self.way, Way::Goes { lands: Some(_), .. })
    }
}

impl Physics {
    /// Everything that the statements behind `things`, as they are before
    /// anything has moved, set going until `end`.
    pub(crate) fn acts(&self, things: &[Listed], end: f32) -> Vec<Act> {
        let mut told: HashSet<u64> = HashSet::new();
        let mut acts = vec![];
        for thing in things {
            // A group has the orders of what is in it, which came before.
            let own: Vec<&Order> = thing.it.solid.group.sims.iter().filter(|o| !told.contains(&o.tag)).collect();
            let tags: Vec<u64> = own.iter().map(|o| o.tag).collect();
            told.extend(&tags);
            let begun = self.ways(thing, &own, end).into_iter().filter(|w| w.0 < end);
            acts.extend(begun.map(|(from, until, way)| Act { thing: thing.clone(), from, until: until.min(end), way, tags: tags.clone() }));
        }
        acts
    }

    /// What comes of the `orders` of one statement, from when until when.
    fn ways(&self, thing: &Listed, orders: &[&Order], end: f32) -> Vec<(f32, f32, Way)> {
        let bodies: Vec<u64> = orders.iter().filter(|o| matches!(o.task, Task::Body(_))).map(|o| o.tag).collect();
        let moved = self.cast.as_ref().and_then(|c| c.fate(&bodies, end));
        let poured = orders.iter().filter_map(|o| {
            let Task::Pour(j) = &o.task else { return None };
            // What the author calls it, if it is by itself and not part of a
            // thing that pours.
            let liquid = if thing.it.solid.group.set { thing.it.kind.clone() } else { j.mats[0].mat.name.as_str().into() };
            Some((j.after, j.after + j.amount(end).1, Way::Pours { liquid, foot: o.xf.point(j.foot()) }))
        });
        let fumes = orders.iter().filter_map(|o| match &o.task {
            Task::Fume(f) => Some(f.times()),
            _ => None,
        });
        // A kettle steams from two mouths at once.
        let risen = fumes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).map(|(from, until)| (from, until, Way::Rises));
        let hung = orders.iter().any(|o| matches!(o.task, Task::Hung(_))).then_some((f32::NEG_INFINITY, end, Way::Stirs));
        moved.into_iter().chain(poured).chain(risen).chain(hung).collect()
    }

    /// What an act has let fall by scene time `t`, where it is then.
    pub(crate) fn fallen(&self, a: &Act, t: f32) -> Rc<Solid> {
        let own = |tag: u64| a.tags.contains(&tag);
        let copies = self.cast.iter().flat_map(|c| &c.actors).filter(|x| own(x.tag) && x.from <= t).count();
        let pieces = self.cast.iter().flat_map(|c| c.at(t)).filter(|p| own(p.0)).map(|p| p.1).collect();
        Solid::new(Group { pieces, copies, ..Group::default() })
    }
}

impl Cast {
    /// What becomes of the bodies of a statement until `end`, if they get
    /// anywhere: from when they are let go or begin to move until all lie still.
    fn fate(&self, tags: &[u64], end: f32) -> Option<(f32, f32, Way)> {
        /// What gets less far than this in a tick lies still, cm; what turns
        /// is looked at a centimetre from its middle.
        const STILL: f32 = 0.004;
        /// It takes so many ticks to tell.
        const REST: usize = 6;
        /// What gets no farther than this has stayed where it was, and what
        /// comes down no faster than that in a tick does not fall.
        const STAYS: f32 = 0.3;
        const FALLS: f32 = 0.2;
        let own: Vec<_> = self.actors.iter().enumerate().filter(|(_, a)| tags.contains(&a.tag) && a.from < end).collect();
        if own.is_empty() {
            return None;
        }
        let mut bake = self.bake.borrow_mut();
        let last = ((end - self.begin) * RATE) as usize;
        bake.run(end - self.begin);
        // Looked up between two ticks, where rounding does no harm.
        let at = |i: usize, k: usize| bake.get((k as f32 + 0.5) / RATE).0.bodies[i];
        let time = |k: usize| self.begin + k as f32 / RATE;
        let (mut from, mut until) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut landed, mut still, mut ends) = (vec![], true, vec![]);
        for (i, a) in own {
            let first = ((a.from.max(self.begin) - self.begin) * RATE).ceil() as usize;
            let moves = |k: &usize| {
                let ((p, turned), (q, turns)) = (at(i, *k), at(i, k + 1));
                (q - p).len() + turns.since(turned).len() > STILL
            };
            let deep = |k: usize| at(i, k).0.y - at(i, k + 1).0.y;
            let end = at(i, last).0;
            if a.is_there() && (end - at(i, first).0).len() < STAYS {
                continue;
            }
            // As long as nothing is in its way it gets faster and faster.
            let down = (first + 1..last).find(|&k| deep(k - 1) > FALLS && deep(k) < deep(k - 1) - 1e-3);
            let begins = if a.is_there() { (first..last).find(moves).map_or(self.begin, time) } else { a.from };
            let rests = (first..last).rev().find(moves).map_or(first, |k| k + 1);
            (from, until) = (from.min(begins), until.max(time(rests)));
            // What is dropped has landed at the latest when it lies still.
            landed.extend(down.or((!a.is_there()).then_some(rests)).map(time));
            still &= rests + REST < last;
            ends.push(end);
        }
        let lands = landed.into_iter().reduce(f32::min);
        (!ends.is_empty()).then_some((from, until, Way::Goes { lands, still, last: ends }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Film;

    /// What cloth and coffee do can be told without playing out where every ball rolls.
    #[test]
    fn bodies_move_only_for_those_whose_they_are() {
        let sims = Film::compile("drop 2 ball 1 plastic from 9").unwrap().things().sims;
        let cast = Cast::new(&sims, &[], &[], vec![], 1.0, &mut Default::default()).unwrap().unwrap();
        let tag = cast.actors[0].tag;
        {
            // Whoever wants them to move would have to wait for this one.
            let _held = cast.bake.borrow_mut();
            assert!(cast.fate(&[], 1.0).is_none() && cast.fate(&[tag ^ 1], 1.0).is_none());
        }
        assert!(cast.fate(&[tag], 1.0).is_some());
    }
}
