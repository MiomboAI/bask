//! Things that move by physics. While the scene is laid out, statements only
//! leave orders behind; once everything else is in place the orders are
//! played out against it, for the whole shot at once.

mod bodies;
mod pour;

use crate::build::Names;
use crate::error::Error;
use crate::group::{Group, Piece, Solid};
use bodies::{Bodies, Cast};
use em_base::{hash, Aabb, Xf, V3};
use em_sim::{Obstacle, RATE};
use pour::{Jug, Poured, Pours};
use std::collections::HashMap;
use std::rc::Rc;

pub use bodies::{Free, Loose};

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
}

/// Finished simulations, by what went into them.
#[derive(Default)]
pub struct Bakes {
    pub(crate) bodies: Bodies,
    pours: Pours,
}

impl Order {
    /// Bodies that stand where they are until physics takes over.
    pub fn bodies(&self) -> &[Piece] {
        match &self.task {
            Task::Body(b) if !b.hidden => &b.pieces,
            _ => &[],
        }
    }
}

/// Everything in a shot that moves by physics. Scene time 0 is where all
/// simulations begin, whichever part of it the shot shows.
#[derive(Default)]
pub struct Physics {
    cast: Option<Cast>,
    pours: Vec<Poured>,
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
        if first.sims.is_empty() {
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
        let solid = |p: &&Piece| !p.off_camera && p.light.is_none();
        let obstacles: Vec<Obstacle> = first
            .pieces
            .iter()
            .filter(solid)
            .map(|p| {
                let mut path = paths.remove(&p.id).unwrap_or(vec![p.xf]);
                if path.iter().all(|x| *x == path[0]) {
                    path.truncate(1);
                }
                Obstacle { shape: p.shape.clone(), path }
            })
            .collect();
        let cast = Cast::new(&first.sims, &obstacles, end, &mut bakes.bodies);
        let mut pours = vec![];
        for o in &first.sims {
            if let Task::Pour(j) = &o.task {
                let path = spouts.remove(&o.id).unwrap_or(vec![o.xf.point(j.from)]);
                pours.push(Poured::new(o, j, path, &obstacles, end, &mut bakes.pours));
            }
        }
        Ok(Physics { cast, pours })
    }

    /// Replace the orders in `all` by what has become of them at scene time
    /// `t`, and let the names they go by refer to that. Liquids change shape:
    /// that is only worked out for a picture, whose shutter stays open for
    /// `exposure` seconds.
    pub fn perform(&self, t: f32, exposure: Option<f32>, all: &mut Group, names: &mut Names) {
        if all.sims.is_empty() {
            return;
        }
        all.sims.clear();
        let mut made: Vec<(u64, Piece)> = self.cast.as_ref().map_or(vec![], |c| c.at(t));
        if let Some(open) = exposure {
            made.extend(self.pours.iter().flat_map(|p| p.at(t, open).into_iter().map(|m| (p.tag, m))));
        }
        let played = |s: &Solid| {
            let mut g = s.group.clone();
            let mut reach = Aabb::EMPTY;
            for o in std::mem::take(&mut g.sims) {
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

/// Mix a transform into a key.
fn keyed(h: u64, m: &Xf) -> u64 {
    [m.x, m.y, m.z, m.o].iter().fold(h, |h, v| {
        [v.x, v.y, v.z].iter().fold(h, |h, c| hash::combine64(h, c.to_bits() as u64))
    })
}
