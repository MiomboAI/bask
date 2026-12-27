//! What the simulations of a shot do, for whoever asks about it instead of
//! watching: what falls and when it lands, what is poured and where that comes
//! down.

use super::bodies::Cast;
use super::{Physics, Task};
use crate::group::{Group, Solid};
use crate::names::Names;
use crate::survey::{Labels, Listed};
use em_base::V3;
use em_sim::RATE;
use std::rc::Rc;

/// What one statement sets going. Times are those of the scene.
pub(crate) struct Act {
    pub name: String,
    pub kind: Rc<str>,
    pub from: f32,
    pub until: f32,
    pub way: Way,
    /// The statement: its bodies have the same.
    tag: u64,
}

pub(crate) enum Way {
    /// Things fall, and the first of them lands at that time.
    Falls { lands: f32 },
    /// Liquid comes down there.
    Pours { foot: V3 },
}

impl Physics {
    /// Everything that the statements behind `names`, as they are before
    /// anything has moved, set going until `end`.
    pub(crate) fn acts(&self, names: &Names, end: f32) -> Vec<Act> {
        let (mut acts, mut labels): (Vec<Act>, _) = (vec![], Labels::default());
        for (n, o) in names.values().flat_map(|n| n.solid.group.sims.iter().map(move |o| (n, o))) {
            // A group has the orders of what is in it, which came before.
            if acts.iter().any(|a| a.tag == o.tag) {
                continue;
            }
            let done = match &o.task {
                Task::Body(b) if b.hidden => {
                    let fall = self.cast.as_ref().and_then(|c| c.fall(o.tag, end));
                    fall.map(|[from, lands, rests]| (from, rests, Way::Falls { lands }))
                }
                Task::Pour(j) => {
                    let lasts = j.amount(end).1;
                    (lasts > 0.0).then(|| (j.after, j.after + lasts, Way::Pours { foot: o.xf.point(j.foot()) }))
                }
                _ => None,
            };
            let Some((from, until, way)) = done else { continue };
            acts.push(Act { name: labels.next(&n.name), kind: n.kind.clone(), from, until, way, tag: o.tag });
        }
        acts
    }

    /// What an act has dropped by scene time `t`, where it is then.
    pub(crate) fn dropped(&self, a: &Act, t: f32) -> Option<Listed> {
        let cast = self.cast.as_ref()?;
        let count = cast.actors.iter().filter(|x| x.tag == a.tag && x.from <= t).count();
        let pieces = cast.at(t).into_iter().filter(|p| p.0 == a.tag).map(|p| p.1).collect();
        let solid = Solid::new(Group { pieces, ..Group::default() });
        (count > 0).then(|| Listed { name: a.name.clone(), kind: a.kind.clone(), count, solid })
    }
}

impl Cast {
    /// When the bodies of a statement are let go, when the first of them
    /// lands, and when all lie still: at `end` at the latest.
    fn fall(&self, tag: u64, end: f32) -> Option<[f32; 3]> {
        /// What gets less far than this in a tick lies still, cm.
        const STILL: f32 = 0.004;
        let mut bake = self.bake.borrow_mut();
        let last = ((end - self.begin) * RATE) as usize;
        bake.run(end - self.begin);
        // Looked up between two ticks, where rounding does no harm.
        let at = |i: usize, k: usize| bake.get((k as f32 + 0.5) / RATE).0.bodies[i].0;
        let time = |k: usize| self.begin + k as f32 / RATE;
        let own = self.actors.iter().enumerate().filter(|(_, a)| a.tag == tag && a.from < end);
        let falls = own.map(|(i, a)| {
            let first = ((a.from - self.begin) * RATE).ceil() as usize;
            let deep = |k: usize| at(i, k).y - at(i, k + 1).y;
            // As long as nothing is in its way it gets faster and faster.
            let lands = (first + 1..last).find(|&k| deep(k) < deep(k - 1) - 1e-3).unwrap_or(last);
            let rests = (first..last).rev().find(|&k| (at(i, k + 1) - at(i, k)).len() > STILL).map_or(first, |k| k + 1);
            [a.from, time(lands), time(rests)]
        });
        falls.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2])])
    }
}
