//! `traces`: what use leaves lying on a surface, such as crumbs, drops, lint.
//!
//! Nobody puts it there, so nothing takes note of it: it is in the picture and
//! in the light, but things stand, fall and flow as if it were not there, and
//! come to lie on top of it or half beside it, as they do in life. What is
//! `clean` has none, nor has scenery, which nobody uses.

use crate::group::{Group, Piece, Solid};
use em_base::{v3, Aabb, Xf, V3};
use em_scene::Slot;
use std::f32::consts::TAU;

/// The statement: `traces 30 breadcrumb on top`.
pub(crate) const TRACES: &str = "traces";

/// About as many fall in one place, most of them within this many cm of each
/// other and a few much farther.
const HANDFUL: usize = 5;
const CLOSE: f32 = 2.4;
/// Such places crowd around the middle of a table, where things are used: two
/// thirds of them lie within one and a half times this share of its width.
const MIDDLE: f32 = 0.2;
/// How far below the highest level of the surface they still lie on it, cm.
const LEVEL: f32 = 1.0;
/// Crumbs lie half under a thing. What is longer than this, cm, would stick
/// into it, unless that is as large as furniture.
const LONG: f32 = 1.5;
const HANDY: f32 = 60.0;

/// Lay `parts` on top of `base`, crowded within `radius` around its middle or
/// the `spot` counted from there.
pub(crate) fn left_on(base: &Solid, parts: Vec<Group>, radius: Option<f32>, spot: Option<(f32, f32)>, rnd: &mut impl FnMut() -> f32) -> Group {
    let (size, high) = (base.bounds.size(), base.bounds.hi.y);
    let (dx, dz) = spot.unwrap_or_default();
    let m = base.middle() + v3(dx, 0.0, dz);
    let radius = radius.unwrap_or(if spot.is_some() { CLOSE } else { MIDDLE * size.x.min(size.z) });
    let mut out = Group::default();
    let mut place = (0.0, 0.0);
    for (i, mut g) in parts.into_iter().enumerate() {
        // A few tries: a place may lie beyond the edge or over a gap.
        let lies = (0..30).find_map(|attempt| {
            let mut away = |reach: f32| (reach * (-2.0 * rnd().max(1e-6).ln()).sqrt(), TAU * rnd());
            if i % HANDFUL == 0 || attempt > 9 {
                let (r, a) = away(radius);
                place = (m.x + r * a.cos(), m.z + r * a.sin());
            }
            let (r, a) = away(CLOSE);
            let (x, z) = (place.0 + r * r / CLOSE * a.cos(), place.1 + r * r / CLOSE * a.sin());
            base.top_at(x, z).filter(|y| high - y < LEVEL).map(|y| v3(x, y, z))
        });
        let Some(p) = lies else { continue };
        g.transform(&(Xf::translate(p) * Xf::rotate(V3::Y, TAU * rnd())));
        g.pieces.iter_mut().for_each(|p| p.slight = true);
        out.append(&g, i as u64);
    }
    out
}

/// Wipe away what cannot be under the things that stand there: one would see it
/// through a glass, it would come out at the top of a sheet of paper, and a
/// leaf would stick into a lemon.
pub(crate) fn wiped(g: &mut Group) {
    if !g.pieces.iter().any(|p| p.slight) {
        return;
    }
    let bounds = |p: &Piece| p.shape.bounds().transformed(&p.xf);
    let clear = |p: &Piece| p.mats.iter().any(|m| m.mat.drives(Slot::Clear));
    let others: Vec<(Aabb, bool)> = g.pieces.iter().filter(|p| !p.slight).map(|p| (bounds(p), clear(p))).collect();
    g.pieces.retain(|p| {
        if !p.slight {
            return true;
        }
        let b = bounds(p);
        let (c, high) = (b.center(), b.size().y);
        let over = |o: &Aabb| (o.lo.x..o.hi.x).contains(&c.x) && (o.lo.z..o.hi.z).contains(&c.z) && (o.lo.y - b.lo.y).abs() < high;
        let long = b.size().max_comp() > LONG;
        let into = |o: &Aabb| {
            let meets = |k: usize| o.lo[k] < b.hi[k] && b.lo[k] < o.hi[k];
            long && o.size().max_comp() < HANDY && o.hi.y > b.lo.y + LEVEL && (0..3).all(meets)
        };
        !others.iter().any(|(o, clear)| into(o) || over(o) && (*clear || o.size().y < 1.5 * high))
    });
}
