//! A picture as a coarse grid of rays, and which of them meet a thing.

use crate::group::Solid;
use em_base::{Aabb, Fx8, Mx8, V3x8, Xf, LANES, V3};
use em_geo::{Rays, Sight};
use em_scene::Camera;

/// One ray from the camera through the middle of every cell of a picture.
pub(crate) struct Grid {
    pub w: usize,
    pub h: usize,
    pub eye: V3,
    /// Where the eye is put, and how wide half of the picture is at unit distance.
    place: Xf,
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
        Grid { w, h, eye: m.o, place: *m, half: cam.half_width(), ways }
    }

    /// For every ray whether it meets a thing.
    pub fn met(&self, thing: &Solid) -> Vec<bool> {
        if thing.is_rough() {
            // Nothing else needs an index of it.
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

    /// The rays that meet a thing, whatever else may be in their way: their
    /// numbers, and how far it is.
    pub fn meet<'a>(&'a self, solid: &'a Solid) -> impl Iterator<Item = (usize, f32)> + 'a {
        let each = move |b: usize| {
            let far = solid.cast_together(self.bundle(b));
            (0..LANES).filter(move |&l| far[l] < f32::INFINITY).map(move |l| (b * LANES + l, far[l]))
        };
        (0..self.bundles()).flat_map(each).filter(|(k, _)| crosses(&solid.bounds, self.eye, self.way(*k)))
    }
}

/// Does the way from `o` along `d` lead through a box?
pub(super) fn crosses(b: &Aabb, o: V3, d: V3) -> bool {
    let (mut near, mut far) = (0.0f32, f32::INFINITY);
    for (lo, hi, o, d) in [(b.lo.x, b.hi.x, o.x, d.x), (b.lo.y, b.hi.y, o.y, d.y), (b.lo.z, b.hi.z, o.z, d.z)] {
        let (a, b) = ((lo - o) / d, (hi - o) / d);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    near <= far * 1.0001 + 1e-3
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
    }
}
