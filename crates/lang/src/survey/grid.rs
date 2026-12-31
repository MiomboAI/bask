//! A picture as a coarse grid of rays, and which of them meet a thing.

use crate::group::{crosses as box_crosses, Solid};
use em_base::{Aabb, Fx8, Mx8, V3x8, Xf, LANES, V3};
use em_geo::{Rays, Sight};
use em_scene::Camera;

/// One ray from the camera through the middle of every cell of a picture.
pub(crate) struct Grid {
    pub w: usize,
    pub h: usize,
    pub eye: V3,
    /// Where the eye is put, its inverse, and how wide half of the picture is at unit distance.
    place: Xf,
    inv: Xf,
    half: f32,
    /// Where they go, row by row from the top left, in bundles of eight.
    ways: Vec<V3x8>,
}

impl Grid {
    pub fn new(cam: &Camera, columns: usize, aspect: f32) -> Grid {
        let (w, h) = (columns, (columns as f32 / aspect) as usize);
        let k = cam.half_width() * 2.0 / w as f32;
        let m = &cam.xf[0];
        let through = |x: f32, y: f32| (m.x * ((x - w as f32 * 0.5) * k) + m.y * ((h as f32 * 0.5 - y) * k) - m.z).norm();
        let way = |k: usize| through((k % w) as f32 + 0.5, (k / w) as f32 + 0.5);
        let ways = (0..(w * h).div_ceil(LANES)).map(|b| V3x8::from_lanes(|l| way(b * LANES + l))).collect();
        Grid { w, h, eye: m.o, place: *m, inv: m.inverse(), half: cam.half_width(), ways }
    }

    /// For every ray whether it meets a thing.
    pub fn met(&self, thing: &Solid) -> Vec<bool> {
        if self.span(&thing.bounds).is_none() {
            return vec![false; self.w * self.h];
        }
        if !thing.has_world() {
            // An outline asks once per object, so finding the cells of each triangle costs
            // far less than building an index for rays.
            let mut sight = Sight::new(&self.place, self.half, self.w, self.h);
            thing.group.solids().for_each(|(p, xf)| sight.add(&p.shape.mesh, &xf));
            return sight.met();
        }
        let mut met = vec![false; self.w * self.h];
        self.meet(thing).for_each(|(k, _)| met[k] = true);
        met
    }

    /// Where ray `k` goes.
    pub fn way(&self, k: usize) -> V3 {
        self.ways[k / LANES].lane(k % LANES)
    }

    pub fn bundles(&self) -> usize {
        self.ways.len()
    }

    /// Bundle `b`: ray `b * LANES` and those after it.
    pub fn bundle(&self, b: usize) -> Rays {
        let all = Rays { o: V3x8::splat(self.eye), d: self.ways[b], tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) };
        all.only(Mx8::first((self.w * self.h - b * LANES).min(LANES)))
    }

    /// The cells of the picture that a box may cover: `(x0..x1, y0..y1)`.
    pub(super) fn span(&self, b: &Aabb) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
        if b.is_empty() {
            return None;
        }
        let inv_k = self.w as f32 / (2.0 * self.half);
        let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut lo_x, mut hi_x, mut lo_y, mut hi_y) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
        for c in b.corners() {
            let q = self.inv.point(c);
            let front = -q.z;
            min_z = min_z.min(front);
            max_z = max_z.max(front);
            if front > 1e-4 {
                let px = (q.x / front) * inv_k + self.w as f32 * 0.5;
                let py = self.h as f32 * 0.5 - (q.y / front) * inv_k;
                lo_x = lo_x.min(px);
                hi_x = hi_x.max(px);
                lo_y = lo_y.min(py);
                hi_y = hi_y.max(py);
            }
        }
        if max_z <= -1e-3 {
            return None;
        }
        if min_z <= 1e-4 {
            return Some((0..self.w, 0..self.h));
        }
        let x0 = (lo_x - 1.0).floor().clamp(0.0, self.w as f32) as usize;
        let x1 = (hi_x + 1.0).ceil().clamp(0.0, self.w as f32) as usize;
        let y0 = (lo_y - 1.0).floor().clamp(0.0, self.h as f32) as usize;
        let y1 = (hi_y + 1.0).ceil().clamp(0.0, self.h as f32) as usize;
        (x0 < x1 && y0 < y1).then_some((x0..x1, y0..y1))
    }

    /// The rays that meet a thing, whatever else may be in their way: their
    /// numbers, and how far it is.
    pub fn meet<'a>(&'a self, solid: &'a Solid) -> impl Iterator<Item = (usize, f32)> + 'a {
        let Some((xs, ys)) = self.span(&solid.bounds) else {
            return vec![].into_iter();
        };
        let mut hits = vec![];
        for y in ys {
            let (start, end) = (y * self.w + xs.start, y * self.w + xs.end);
            for b in start / LANES..=(end - 1) / LANES {
                let mut mask = 0u32;
                for l in 0..LANES {
                    let k = b * LANES + l;
                    if k >= start && k < end && crosses(&solid.bounds, self.eye, self.way(k)) {
                        mask |= 1 << l;
                    }
                }
                if mask == 0 {
                    continue;
                }
                let far = solid.cast_together(self.bundle(b).only(Mx8::from_bits(mask)));
                for l in Mx8::from_bits(mask).each() {
                    if far[l] < f32::INFINITY {
                        hits.push((b * LANES + l, far[l]));
                    }
                }
            }
        }
        hits.into_iter()
    }
}

/// Does the way from `o` along `d` lead through a box?
pub(super) fn crosses(b: &Aabb, o: V3, d: V3) -> bool {
    box_crosses(b, o, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cache, Film};

    /// Eight at a time the rays meet what each of them does by itself, and so do those that
    /// are left over at the end.
    #[test]
    fn a_grid_meets_a_thing_where_its_rays_do() {
        let film = Film::compile("mug at 3\nshot 1s 50mm on mug").unwrap();
        let cam = film.stage(0, Cache::default()).unwrap().scene(0).unwrap().camera;
        let (mug, grid) = (Solid::new(film.things()), Grid::new(&cam, 21, 1.6));
        assert_eq!((grid.w, grid.h, grid.bundles()), (21, 13, 35));
        assert!((grid.way(6 * 21 + 10) + cam.xf[0].z).len() < 1e-5, "straight on in the middle");
        let alone: Vec<(usize, f32)> = (0..grid.w * grid.h).filter_map(|k| Some((k, mug.cast(grid.eye, grid.way(k))?))).collect();
        assert!((15..200).contains(&alone.len()), "{}", alone.len());
        assert_eq!(grid.meet(&mug).collect::<Vec<_>>(), alone);
        // What stands behind or beside the frame meets no ray at all.
        let aside = Solid::new(Film::compile("box 5 at 400,0,0").unwrap().things());
        assert!(grid.span(&aside.bounds).is_none() && grid.meet(&aside).next().is_none());
        let behind = Solid::new(Film::compile("box 5 at 0,0,400").unwrap().things());
        assert!(grid.span(&behind.bounds).is_none() && grid.meet(&behind).next().is_none());
    }
}
