//! Things that move by physics. While the scene is laid out, statements only
//! leave orders behind; once everything else is in place the orders are
//! played out against it, for the whole shot at once.

mod acts;
mod asked;
mod bodies;
mod cloth;
mod fume;
mod hang;
mod heard;
mod held;
mod pool;
mod pour;
mod toss;

use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{self, Error};
use crate::group::{Group, Piece, Solid};
use crate::limits;
use bodies::{Bodies, Cast};
use cloth::Cloths;
use fume::{Fume, Fumes, Rising};
use hang::{Hanging, Hangings, Hung};
use em_base::{hash, Aabb, Xf, V3};
use em_scene::sound::{Cue, Stock};
use em_sim::{Obstacle, RATE};
use pool::{Basin, Fill, Pools};
use pour::{Jug, Poured, Pours};
use std::collections::HashMap;
use std::rc::Rc;

pub(crate) use acts::{Act, Way};
pub(crate) use bodies::{begins, solid};
pub use bodies::{Free, Loose};
pub(crate) use fume::MOUTH;
pub use hang::Air;

/// Statements that set something going.
pub const ACTS: &[&str] = &["drop", "pour", "steam", "smoke", "drape"];

/// Cloth that moves: an object like any other, but for how it gets its shape.
pub const HANG: &str = "hang";

/// Something to be simulated, in the coordinates of the group it is part of.
#[derive(Clone)]
pub struct Order {
    /// The statement that asked for it; survives copying and moving.
    pub tag: u64,
    pub id: u64,
    pub xf: Xf,
    pub task: Task,
}

#[derive(Clone)]
pub enum Task {
    Body(Rc<Loose>),
    Pour(Rc<Jug>),
    /// Liquid at rest in a vessel, unless something disturbs it.
    Still(Rc<Fill>),
    Fume(Rc<Fume>),
    Hung(Rc<Hung>),
}

/// What keeps physics busy in a shot: how many things fall, on their way or into
/// a heap, and how many flow, smoke or are cloth.
#[derive(Copy, Clone, Default)]
pub(crate) struct Busy {
    fall: usize,
    stir: usize,
}

impl Busy {
    pub fn with(self, more: &[Order]) -> Busy {
        let fall = more.iter().filter(|o| matches!(o.task, Task::Body(_))).count();
        let quiet = more.iter().filter(|o| matches!(&o.task, Task::Still(f) if f.quiet())).count();
        self.and(fall, more.len() - fall - quiet)
    }

    pub fn and(self, fall: usize, stir: usize) -> Busy {
        Busy { fall: self.fall + fall, stir: self.stir + stir }
    }

    /// What it comes to if all that came since `before` comes `n` times.
    pub fn repeated(self, before: Busy, n: usize) -> Busy {
        before.and(n * (self.fall - before.fall), n * (self.stir - before.stir))
    }

    /// The same, unless it is too much for one shot.
    pub fn fitting(self, at: Span) -> error::Result<Busy> {
        let kinds = [(self.fall, limits::LOOSE, "fall"), (self.stir, limits::STIRRED, "flow, smoke or are cloth")];
        match kinds.into_iter().find(|(n, most, _)| n > most) {
            Some((n, most, what)) => error::err(at, format!("with this {n} things {what} in this shot, and {most} are the most")),
            None => Ok(self),
        }
    }
}

/// Finished simulations, by what went into them.
#[derive(Default)]
pub struct Bakes {
    pub(crate) bodies: Bodies,
    pub(crate) pools: Pools,
    pours: Pours,
    fumes: Fumes,
    cloths: Cloths,
    hangings: Hangings,
}

impl Order {
    /// Bodies that stand where they are until physics takes over.
    pub fn bodies(&self) -> &[Piece] {
        match &self.task {
            Task::Body(b) if !b.hidden => &b.pieces,
            Task::Still(f) => &f.body,
            Task::Hung(h) => &h.body,
            _ => &[],
        }
    }

    /// Whether it is something dropped, which is nowhere until its turn comes.
    fn falls(&self) -> bool {
        matches!(&self.task, Task::Body(b) if b.hidden)
    }

