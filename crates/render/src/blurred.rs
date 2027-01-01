//! Light on what is out of focus, by place.
//!
//! Behind a sharp subject every pixel sees a patch as wide as the blur of the
//! lens there, and its neighbours see nearly the same one. Each of them would
//! need hundreds of paths to find the mean light on it, and find it all over
//! again. So the light is worked out once, for places somewhat smaller than
//! such a patch, all of it: from lamps, sky and other things. A path from the
//! lens that meets one of them reads the answer and ends there, at a fraction
//! of the cost and with hardly any noise. It goes on only for what a smooth
//! interface mirrors.

use crate::bodies::Inside;
use crate::cells::{side, Cell, Cells};
use crate::frame::Settings;
use crate::path::{self, Errand, Store};
use crate::places::{light, scouted, Asked};
use crate::pooled::pooled;
use crate::prepare::Prepared;
use em_base::hash::combine64;
use em_base::V3;

/// Radius of the blur, in pixels, from which on places are shared by enough of
/// them.
pub const LEAST: f32 = 4.0;
/// Edge of a place relative to that radius: a pixel sees a dozen of them.
const EDGE: f32 = 0.5;
/// No place is larger, in cm: seen by way of several curved mirrors or lenses, two
/// pixels may lie farther apart than numbers go.
const LARGEST: f32 = 1e9;
/// Paths of the picture for each scout, up to one scout for each pixel. Beyond
/// that they would find no other places, so each stands for more paths.
const PATHS: usize = 4;
/// Paths that light a place for each scout that came there, and the most: what
/// is out of focus gets as many of them as what is sharp.
const EACH: usize = 4;
const MOST: usize = 64;

#[derive(Default)]
pub struct Blurred {
    cells: Cells<6>,
    any: bool,
}

/// The place for a point `p` with normal `n` on something made of `material`,
/// inside `inside`, where the radius of the blur is `disc`. Random numbers `u`
/// interpolate.
pub fn place(p: V3, n: V3, material: u32, inside: Inside, disc: f32, u: [f32; 3]) -> Cell {
    let base = combine64(side(n).1, material as u64 + 1);
    let owner = if inside == Inside::AIR { base } else { combine64(base, inside.key()) };
    Cell::around(p, n, (disc * EDGE).min(LARGEST), u).of(owner)
}

impl Blurred {
    pub fn new(r: &Prepared, set: &Settings) -> Blurred {
        if set.exact || r.scene.camera.panorama {
            return Blurred::default();
        }
        let wanted = set.paths() / PATHS;
        let scouts = wanted.min(set.w * set.h);
        let each = EACH * wanted.div_ceil(scouts.max(1));
        let asked = scouted(scouts, |which| path::scout(r, set, Store::Blurred, which));
        let places: Vec<&[Asked]> = asked.chunk_by(|a, b| a.cell == b.cell).collect();
        let lit = light(r, set, Errand::Place(Store::Blurred), &places, |a| (a.len() * each).min(MOST));
        let cells = Cells::new(places.len() * 4);
        for (a, [b, g]) in places.iter().zip(pooled(&places, &lit)) {
            cells.get(a[0].cell, |_| [b.x, b.y, b.z, g.x, g.y, g.z]);
        }
        Blurred { any: !places.is_empty(), cells }
    }

    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// Light that body and interface of a place send to the lens, relative to
    /// what they would if it were one from everywhere, if it is known.
    pub fn at(&self, place: Cell) -> Option<[V3; 2]> {
        self.cells.peek(place).map(|[x, y, z, a, b, c]| [V3::new(x, y, z), V3::new(a, b, c)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounced;
    use em_base::v3;

    #[test]
    fn air_places_keep_unmodified_keys_and_separate_media() {
        let (p, n, u) = (v3(1.0, 2.0, 3.0), V3::Y, [0.25, 0.5, 0.75]);
        let water = Inside::AIR.with(7);
        assert_eq!(place(p, n, 3, Inside::AIR, 2.0, u).key(), Cell::around(p, n, (2.0 * EDGE).min(LARGEST), u).of(combine64(side(n).1, 4)).key());
        assert_ne!(place(p, n, 3, Inside::AIR, 2.0, u).key(), place(p, n, 3, water, 2.0, u).key());
        assert_eq!(bounced::place(p, n, Inside::AIR, 1.5, u).key(), Cell::around(p, n, 3.0, u).of(side(n).1).key());
        assert_ne!(bounced::place(p, n, Inside::AIR, 1.5, u).key(), bounced::place(p, n, water, 1.5, u).key());
    }
}
