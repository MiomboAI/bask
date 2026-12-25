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