    /// The liquid it stands for, and where that is.
    fn fill(&self) -> Option<(Xf, &Rc<Fill>)> {
        match &self.task {
            Task::Still(f) => Some((self.xf, f)),
            _ => None,
        }
    }

    /// What it looks like as long as nothing moves it.
    fn still(&self) -> Option<Piece> {
        let body = match &self.task {
            Task::Still(f) => &f.body[0],
            Task::Hung(h) => &h.body[0],
            _ => return None,
        };
        Some(Piece { xf: self.xf * body.xf, id: self.id, ..body.clone() })
    }
}

/// Everything in a shot that moves by physics. Scene time 0 is where all
/// simulations begin, whichever part of it the shot shows.
#[derive(Default)]
pub struct Physics {
    cast: Option<Cast>,
    pours: Vec<Poured>,
    fumes: Vec<Rising>,
    hangings: Vec<Hanging>,
    /// What was dropped, where it lies in the end. One looks at where things
    /// land, not at where they come from.
    landed: Vec<(u64, Piece)>,
    /// What the pours sound like, in scene time.
    flows: Vec<Cue>,
}

impl Physics {
    /// Prepare the orders in `first`, the scene at its first instant.
    /// `layout` gives the scene at other times, up to `end`; it is only asked
    /// when something besides the simulations moves.
    pub fn new(
        first: &Group,
        timed: bool,
        end: f32,
        air: Air,
        bakes: &mut Bakes,
        mut layout: impl FnMut(f32) -> Result<Group, Vec<Error>>,
    ) -> Result<Physics, Vec<Error>> {
        if first.sims.iter().all(|o| matches!(&o.task, Task::Still(f) if f.quiet())) {
            return Ok(Physics::default());
        }
        let (mut paths, mut spouts): (HashMap<u64, Vec<Xf>>, HashMap<u64, Vec<V3>>) = Default::default();
        let mut note = |g: &Group| {
            g.pieces.iter().for_each(|p| paths.entry(p.id).or_default().push(p.xf));
            for o in &g.sims {
                if let Task::Pour(j) = &o.task {
                    spouts.entry(o.id).or_default().push(o.xf.point(j.from));
                }
            }
        };
        if timed {
            for k in 0..=(end * RATE).ceil() as usize {
                note(&layout(k as f32 / RATE)?);
            }
        } else {
            note(first);
        }
        let solid: Vec<&Piece> = first.pieces.iter().filter(|p| !p.off_camera && !p.slight && p.light.is_none()).collect();
        let stocks: Vec<Stock> = solid.iter().map(|p| p.mats[0].stock).collect();
        let obstacles: Vec<Obstacle> = solid
            .into_iter()
            .map(|p| {
                let mut path = paths.remove(&p.id).unwrap_or(vec![p.xf]);
                if path.iter().all(|x| *x == path[0]) {
                    path.truncate(1);
                }
                Obstacle { shape: p.shape.clone(), path, soaks: p.mats[0].soaks }
            })
            .collect();
        let mut basins: Vec<Basin> = first.sims.iter().filter_map(Basin::still).filter(|b| b.sparkles() > 0.0).collect();
        let mut spread = vec![];
        let mut flows = vec![];
        for o in &first.sims {
            let Task::Pour(j) = &o.task else { continue };
            j.check(end).map_err(|e| vec![e])?;
            flows.extend(heard::flow(o, j, end));
            let path = spouts.remove(&o.id).unwrap_or(vec![o.xf.point(j.from)]);
            let Some(vessel) = j.pool(&o.xf, end) else {
                spread.push((o, j, path));
                continue;
            };
            let k = basins.iter().position(|b| b.is(&vessel)).unwrap_or_else(|| {
                basins.push(Basin::under(o, j, vessel, &first.sims));
                basins.len() - 1
            });
            basins[k].add(o, j, path);
        }
        let cast = Cast::new(&first.sims, &obstacles, &stocks, basins, end, &mut bakes.bodies).map_err(|e| vec![e])?;
        let pours = spread.into_iter().map(|(o, j, path)| {
            // What has been dropped before is ground like any other.
            let resting = cast.as_ref().map_or(vec![], |c| c.resting(j.after, end));
            let ground = [&obstacles[..], &resting].concat();
            Poured::new(o, j, path, &ground, end, &mut bakes.pours)
        });
        let pours = pours.collect();
        let (mut fumes, mut hangings) = (vec![], vec![]);
        let solids: Vec<_> = first.solids().map(|(p, xf)| (p.shape.clone(), xf)).collect();
        for o in &first.sims {
            match &o.task {
                Task::Fume(f) => fumes.push(Rising::new(o, f, &solids, &mut bakes.fumes)),
                Task::Hung(h) => hangings.push(Hanging::new(o, h, &solids, air, &mut bakes.hangings)),
                _ => {}
            }
        }
        let dropped = first.sims.iter().any(Order::falls);
        let landed = cast.as_ref().filter(|_| dropped).map_or(vec![], |c| c.at(end));
        Ok(Physics { cast, pours, fumes, hangings, landed, flows })
    }

