//! What a drink and its bubbles run into: the glass, and what lies in it.

use crate::swim::Swimmer;
use crate::vessel::Vessel;
use em_base::{v3, V3};

pub struct Banks<'a> {
    pub vessel: &'a Vessel,
    /// Bodies by their numbers.
    pub bodies: &'a [(usize, Swimmer<'a>)],
}

impl Banks<'_> {
    /// How far it is from `p` to the nearest side, negative beyond it, and the
    /// way from there into the drink.
    pub fn near(&self, p: V3) -> (f32, V3) {
        let (d, way) = self.vessel.shore(p.y - self.vessel.foot.y, p.x, p.z);
        let mut best = (d, v3(way.0, 0.0, way.1));
        for (_, b) in self.bodies {
            if (p - b.x).len() - b.form.radius < best.0 {
                let (d, n) = b.form.skin.smooth(b.q.back().turn(p - b.x));
                if d < best.0 {
                    best = (d, b.q.turn(n));
                }
            }
        }
        best
    }

    /// The same along the level surface.
    pub fn shore(&self, p: V3) -> (f32, V3) {
        let (d, n) = self.near(p);
        (d, v3(n.x, 0.0, n.z).norm())
    }
}
