//! What a meter has to know of a sketch: a picture of few pixels in which the
//! light of bodies, of their gloss and of the air is kept apart.

use super::places::{Colours, Pair, Places, Shown, STEP};
use super::smooth::Sites;
use crate::frame::{Frame, Overlay};
use crate::prepare::Prepared;
use em_base::{V3x8, LANES};

/// About how wide that is.
const WIDE: usize = 160;

/// It from places and their colours, and from the `discs` that lie over a picture so many
/// pixels wide.
pub fn small(r: &Prepared, places: &Places, colours: &Colours, (discs, wide): (&[Overlay], usize)) -> Frame {
    let g = places.g;
    let side = g.w.div_ceil(WIDE);
    let mut f = Frame::for_meter(g.w.div_ceil(side), g.h.div_ceil(side));
    f.camera = r.scene.camera.clone();
    f.item.fill(u32::MAX);
    let mut count = vec![0.0; f.w * f.h];
    for (y, x) in (0..g.h).flat_map(|y| (0..g.w).step_by(LANES).map(move |x| (y, x))) {
        let at = x as isize;
        let site = Sites::of(places.sites.along(at, y));
        let some = site.some();
        let (stuff, light) = (Pair::of(places.stuff.along(at, y)), Pair::of(places.light.along(at, y)));
        let s = Shown::of(places.shown.along(at, y));
        let [r, g_, b, ..] = colours.of.along(at, y);
        let all = V3x8::new(r, g_, b);
        let body = V3x8::select(some, (stuff.body * light.body + s.matte * s.share).min(all), V3x8::zero());
        // The sun in smooth surfaces is no light of theirs, to this as to a traced picture.
        let shine = V3x8::select(some, ((s.sun - s.matte) * (s.share * s.shines)).min(all - body), all);
        let gloss = V3x8::select(some, all - body - shine, V3x8::zero());
        let [body, gloss, air, albedo, p] = [body, gloss, shine, V3x8::select(some, stuff.body, V3x8::zero()), site.p].map(V3x8::to_lanes);
        let item = site.item.to_array();
        for l in 0..LANES.min(g.w - x) {
            let k = y / side * f.w + (x + l) / side;
            f.lit[0].light.mean[k] += body[l];
            f.lit[1].light.mean[k] += gloss[l];
            f.air.light.mean[k] += air[l];
            f.guides.body[k] += albedo[l];
            count[k] += 1.0;
            if item[l] >= 0.0 {
                (f.item[k], f.pos[k]) = (item[l] as u32, p[l]);
            }
        }
    }
    for (k, n) in count.into_iter().enumerate() {
        let [body, gloss] = &mut f.lit;
        for v in [&mut body.light.mean[k], &mut gloss.light.mean[k], &mut f.air.light.mean[k], &mut f.guides.body[k]] {
            *v = *v / n;
        }
    }
    if !discs.is_empty() {
        let step = side * STEP;
        let there = |k: usize| ((k / f.w * step + step / 2).min(discs.len() / wide - 1)) * wide + (k % f.w * step + step / 2).min(wide - 1);
        f.overlay = (0..f.w * f.h).map(|k| discs[there(k)]).collect();
    }
    f
}