    /// The same in clear air, without steam and smoke.
    pub fn clear(self) -> Physics {
        Physics { fumes: vec![], ..self }
    }

    /// Replace the orders in `all` by what has become of them at scene time
    /// `t`, and let the names they go by refer to that. Liquids change shape:
    /// that is only worked out for a picture, whose shutter stays open for
    /// `exposure` seconds.
    pub fn perform(&self, t: f32, exposure: Option<f32>, all: &mut Group, names: &mut Names) {
        if all.sims.is_empty() {
            return;
        }
        let orders = std::mem::take(&mut all.sims);
        for o in &orders {
            if let Task::Pour(j) = &o.task {
                all.pieces.extend(j.held(t).map(|p| Piece { xf: o.xf * p.xf, id: hash::combine64(o.id, p.id), ..p }));
            }
        }
        let moves = |o: &Order| matches!(o.task, Task::Hung(_)) || self.cast.as_ref().is_some_and(|c| c.stirs(o.id));
        let taken = |o: &Order| exposure.is_some() && moves(o);
        all.pieces.extend(orders.iter().filter(|o| !taken(o)).filter_map(Order::still));
        let mut made: Vec<(u64, Piece)> = self.cast.as_ref().map_or(vec![], |c| c.at(t));
        if let Some(open) = exposure {
            made.extend(self.pours.iter().flat_map(|p| p.at(t, open).into_iter().map(|m| (p.tag, m))));
            made.extend(self.cast.iter().flat_map(|c| c.liquids(t, open)));
            made.extend(self.hangings.iter().map(|h| (h.tag, h.at(t, open))));
            all.volumes.extend(self.fumes.iter().filter_map(|f| f.at(t, open)));
        }
        let played = |s: &Solid| {
            let mut g = s.group.clone();
            let mut reach = Aabb::EMPTY;
            for o in std::mem::take(&mut g.sims) {
                g.pieces.extend(o.still());
                let from = if o.falls() { &self.landed } else { &made };
                g.pieces.extend(from.iter().filter(|m| m.0 == o.tag).map(|m| m.1.clone()));
                if let Task::Pour(j) = &o.task {
                    reach = reach.union(&j.extent().transformed(&o.xf));
                }
            }
            Solid::reaching(reach, s.origin, g)
        };
        for n in names.values_mut().filter(|n| !n.whole.group.sims.is_empty()) {
            n.change(&played);
        }
        all.pieces.extend(made.into_iter().map(|m| m.1));
    }
}

impl Builder<'_> {
    /// Evaluate one of `ACTS`: what it does is left behind as orders, unless it
    /// has come to rest before the film begins.
    pub(crate) fn act(&mut self, c: &Cmd, at: Span, support: Option<&Rc<Solid>>, names: &Names) -> error::Result<Group> {
        match c.head.as_str() {
            "drop" => self.dropped(c, at, support, names),
            "pour" => self.poured(c, at, support, names),
            "drape" => self.draped(c, at, support, names),
            _ => self.fuming(c, at, support, names),
        }
    }
}

/// Mix a transform into a key.
pub(crate) fn keyed(h: u64, m: &Xf) -> u64 {
    [m.x, m.y, m.z, m.o].iter().fold(h, |h, v| {
        [v.x, v.y, v.z].iter().fold(h, |h, c| hash::combine64(h, c.to_bits() as u64))
    })
}
