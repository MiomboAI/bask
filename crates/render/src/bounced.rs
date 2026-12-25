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

use crate::cells::{side, Cell, Cells};
use crate::frame::Settings;
use crate::path::{self, Start};
use crate::prepare::Prepared;
use em_base::{par, LANES, V3};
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
/// Scouts handed to a thread at a time.
const LOAD: usize = 1024;

#[derive(Default)]
pub struct Bounced {
    cells: Cells<3>,
    any: bool,
}

/// A path has asked at `p`, at shutter time `s`.
#[derive(Clone)]
pub struct Asked {
    cell: Cell,
    p: V3,
    n: V3,
    s: f32,
}

impl Asked {
    /// `foot` is the radius of what the path can tell apart; random numbers `u`
    /// interpolate.
    pub fn new(p: V3, n: V3, s: f32, foot: f32, u: [f32; 3]) -> Asked {
        Asked { cell: cell(p, n, foot, u), p, n, s }
    }
}

fn cell(p: V3, n: V3, foot: f32, u: [f32; 3]) -> Cell {
    Cell::around(p, n, foot * EDGE, u).of(side(n).1)
}

impl Bounced {
    pub fn new(r: &Prepared, set: &Settings) -> Bounced {
        if set.exact {
            return Bounced::default();
        }
        let scouts = (set.w * set.h * set.spp as usize / PATHS).clamp(4096, 262_144);
        let load = |k: usize| path::scout(r, set, k * LOAD..scouts.min((k + 1) * LOAD));
        let mut asked = par::map(scouts.div_ceil(LOAD), load).concat();
        asked.sort_by_key(|a| a.cell.key());
        let places: Vec<&[Asked]> = asked.chunk_by(|a, b| a.cell == b.cell).filter(|a| is_whole(r, a)).collect();
        // Groups whose paths fill eight lanes, whoever takes them.
        let light = |k: usize| {
            let group = &places[k * LANES..places.len().min((k + 1) * LANES)];
            path::received(r, set, &group.iter().map(|a| starts(a)).collect::<Vec<_>>())
        };
        let lit = par::map(places.len().div_ceil(LANES), light).concat();
        let cells = Cells::new(places.len() * 4);
        for (a, light) in places.iter().zip(&lit).filter_map(|(a, l)| Some((a, l.as_ref()?))) {
            cells.get(a[0].cell, |_| light.to_array());
        }
        Bounced { any: lit.iter().any(|l| l.is_some()), cells }
    }

    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// Light that a white matte surface would send on where a path has `asked`,
    /// if that is known.
    pub fn at(&self, asked: &Asked) -> Option<V3> {
        self.cells.peek(asked.cell).map(|[x, y, z]| V3::new(x, y, z))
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

/// Paths that light a place, spread over the points where scouts asked.
fn starts(place: &[Asked]) -> Vec<Start> {
    let start = |i: usize| {
        let a = &place[i % place.len()];
        Start { p: a.p, n: a.n, s: a.s, seed: a.cell.key() as u32, index: i as u32 }
    };
    (0..place.len() * EACH).map(start).collect()
}
