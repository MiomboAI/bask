//! Liquid poured from a spout: a thread that falls, and the film it feeds.

use crate::bake::{Process, RATE};
use crate::film::{Film, Liquid};
use crate::ground::Ground;
use crate::stream::{Bead, Spout, Stream};
use em_base::V3;
use std::sync::Arc;

/// Steps of the falling thread per tick.
const STEPS: usize = 10;

pub struct Pour {
    pub film: Film,
    stream: Stream,
    foot: Option<Foot>,
}

/// Where the thread goes under.
#[derive(Copy, Clone, Debug)]
pub struct Foot {
    pub at: V3,
    pub r: f32,
}

/// A pour at the end of a tick.
pub struct State {
    /// Depth of liquid on each vertex of `Film::reached`, as far as it had
    /// come by then.
    pub depth: Vec<f32>,
    /// The thread, from the lowest bead up.
    pub thread: Vec<Bead>,
    /// Radius of the thread at every bead.
    pub radius: Vec<f32>,
    /// Liquid in the drop that leads the thread.
    pub head: f32,
    /// Whether the thread still hangs from the spout.
    pub held: bool,
    pub foot: Option<Foot>,
}

impl Pour {
    pub fn new(ground: Arc<Ground>, liquid: Liquid, spout: Spout) -> Pour {
        Pour { film: Film::new(ground, liquid), stream: Stream::new(liquid, spout), foot: None }
    }

    /// Liquid in the air and on the ground.
    pub fn total(&self) -> f32 {
        self.film.total() + self.stream.total()
    }
}

impl Process for Pour {
    type State = State;

    fn state(&self) -> State {
        let s = &self.stream;
        State {
            depth: self.film.reached.iter().map(|&i| self.film.depth(i)).collect(),
            thread: s.beads.iter().copied().collect(),
            radius: (0..s.beads.len()).map(|i| s.radius(i)).collect(),
            head: s.head,
            held: s.held(),
            foot: self.foot,
        }
    }

    fn tick(&mut self) {
        let dt = 1.0 / RATE;
        let mut foot = None;
        for _ in 0..STEPS {
            let film = &self.film;
            let Some(l) = self.stream.advance(dt / STEPS as f32, |x, z| film.level(x, z)) else { continue };
            let r = if self.stream.beads.len() > 2 { self.stream.radius(1) } else { self.stream.mouth() * 0.3 };
            // Momentum that arrives, spread over the whole tick.
            let force = self.film.liquid.density * l.volume * l.speed / dt;
            self.film.land(l.at, 1.5 * r, l.volume, force);
            foot = Some(Foot { at: l.at, r });
        }
        self.foot = foot;
        self.film.flow(dt);
    }
}
