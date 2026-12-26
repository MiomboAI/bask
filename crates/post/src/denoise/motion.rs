//! Where the surfaces that one frame shows lie in another.

use super::plate::Plate;
use em_base::{par, Fx8, V3x8, Xf, Xf8};
use em_render::Projection;
use std::collections::HashMap;

/// Marks a pixel whose surface the other frame does not show.
pub const LOST: u32 = u32::MAX;

/// For every pixel of the layers `k` of `f` the nearest pixel of those of
/// `other`, or `LOST`. Whole pixels are taken because their noise stays
/// independent and nothing is blurred.
pub fn follow(f: &Plate, other: &Plate, k: usize) -> Vec<u32> {
    let seen = &f.layers[k];
    let (w, h) = (seen.w, seen.h);
    let ids: HashMap<u64, Xf> = other.items.iter().copied().collect();
    // Every item, here and there. The sky is given by far points.
    let pairs: Vec<Option<(Xf, Xf)>> = f.items.iter().map(|(id, here)| ids.get(id).map(|there| (*here, *there))).collect();
    let (sky, gone) = (Some((Xf::ID, Xf::ID)), (Xf::ID, Xf::ID));
    let pair = |i: usize| *pairs.get(seen.item[i] as usize).unwrap_or(&sky);
    let (here, there) = (Projection::new(&f.camera, w, h), Projection::new(&other.camera, w, h));
    let (width, height) = (Fx8::splat(w as f32), Fx8::splat(h as f32));
    // Eight pixels of a row from `x` on, the last one again beyond its end.
    let find = |x: usize, y: usize| -> [u32; 8] {
        let at: [usize; 8] = std::array::from_fn(|l| y * w + (x + l).min(w - 1));
        let ways = at.map(pair);
        let p = V3x8::from_lanes(|l| seen.pos[at[l]]);
        let to = ways.each_ref().map(|k| k.as_ref().unwrap_or(&gone));
        let (seen_a, ax, ay) = here.eight(Xf8::load(to.map(|k| &k.0)).point(p));
        let (seen_b, bx, by) = there.eight(Xf8::load(to.map(|k| &k.1)).point(p));
        let qx = (bx - ax).round() + Fx8::from_array(at.map(|i| (i % w) as f32));
        let qy = (by - ay).round() + y as f32;
        let zero = Fx8::zero();
        let there = (seen_a & seen_b & qx.ge(zero) & qy.ge(zero) & qx.lt(width) & qy.lt(height)).bits();
        let (qx, qy) = (qx.to_array(), qy.to_array());
        std::array::from_fn(|l| if there >> l & 1 != 0 && ways[l].is_some() { qy[l] as u32 * w as u32 + qx[l] as u32 } else { LOST })
    };
    let row = |y: usize| (0..w).step_by(8).flat_map(|x| find(x, y)).take(w).collect::<Vec<_>>();
    par::map(h, row).concat()
}
