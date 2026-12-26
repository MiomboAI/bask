//! A thread that comes down on a film and lies down there.

use crate::coil::Coil;
use crate::film::Film;
use crate::strand::Strand;
use crate::thread::{Feed, Landed, Thread};
use em_base::{v3, V3};

pub struct Fall {
    pub thread: Thread,
    coil: Coil,
    /// How high up it comes from: it passes under nothing that is higher.
    high: f32,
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
    /// Way from there into a steep side next to it: none on level ground.
    pub clings: V3,
}

/// A falling thread at the end of a tick.
#[derive(Clone, Default)]
pub struct Fell {
    pub strand: Strand,
    pub foot: Option<Foot>,
    /// How deep the liquid hangs that it comes out of, if it hangs from a film.
    pub root: Option<f32>,
}

impl Fall {
    pub fn new(thread: Thread) -> Fall {
        Fall { thread, coil: Coil::default(), high: 0.0, foot: None }
    }

    pub fn state(&self) -> Fell {
        Fell { strand: self.thread.strand(), foot: self.foot, root: None }
    }

    /// Advance by `dt` and give the film what arrives there. What meets nothing
    /// is lost where the known room ends.
    pub fn advance(&mut self, dt: f32, feed: Option<Feed>, film: &mut Film) -> Option<Landed> {
        self.high = feed.map_or(self.high, |f| f.at.y);
        let (off, high) = (self.coil.touch(), self.high);
        let floor = |x: f32, z: f32| film.level(v3(x + off.x, high, z + off.z));
        let landed = self.thread.advance(dt, feed, |x, z| floor(x, z).unwrap_or(film.ground.room.lo.y))?;
        floor(landed.at.x, landed.at.z)?;
        let r = if self.thread.beads.len() > 2 { self.thread.radius(1) } else { self.thread.mouth * 0.3 };
        self.coil.advance(&film.liquid, r, landed.speed, high - landed.at.y, self.thread.time, dt);
        let axis = v3(landed.at.x, high, landed.at.z);
        film.land(axis + off, self.coil.rope, landed.volume);
        // Its momentum presses on the liquid, shared out by the loops.
        let force = film.liquid.density * landed.volume * landed.speed / dt;
        film.press(axis, self.coil.wide + self.coil.rope, force);
        let at = landed.at + off;
        let (gap, n) = film.ground.height(at);
        let clings = v3(n.x, 0.0, n.z) * -(gap.max(0.0) + r);
        self.foot = Some(Foot { at, r, coil: self.coil, clings });
        Some(landed)
    }
}
