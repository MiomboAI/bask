//! Liquid poured from a spout: a thread that falls, and the film it feeds.

use crate::bake::{Process, RATE};
use crate::bubbles::Bubble;
use crate::coil::Coil;
use crate::film::Film;
use crate::liquid::Liquid;
use crate::ground::Ground;
use crate::specks::Specks;
use crate::strand::Strand;
use crate::stream::{Spout, Stream};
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
    specks: Specks,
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
    pub strand: Strand,
    pub foot: Option<Foot>,
    pub bubbles: Vec<Bubble>,
}

impl Pour {
    pub fn new(ground: Arc<Ground>, liquid: Liquid, spout: Spout) -> Pour {
        Pour {
            film: Film::new(ground, liquid),
            stream: Stream::new(liquid, spout),
            coil: Coil::default(),
            foot: None,
            specks: Specks::new(),
        }
    }

    /// Liquid in the air and on the ground.
    pub fn total(&self) -> f32 {
        self.film.total() + self.stream.total()
    }
}

impl Process for Pour {
    type State = State;

    fn state(&self) -> State {
        let depth = self.film.reached.iter().map(|&i| self.film.depth(i)).collect();
        let bubbles = self.specks.bubbles(&self.stream, self.foot.as_ref());
        State { depth, strand: self.stream.strand(), foot: self.foot, bubbles }
    }

    fn tick(&mut self) {
        self.foot = None;
        let dt = 1.0 / (RATE * STEPS as f32);
        for _ in 0..STEPS {
            let (film, off) = (&self.film, self.coil.touch());
            let landed = self.stream.advance(dt, |x, z| film.level(x + off.x, z + off.z));
            if let Some(l) = landed {
                let r = if self.stream.beads.len() > 2 { self.stream.radius(1) } else { self.stream.mouth() * 0.3 };
                self.coil.advance(&self.film.liquid, r, l.speed, self.stream.time, dt);
                self.film.land(l.at + off, self.coil.rope, l.volume);
                // Its momentum presses on the liquid, shared out by the loops.
                let force = self.film.liquid.density * l.volume * l.speed / dt;
                self.film.press(l.at, self.coil.wide + self.coil.rope, force);
                self.foot = Some(Foot { at: l.at + off, r, coil: self.coil });
            }
            self.film.flow(dt);
            self.specks.step(dt, &self.stream, &self.film, landed.zip(self.foot.as_ref()));
        }
    }
}
