//! Looks that only see whether things that rush by are there. Eight rays of a
//! pixel go at once, and nothing else is asked of them: along an outline that is
//! smeared or out of focus it takes many to tell how much of a pixel is covered,
//! and hardly any of the work of a path.

use super::{seed, Errand, Record, Span, Tracer, BATCH};
use crate::camera;
use crate::frame::Settings;
use crate::lens::Lens;
use crate::prepare::Prepared;
use crate::rush::{Cast, Told};
use em_base::sampler::Sampler8;
use em_base::{Fx8, Ix8, Mx8, LANES};
use em_geo::{Hit, Rays};
use em_scene::Slot;
use std::array::from_fn;

/// Let samples of the pixels `[x0, y0, w, h]` tell `to` a record what they
/// touch: for each, those from one number up to another that `range` says.
pub fn touch_tile(r: &Prepared, set: &Settings, [x0, y0, w, h]: [usize; 4], to: &mut Record, range: impl Fn(usize, usize) -> (u32, u32)) {
    let (cam, world) = (&r.scene.camera, &r.matter.world);
    let lens = Lens::new(cam);
    let there = |h: &Hit| r.rush.has(h.item);
    let holes = |h: &Hit| r.matter.materials[r.matter.material_at(h) as usize].drives(Slot::Opacity);
    // Where a thing may be cut out, only its material can tell.
    let mut unsure = vec![];
    for px in 0..w * h {
        let (x, y) = (x0 + px % w, y0 + px / w);
        let (first, total) = range(x, y);
        for first in (first..total).step_by(LANES) {
            let count = (total - first).min(LANES as u32);
            let q = Sampler8 { seed: Ix8::splat(seed(set, x, y) as i32), index: Ix8::from_array(from_fn(|l| first as i32 + l as i32)) };
            let rays = camera::rays(cam, &lens, set.w, set.h, (Fx8::splat(x as f32), Fx8::splat(y as f32)), &q);
            let all = Rays { o: rays.o, d: rays.d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) };
            let hits = r.view.look_together(Cast::Rush, world, all.only(Mx8::first(count as usize)), rays.s);
            let hits = &hits[..count as usize];
            if hits.iter().any(|h| there(h) && holes(h)) {
                unsure.push(Span { pixel: px as u32, x, y, first, count });
                continue;
            }
            for (l, h) in hits.iter().enumerate() {
                let told = if there(h) {
                    let at = rays.o.lane(l) + rays.d.lane(l) * h.t;
                    r.rush.told(&r.scene.items[h.item as usize], world.items[h.item as usize].inv_at(rays.s.lane(l)).point(at))
                } else {
                    Told::other(h.t, r.rush.away(x, y))
                };
                to.tell(px, &told, rays.weight.lane(l));
            }
        }
    }
    let mut tracer = Tracer { cast: Cast::Rush, ..Tracer::new(r, set, Errand::Glance) };
    for some in unsure.chunks(BATCH / LANES) {
        let p = tracer.batch(some);
        (0..p.own).for_each(|i| to.tell(p.pixel[i] as usize, &p.told[i], p.weight[i]));
    }
}
