//! Things that move by physics. While the scene is laid out, statements only
//! leave orders behind; once everything else is in place the orders are
//! played out against it, for the whole shot at once.

mod bodies;

use crate::build::Names;
use crate::error::Error;
use crate::group::{Group, Piece, Solid};
use bodies::Cast;
use em_base::{hash, Xf};
use em_sim::{Obstacle, RATE};
use std::collections::HashMap;
use std::rc::Rc;

pub use bodies::{Bakes, Free, Loose};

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
        let mut paths: HashMap<u64, Vec<Xf>> = HashMap::new();
        if timed && !first.sims.is_empty() {
            for k in 0..=(end * RATE).ceil() as usize {
                for p in layout(k as f32 / RATE)?.pieces {
                    paths.entry(p.id).or_default().push(p.xf);
                }
            }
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
        Ok(Physics { cast: Cast::new(&first.sims, &obstacles, end, bakes) })
    }

    /// Replace the orders in `all` by what has become of them at scene time
    /// `t`, and let the names they go by refer to that.
    pub fn perform(&mut self, t: f32, all: &mut Group, names: &mut Names) {
        all.sims.clear();
        let Some(cast) = &self.cast else { return };
        let bodies = cast.at(t);
        for n in names.values_mut().filter(|n| !n.solid.group.sims.is_empty()) {
            let mut g = n.solid.group.clone();
            for o in std::mem::take(&mut g.sims) {
                g.pieces.extend(bodies.iter().filter(|b| b.0 == o.tag).map(|b| b.1.clone()));
            }
            n.solid = Solid::new(g);
            n.bounds = n.bounds.union(&n.solid.bounds);
        }
        all.pieces.extend(bodies.into_iter().map(|b| b.1));
    }
}

/// Mix a transform into a key.
fn keyed(h: u64, m: &Xf) -> u64 {
    [m.x, m.y, m.z, m.o].iter().fold(h, |h, v| {
        [v.x, v.y, v.z].iter().fold(h, |h, c| hash::combine64(h, c.to_bits() as u64))
    })
}
