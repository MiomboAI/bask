//! Where the surfaces that one frame shows lie in another.

use super::plate::Plate;
use em_base::{par, Xf};
use em_render::Projection;
use std::collections::HashMap;

/// Marks a pixel whose surface the other frame does not show.
pub const LOST: u32 = u32::MAX;

/// For every pixel of `f` the nearest pixel of `other`, or `LOST`. Whole
/// pixels are taken because their noise stays independent and nothing is
/// blurred.
pub fn follow(f: &Plate, other: &Plate) -> Vec<u32> {
    let (w, h) = (f.w, f.h);
    let ids: HashMap<u64, Xf> = other.items.iter().copied().collect();
    // Every item, here and there.
    let pairs: Vec<Option<(Xf, Xf)>> = f.items.iter().map(|(id, here)| ids.get(id).map(|there| (*here, *there))).collect();
    let (here, there) = (Projection::new(&f.camera, w, h), Projection::new(&other.camera, w, h));
    let find = |x: usize, y: usize| {
        let i = y * w + x;
        let p = f.pos[i];
        let (a, b) = match pairs.get(f.item[i] as usize) {
            // The sky is given by a far point.
            None => (p, p),
            Some(xf) => xf.map(|(a, b)| (a.point(p), b.point(p)))?,
        };
        let (a, b) = (here.of(a)?, there.of(b)?);
        let (qx, qy) = (x as f32 + (b.0 - a.0).round(), y as f32 + (b.1 - a.1).round());
        let inside = qx >= 0.0 && qy >= 0.0 && qx < w as f32 && qy < h as f32;
        inside.then_some(qy as u32 * w as u32 + qx as u32)
    };
    let rows = par::map(h, |y| (0..w).map(|x| find(x, y).unwrap_or(LOST)).collect::<Vec<_>>());
    rows.concat()
}
