//! Light that has been around: what surfaces receive from each other and from
//! the sky, by place.
//!
//! In a room lit by one window nearly all light has bounced several times, and
//! to follow every path through all of it is a waste: ten thousand of them end
//! on the same wall and ask the same question. So a few paths go ahead as
//! scouts and find out which places will be asked and how often, and each of
//! these is lit once, by paths that start there. A path that a rough surface
//! has scattered widely and that meets such a place reads the answer.
//!
//! The answer is how much light there is, not where it comes from. So for what
//! the surface mirrors the path goes on; and what a rough body sends back to
//! where light came from is added when the path looks at windows and lit places.
//!
//! Places are cubes as wide as what a scattered path can tell apart from where
//! it comes from, so an answer is a mean over what the path would have seen
//! anyhow. A path that finds nothing where it asks goes on as if there were
//! no such places at all.
//!
//! What comes straight from lamps is left out: paths ask for it where they
//! are, and `Spots` counts on it.

use crate::bodies::Inside;
use crate::cells::{side, Cell, Cells};
use crate::frame::Settings;
use crate::path::{self, Errand, Store};
use crate::places::{light, scouted, Asked};
use crate::prepare::Prepared;
use em_base::hash::combine64;
use em_base::V3;
use em_geo::Ray;

/// Paths of the picture for every scout.
const PATHS: usize = 64;
/// Paths that light a place for each scout that came there. They may be few,
/// since a point in the picture sees a great many places.
const EACH: usize = 4;
/// Edge of a place relative to the radius of what a path can tell apart.
const EDGE: f32 = 2.0;
/// Height above a place, relative to its edge, at which it has to be open.
const RISE: f32 = 0.25;
/// Bodies that send on less than this share of the light know nothing of it.
pub const BLACK: f32 = 0.01;

#[derive(Default)]
pub struct Bounced {
    cells: Cells<3>,
    any: bool,
}

/// The place for a point `p` with normal `n` inside `inside`, where a path can
/// tell things apart that are `foot` away from each other. Random numbers `u`
/// interpolate.
pub fn place(p: V3, n: V3, inside: Inside, foot: f32, u: [f32; 3]) -> Cell {
    let base = side(n).1;
    let owner = if inside == Inside::AIR { base } else { combine64(base, inside.key()) };
    Cell::around(p, n, foot * EDGE, u).of(owner)
}

impl Bounced {
    pub fn new(r: &Prepared, set: &Settings) -> Bounced {
        if set.exact {
            return Bounced::default();
        }
        let scouts = (set.paths() / PATHS).clamp(4096, 262_144);
        let asked = scouted(scouts, |which| path::scout(r, set, Store::Bounced, which));
        let places: Vec<&[Asked]> = asked.chunk_by(|a, b| a.cell == b.cell).filter(|a| is_whole(r, a)).collect();
        let lit = light(r, set, Errand::Place(Store::Bounced), &places, |a| a.len() * EACH);
        let known = || places.iter().zip(&lit).filter(|(_, l)| l.body > BLACK);
        let cells = Cells::new(places.len() * 4);
        for (a, l) in known() {
            cells.get(a[0].cell, |_| l.light[0].to_array());
        }
        Bounced { any: known().next().is_some(), cells }
    }

    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// Light that a white matte surface would send on at a place, if it is known.
    pub fn at(&self, place: Cell) -> Option<V3> {
        self.cells.peek(place).map(|[x, y, z]| V3::new(x, y, z))
    }
}

/// Do the points of a place get the same light? If a wall divides it, those on
/// one side do not see those on the other from a little above the surface.
fn is_whole(r: &Prepared, place: &[Asked]) -> bool {
    let above = |a: &Asked| a.p + a.n * (a.cell.edge() * RISE);
    place.windows(2).all(|two| {
        let (from, to) = (above(&two[0]), above(&two[1]));
        let way = (to - from).len();
        way <= 0.0 || !r.matter.world.blocked(Ray { o: from, d: (to - from) / way, tmin: 0.0, tmax: way }, two[0].s)
    })
}
