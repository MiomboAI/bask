//! Liquid poured from a spout: a thread that falls, the film it feeds, what
//! drips off that and what goes into the ground.

use crate::bake::{Process, RATE};
use crate::bubbles::Bubble;
use crate::drips::Drips;
use crate::fall::{Fall, Fell};
use crate::film::Film;
use crate::ground::Ground;
use crate::liquid::Liquid;
use crate::soak::Soak;
use crate::specks::Specks;
use crate::stream::Spout;
use std::sync::Arc;

/// Times per tick that liquid lands and the film flows. More in one go would
/// pile up faster than it can spread, and swallow the thread from below.
const STEPS: usize = 10;

pub struct Pour {
    pub film: Film,
    spout: Spout,
    stream: Fall,
    drips: Drips,
    specks: Specks,
    pub soak: Soak,
}

pub const STREAM: u32 = 0;

/// A pour at the end of a tick.
pub struct State {
    /// Depth of liquid on each vertex of `Film::reached`, as far as it had
    /// come by then.
    pub depth: Vec<f32>,
    /// Threads by number. That from the spout is `STREAM`, all others hang
    /// from the film.
    pub threads: Vec<(u32, Fell)>,
    pub bubbles: Vec<Bubble>,
    /// How full of it the ground is, where any has gone in by then.
    pub soaked: Vec<f32>,
}

impl Pour {
    pub fn new(ground: Arc<Ground>, liquid: Liquid, spout: Spout) -> Pour {
        let stream = Fall::new(spout.thread(liquid));
        let soak = Soak::new(ground.clone(), liquid.viscosity);
        Pour { film: Film::new(ground, liquid), spout, stream, drips: Drips::default(), specks: Specks::new(), soak }
    }

    /// Liquid in the air and on the ground.
    pub fn total(&self) -> f32 {
        self.film.total() + self.stream.thread.total() + self.drips.total()
    }
}

impl Process for Pour {
    type State = State;

    fn state(&self) -> State {
        let depth = self.film.reached.iter().map(|&i| self.film.depth(i)).collect();
        let bubbles = self.specks.bubbles(&self.stream.thread, self.stream.foot.as_ref());
        let threads = [(STREAM, self.stream.state())].into_iter().chain(self.drips.state()).collect();
        State { depth, threads, bubbles, soaked: self.soak.state() }
    }

    fn tick(&mut self) {
        self.stream.foot = None;
        self.drips.gather(1.0 / RATE, &mut self.film);
        self.soak.drink(1.0 / RATE, &mut self.film);
        let dt = 1.0 / (RATE * STEPS as f32);
        for _ in 0..STEPS {
            let feed = self.spout.leaves(self.stream.thread.time + dt, dt);
            let landed = self.stream.advance(dt, feed, &mut self.film);
            self.drips.advance(dt, &mut self.film);
            self.film.flow(dt);
            self.specks.step(dt, &self.stream.thread, &self.film, landed.zip(self.stream.foot.as_ref()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Aabb, Xf};
    use em_geo::shapes;

    #[test]
    fn as_much_is_there_as_was_poured_and_it_does_not_tower() {
        let block = shapes::rounded_box(v3(9.0, 1.0, 9.0), 0.3, 3);
        let room = Aabb::new(v3(-6.0, -0.5, -6.0), v3(6.0, 6.0, 6.0));
        let ground = Arc::new(Ground::new(&[(&block, Xf::ID)], room, 0.1, 0.25, 1.8, |_| 1.8));
        for pascal_seconds in [0.2, 3.0, 60.0] {
            let spout = Spout { path: vec![v3(0.0, 17.0, 0.0)], rate: 12.0, until: 9.0, ..Spout::default() };
            let mut pour = Pour::new(ground.clone(), Liquid::kitchen(pascal_seconds), spout);
            (0..60).for_each(|_| pour.tick());
            let deepest = pour.film.reached.iter().map(|&i| pour.film.depth(i)).fold(0.0, f32::max);
            // A second at 12 cm^3/s, less the swell.
            assert!((pour.total() - 11.4).abs() < 0.4, "{} cm^3 at {pascal_seconds} Pa s", pour.total());
            assert!(deepest < 3.5, "{deepest} cm at {pascal_seconds} Pa s");
        }
    }
}
