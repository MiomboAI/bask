//! Things that move by physics. While the scene is laid out, statements only
//! leave orders behind; once everything else is in place the orders are
//! played out against it, for the whole shot at once.

mod asked;
mod bodies;
mod cloth;
mod fume;
mod heard;
mod pool;
mod pour;

use crate::ast::{Cmd, Span};
use crate::build::{Builder, Names};
use crate::error::{self, Error};
use crate::group::{Group, Piece, Solid};
use bodies::{Bodies, Cast};
use cloth::Cloths;
use fume::{Fume, Fumes, Rising};
use em_base::{hash, Aabb, Xf, V3};
use em_scene::sound::{Cue, Stock};
use em_sim::{Obstacle, RATE};
use pool::{Basin, Fill, Pools};
use pour::{Jug, Poured, Pours};
use std::collections::HashMap;
use std::rc::Rc;

pub use bodies::{Free, Loose};

/// Statements that set something going.
pub const ACTS: &[&str] = &["drop", "pour", "steam", "smoke", "drape"];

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
}

/// Finished simulations, by what went into them.
#[derive(Default)]
pub struct Bakes {
    pub(crate) bodies: Bodies,
    pub(crate) pools: Pools,
    pours: Pours,
    fumes: Fumes,
    cloths: Cloths,
}

impl Order {
    /// Bodies that stand where they are until physics takes over.
    pub fn bodies(&self) -> &[Piece] {
        match &self.task {
            Task::Body(b) if !b.hidden => &b.pieces,
            Task::Still(f) => &f.body,
            _ => &[],
        }
    }

    /// The liquid it stands for, and where that is.
    fn fill(&self) -> Option<(Xf, &Rc<Fill>)> {
        match &self.task {
            Task::Still(f) => Some((self.xf, f)),
            _ => None,
        }
    }

    /// The same as something to look at, as long as it is at rest.
    fn still(&self) -> Option<Piece> {
        self.fill().map(|(xf, f)| Piece { xf: xf * f.body[0].xf, id: self.id, ..f.body[0].clone() })
    }
}

/// Everything in a shot that moves by physics. Scene time 0 is where all
/// simulations begin, whichever part of it the shot shows.
#[derive(Default)]
pub struct Physics {
    cast: Option<Cast>,
    pours: Vec<Poured>,
    basins: Vec<Basin>,
    fumes: Vec<Rising>,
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
        bakes: &mut Bakes,
        mut layout: impl FnMut(f32) -> Result<Group, Vec<Error>>,
    ) -> Result<Physics, Vec<Error>> {
        if first.sims.iter().all(|o| o.fill().is_some()) {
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
        let solid: Vec<&Piece> = first.pieces.iter().filter(|p| !p.off_camera && p.light.is_none()).collect();
        let stocks: Vec<Stock> = solid.iter().map(|p| p.mats[0].stock).collect();
        let obstacles: Vec<Obstacle> = solid
            .into_iter()
            .map(|p| {
                let mut path = paths.remove(&p.id).unwrap_or(vec![p.xf]);
                if path.iter().all(|x| *x == path[0]) {
                    path.truncate(1);
                }
                Obstacle { shape: p.shape.clone(), path }
            })
            .collect();
        let cast = Cast::new(&first.sims, &obstacles, &stocks, end, &mut bakes.bodies);
        let (mut pours, mut basins): (Vec<Poured>, Vec<Basin>) = Default::default();
        let mut flows = vec![];
        for o in &first.sims {
            let Task::Pour(j) = &o.task else { continue };
            flows.extend(heard::flow(o, j, end));
            let path = spouts.remove(&o.id).unwrap_or(vec![o.xf.point(j.from)]);
            let Some(vessel) = j.pool(&o.xf, end) else {
                pours.push(Poured::new(o, j, path, &obstacles, end, &mut bakes.pours));
                continue;
            };
            let k = basins.iter().position(|b| b.is(&vessel)).unwrap_or_else(|| {
                basins.push(Basin::new(o, j, vessel, &first.sims));
                basins.len() - 1
            });
            basins[k].add(o, j, path);
        }
        basins.iter_mut().for_each(|b| b.close(end, &mut bakes.pools));
        let mut fumes = vec![];
        for o in &first.sims {
            if let Task::Fume(f) = &o.task {
                let solids: Vec<_> = first.solids().map(|(p, xf)| (p.shape.clone(), xf)).collect();
                fumes.push(Rising::new(o, f, &solids, &mut bakes.fumes));
            }
        }
        Ok(Physics { cast, pours, basins, fumes, flows })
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
        let taken = |o: &Order| exposure.is_some() && self.basins.iter().any(|b| b.over == Some(o.id));
        all.pieces.extend(orders.iter().filter(|o| !taken(o)).filter_map(Order::still));
        let mut made: Vec<(u64, Piece)> = self.cast.as_ref().map_or(vec![], |c| c.at(t));
        if let Some(open) = exposure {
            made.extend(self.pours.iter().flat_map(|p| p.at(t, open).into_iter().map(|m| (p.tag, m))));
            made.extend(self.basins.iter().flat_map(|b| b.at(t, open)));
            all.volumes.extend(self.fumes.iter().filter_map(|f| f.at(t, open)));
        }
        let played = |s: &Solid| {
            let mut g = s.group.clone();
            let mut reach = Aabb::EMPTY;
            for o in std::mem::take(&mut g.sims) {
                g.pieces.extend(o.still());
                g.pieces.extend(made.iter().filter(|m| m.0 == o.tag).map(|m| m.1.clone()));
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
fn keyed(h: u64, m: &Xf) -> u64 {
    [m.x, m.y, m.z, m.o].iter().fold(h, |h, v| {
        [v.x, v.y, v.z].iter().fold(h, |h, c| hash::combine64(h, c.to_bits() as u64))
    })
}
