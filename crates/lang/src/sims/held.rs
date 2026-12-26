//! The vessel that something is poured from: held out of sight, tipped so that
//! its lip is where the liquid leaves, and taken away when that is done.

use crate::group::{Group, Piece};
use super::MOUTH;
use em_base::{v3, Xf, V3};

/// Parameter by which a bottle learns how full it is: what is poured from is
/// full to the neck, as far as one sees into it.
pub const FULL: &str = "full";

/// Degrees by which something with a spout is tipped, a wide open one, and how
/// much more it takes the narrower the neck is.
const SPOUTED: f32 = 38.0;
const OPEN: f32 = 70.0;
const NARROW: f32 = 50.0;
/// Degrees by which it is set up again as the liquid ends.
const BACK: f32 = 45.0;
/// Seconds that takes, and until it is out of the way.
const RIGHTED: f32 = 0.8;
const GONE: f32 = 1.6;
/// How far its lip reaches past and below the point where the liquid leaves,
/// in cm: that comes out of the neck and over the lip.
const LIP: (f32, f32) = (1.1, 1.15);
/// How far that is to the side and up, in cm.
const AWAY: (f32, f32) = (60.0, 25.0);

pub struct Held {
    pieces: Vec<Piece>,
    /// Where the liquid leaves it, and which way that is from the middle, as
    /// it stands upright.
    lip: V3,
    way: V3,
    /// How far it has to be tipped, in degrees.
    tip: f32,
}

impl Held {
    /// `toward` is where the liquid goes, on the level.
    pub fn new(vessel: Group, toward: V3) -> Held {
        let across = |p: &V3| p.x.hypot(p.z);
        let widest = |points: &mut dyn Iterator<Item = V3>| points.max_by(|a, b| across(a).total_cmp(&across(b)));
        // A lid may have a hole too: it runs out of the mouth farthest out.
        let mouths = || vessel.parts.iter().filter(|p| &*p.0 == MOUTH).flat_map(|p| p.1.iter().copied());
        let spout = widest(&mut mouths()).filter(|p| across(p) > 0.5);
        let (lip, way, tip) = match spout {
            Some(p) => (p, v3(p.x, 0.0, p.z).norm(), SPOUTED),
            None => {
                let points = || vessel.solids().flat_map(|(p, xf)| p.shape.mesh.p.iter().map(move |q| xf.point(*q)));
                let high = vessel.bounds().hi.y;
                let of = |p: Option<V3>| p.map_or(1.0, |p| across(&p)).max(1e-3);
                let (rim, body) = (of(widest(&mut points().filter(|p| p.y > 0.995 * high))), of(widest(&mut points())));
                // Away from its handle, or else to the side: what is written
                // on it stays to be read.
                let lop = vessel.bounds().lo.x + vessel.bounds().hi.x;
                let way = V3::X * if lop.abs() > 0.1 * high { -lop } else { toward.x }.signum();
                (way * rim + V3::Y * high, way, OPEN + NARROW * (1.0 - rim / body))
            }
        };
        Held { pieces: vessel.pieces, lip, way, tip }
    }

    /// Its pieces with the lip at `spout`, so many seconds before the liquid
    /// begins to leave it or after it has ended, or 0 while it pours.
    pub fn at(&self, spout: V3, toward: V3, off: f32) -> impl Iterator<Item = Piece> + '_ {
        let ease = |t: f32| {
            let k = t.clamp(0.0, 1.0);
            k * k * (3.0 - 2.0 * k)
        };
        let tip = (self.tip - BACK * ease(off / RIGHTED)).to_radians();
        let away = ease((off - 0.5 * RIGHTED) / GONE);
        let turn = toward.x.atan2(toward.z) - self.way.x.atan2(self.way.z);
        let over = V3::Y.cross(toward).norm();
        let place = Xf::translate(spout + toward * LIP.0 - V3::Y * LIP.1 + (V3::Y * AWAY.1 - toward * AWAY.0) * away)
            * Xf::rotate(over, tip)
            * Xf::rotate(V3::Y, turn)
            * Xf::translate(-self.lip);
        self.pieces.iter().map(move |p| Piece { xf: place * p.xf, ..p.clone() })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_base::Aabb;

    /// Extent of what is made of `mat` at a frame.
    fn extent(src: &str, mat: &str, frame: usize) -> Aabb {
        let film = Film::compile(&format!("{src}\nvoid\nshot 6s")).unwrap();
        let scene = film.stage(0, Cache::default()).unwrap().scene(frame).unwrap();
        let of = scene.items.iter().filter(|i| i.materials[0].name == mat);
        of.fold(Aabb::EMPTY, |mut b, i| {
            i.shape.mesh.p.iter().for_each(|p| b.grow(i.xf[0].point(*p)));
            b
        })
    }

    #[test]
    fn a_bottle_is_tipped_over_the_glass_and_taken_away() {
        let src = "w = wineglass at 0,0\npour wine in w from bottle for 2";
        let (rim, held) = (extent(src, "crystal", 24).hi.y, extent(src, "bottle", 24));
        // Its lip is over the glass, its foot far out to the right.
        assert!(held.lo.y > rim + 2.0 && held.lo.y < rim + 9.0, "{held:?} over {rim}");
        assert!(held.lo.x > -2.0 && held.lo.x < 8.0 && held.hi.x > 25.0, "{held:?}");
        assert!(extent(src, "bottle", 130).lo.x > 45.0);
    }

    #[test]
    fn a_jug_is_held_by_its_handle() {
        // That would reach over the glass on the side it pours to.
        let jug = extent("w = wineglass at 0,0\npour milk in w from jug", "porcelain", 24);
        assert!(jug.lo.x > 2.0 && jug.hi.x > 15.0, "{jug:?}");
    }
}
