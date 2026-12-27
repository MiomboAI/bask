//! Where the surfaces that one frame shows lie in another.

use super::plane::all;
use super::plate::Plate;
use em_base::{par, Fx8, V3x8, Xf, Xf8};
use em_render::Projection;
use std::array::from_fn;
use std::collections::HashMap;

/// Marks a pixel whose surface the other frame does not show.
pub const LOST: u32 = u32::MAX;

/// How far around a pixel something in front takes it along, and how much
/// nearer than what the pixel shows it has to be.
const EDGE: isize = 1;
const NEARER: f32 = 0.98;
/// Distance of the sky.
const FAR: f32 = 1e9;

/// The surfaces that a frame shows, ready to be looked for in others.
pub struct Seen<'a> {
    f: &'a Plate,
    /// By pixel, the one whose surface it goes with. On the outline of a thing
    /// a pixel shows some of it and some of what lies behind, and its first
    /// surface may be either. But the outline goes with the thing: if it went
    /// with a record that turns behind it, it would be laid over itself awry.
    lead: Vec<usize>,
}

impl<'a> Seen<'a> {
    pub fn new(f: &'a Plate) -> Seen<'a> {
        let (w, h, eye) = (f.w, f.h, f.camera.xf[0].o);
        let far = |i: usize| f.items.get(f.item[i] as usize).map_or(FAR, |(_, xf)| (xf.point(f.pos[i]) - eye).len());
        let far = all(w, h, far);
        let near = |i: usize, n: usize| i.saturating_sub(EDGE as usize)..(i + EDGE as usize + 1).min(n);
        let lead = |i: usize| {
            let around = near(i / w, h).flat_map(|y| near(i % w, w).map(move |x| y * w + x));
            around.fold(i, |best, j| if far[j] < NEARER * far[best] { j } else { best })
        };
        Seen { f, lead: all(w, h, lead) }
    }

    /// For every pixel the nearest one of `other` that shows the same, or
    /// `LOST`. Whole pixels are taken because their noise stays independent and
    /// nothing is blurred.
    pub fn follow(&self, other: &Plate) -> Vec<u32> {
        let Seen { f, lead } = self;
        let (w, h) = (f.w, f.h);
        let ids: HashMap<u64, Xf> = other.items.iter().copied().collect();
        // Every item, here and there. The sky is given by far points.
        let pairs: Vec<Option<(Xf, Xf)>> = f.items.iter().map(|(id, here)| ids.get(id).map(|there| (*here, *there))).collect();
        let (sky, gone) = (Some((Xf::ID, Xf::ID)), (Xf::ID, Xf::ID));
        let pair = |i: usize| *pairs.get(f.item[i] as usize).unwrap_or(&sky);
        let (here, there) = (Projection::new(&f.camera, w, h), Projection::new(&other.camera, w, h));
        let (width, height) = (Fx8::splat(w as f32), Fx8::splat(h as f32));
        // Eight pixels of a row from `x` on, the last one again beyond its end.
        let find = |x: usize, y: usize| -> [u32; 8] {
            let at: [usize; 8] = from_fn(|l| y * w + (x + l).min(w - 1));
            let from = at.map(|i| lead[i]);
            let ways = from.map(pair);
            let p = V3x8::from_lanes(|l| f.pos[from[l]]);
            let to = ways.each_ref().map(|k| k.as_ref().unwrap_or(&gone));
            let (seen_a, ax, ay) = here.eight(Xf8::load(to.map(|k| &k.0)).point(p));
            let (seen_b, bx, by) = there.eight(Xf8::load(to.map(|k| &k.1)).point(p));
            let qx = (bx - ax).round() + Fx8::from_array(at.map(|i| (i % w) as f32));
            let qy = (by - ay).round() + y as f32;
            let zero = Fx8::zero();
            let there = (seen_a & seen_b & qx.ge(zero) & qy.ge(zero) & qx.lt(width) & qy.lt(height)).bits();
            let (qx, qy) = (qx.to_array(), qy.to_array());
            from_fn(|l| if there >> l & 1 != 0 && ways[l].is_some() { qy[l] as u32 * w as u32 + qx[l] as u32 } else { LOST })
        };
        let row = |y: usize| (0..w).step_by(8).flat_map(|x| find(x, y)).take(w).collect::<Vec<_>>();
        par::map(h, row).concat()
    }
}
