//! Liquid poured from a spout: a thread that falls, and the film it feeds.

use crate::bake::{Process, RATE};
use crate::coil::Coil;
use crate::film::{Film, Liquid};
use crate::ground::Ground;
use crate::stream::{Bead, Spout, Stream};
use em_base::V3;
use std::sync::Arc;

/// Times per tick that liquid lands and the film flows. More in one go would
/// pile up faster than it can spread, and swallow the thread from below.
const STEPS: usize = 10;

pub struct Pour {
    pub film: Film,
    stream: Stream,
    coil: Coil,
    foot: Option<Foot>,
}

/// Where the thread goes under.
#[derive(Copy, Clone, Debug)]
pub struct Foot {
    pub at: V3,
    /// Radius of the thread, and how it lies down.
    pub r: f32,
    pub coil: Coil,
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
        Pour { film: Film::new(ground, liquid), stream: Stream::new(liquid, spout), coil: Coil::default(), foot: None }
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
        self.foot = None;
        let dt = 1.0 / (RATE * STEPS as f32);
        for _ in 0..STEPS {
            let (film, off) = (&self.film, self.coil.touch());
            if let Some(l) = self.stream.advance(dt, |x, z| film.level(x + off.x, z + off.z)) {
                let r = if self.stream.beads.len() > 2 { self.stream.radius(1) } else { self.stream.mouth() * 0.3 };
                self.coil.advance(&self.film.liquid, r, l.speed, self.stream.time, dt);
                self.film.land(l.at + off, self.coil.rope, l.volume);
                // Its momentum presses on the liquid, shared out by the loops.
                let force = self.film.liquid.density * l.volume * l.speed / dt;
                self.film.press(l.at, self.coil.wide + self.coil.rope, force);
                self.foot = Some(Foot { at: l.at + off, r, coil: self.coil });
            }
            self.film.flow(dt);
        }
    }
}
