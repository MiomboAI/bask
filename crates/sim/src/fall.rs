//! A thread that comes down on a film and lies down there.

use crate::coil::Coil;
use crate::film::Film;
use crate::strand::Strand;
use crate::thread::{Feed, Landed, Thread};
use em_base::V3;

pub struct Fall {
    pub thread: Thread,
    coil: Coil,
    /// Where it went under since the last `state`.
    pub foot: Option<Foot>,
}

/// Where a thread goes under.
#[derive(Copy, Clone, Debug)]
pub struct Foot {
    pub at: V3,
    /// Radius of the thread, and how it lies down.
    pub r: f32,
    pub coil: Coil,
}

/// A falling thread at the end of a tick.
#[derive(Clone, Default)]
pub struct Fell {
    pub strand: Strand,
    pub foot: Option<Foot>,
}

impl Fall {
    pub fn new(thread: Thread) -> Fall {
        Fall { thread, coil: Coil::default(), foot: None }
    }

    pub fn state(&self) -> Fell {
        Fell { strand: self.thread.strand(), foot: self.foot }
    }

    /// Advance by `dt` and give the film what arrives there.
    pub fn advance(&mut self, dt: f32, feed: Option<Feed>, film: &mut Film) -> Option<Landed> {
        let off = self.coil.touch();
        let landed = self.thread.advance(dt, feed, |x, z| film.level(x + off.x, z + off.z))?;
        let r = if self.thread.beads.len() > 2 { self.thread.radius(1) } else { self.thread.mouth * 0.3 };
        self.coil.advance(&film.liquid, r, landed.speed, self.thread.time, dt);
        film.land(landed.at + off, self.coil.rope, landed.volume);
        // Its momentum presses on the liquid, shared out by the loops.
        let force = film.liquid.density * landed.volume * landed.speed / dt;
        film.press(landed.at, self.coil.wide + self.coil.rope, force);
        self.foot = Some(Foot { at: landed.at + off, r, coil: self.coil });
        Some(landed)
    }
}
