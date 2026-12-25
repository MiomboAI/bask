//! Where sunshine can reach.
//!
//! Indoors the sun is a hundred times stronger than everything else and yet
//! almost nowhere to be seen. Choosing lights by strength alone would spend
//! nearly all samples on asking after it in vain. But its rays are parallel:
//! one picture of the scene as the sun sees it settles the matter in advance.

use crate::env::SUN_ANGLE;
use crate::table::cells;
use em_base::{par, Fx8, Mx8, V3x8, V3};
use em_geo::{Hit, Placed, Ray, World};

/// Texels along each side of the picture.
const SIDE: usize = 256;
/// Half of the most it covers, cm. Texels must be finer than walls are thick,
/// or the inside of a wall passes for the outside; what lies beyond the reach
/// of a room is mostly in the open anyway.
const REACH: f32 = 450.0;

/// The scene as seen from the sun.
pub struct Sunshine {
    /// Across the rays, and towards the sun.
    a: V3,
    b: V3,
    dir: V3,
    /// Corner of the picture and size of a texel.
    lo: (f32, f32),
    cell: f32,
    /// Height towards the sun up to which a column is surely in the shade.
    shade: Vec<f32>,
}

impl Sunshine {
    /// Look at `world`, and at `more` around it, from the direction `dir`. Of
    /// a wide scene only the part around `eye` is covered.
    pub fn new(dir: V3, eye: V3, world: &World, more: &[&World]) -> Sunshine {
        let (a, b) = dir.basis();
        let bounds = world.bounds();
        let all = bounds.size().len() * 0.5 + 1.0;
        let (c, half) = if all < REACH { (bounds.center(), all) } else { (eye, REACH) };
        let lo = (c.dot(a) - half, c.dot(b) - half);
        let cell = 2.0 * half / SIDE as f32;
        let top = more.iter().fold(bounds, |b, w| b.union(&w.bounds()));
        let high = top.corners().iter().map(|p| p.dot(dir)).fold(f32::MIN, f32::max) + 1.0;
        let roofs = par::map(SIDE, |y| {
            let column = |x: usize| {
                let (x, y) = (lo.0 + (x as f32 + 0.5) * cell, lo.1 + (y as f32 + 0.5) * cell);
                let o = a * x + b * y + dir * high;
                more.iter().chain([&world]).map(|w| high - first_blocker(w, o, -dir, keeps_still)).fold(f32::MIN, f32::max)
            };
            (0..SIDE).map(column).collect::<Vec<_>>()
        })
        .concat();
        // Light also reaches a little under the edge of every roof, the more
        // the higher the roof, because the sun is a disc.
        let low = bounds.corners().iter().map(|p| p.dot(dir)).fold(f32::MAX, f32::min);
        let soft = roofs.iter().fold(0.0, |s: f32, r| s.max(r - low)) * SUN_ANGLE;
        let reach = 1 + ((soft / cell).ceil() as usize).min(SIDE / 8);
        Sunshine { a, b, dir, lo, cell, shade: lowest(&lowest(&roofs, reach), reach) }
    }

    /// May some of the sun be seen from `p`? A no is certain.
    #[inline]
    pub fn may_reach(&self, p: V3x8) -> Mx8 {
        let along = |a: V3| p.dot(V3x8::splat(a));
        let (x, y) = ((along(self.a) - self.lo.0) / self.cell, (along(self.b) - self.lo.1) / self.cell);
        let inside = |k: Fx8| k.ge(Fx8::zero()) & k.lt(Fx8::splat(SIDE as f32));
        let shade = Fx8::load_at(&self.shade, &cells(x, y, SIDE, SIDE));
        !(inside(x) & inside(y)) | (along(self.dir) + self.cell).ge(shade)
    }
}

fn keeps_still(i: &Placed) -> bool {
    !i.moves() && i.shape.mesh.motion.is_empty()
}

/// Distance to the first thing that casts a shadow, of those that `count`.
pub fn first_blocker(w: &World, o: V3, d: V3, count: impl Fn(&Placed) -> bool) -> f32 {
    let mut ray = Ray { o, d, tmin: 0.0, tmax: f32::INFINITY };
    loop {
        let h = w.hit(ray, 0.0);
        if h.item == Hit::NONE {
            return f32::INFINITY;
        }
        let i = &w.items[h.item as usize];
        if !i.no_shadow && count(i) {
            return h.t;
        }
        ray.tmin = h.t * 1.000_01 + 1e-3;
    }
}

/// Smallest value within `r` along the rows, transposed; twice makes a square.
fn lowest(v: &[f32], r: usize) -> Vec<f32> {
    let at = |i: usize| {
        let (x, y) = (i / SIDE, i % SIDE);
        let row = &v[y * SIDE..][..SIDE];
        row[x.saturating_sub(r)..(x + r + 1).min(SIDE)].iter().copied().fold(f32::INFINITY, f32::min)
    };
    (0..SIDE * SIDE).map(at).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash::Rng, v3, Xf};
    use em_geo::{shapes, Shape};
    use std::sync::Arc;

    /// Wherever the sun is in fact visible the map says it may be, and most of
    /// the shade is known as such.
    #[test]
    fn shade_is_never_claimed_where_the_sun_shines() {
        let ball = Arc::new(Shape::new(shapes::sphere(10.0, 32)));
        let floor = Arc::new(Shape::new(shapes::plane(100.0, 100.0)));
        let at = |s: &Arc<Shape>, p: V3| Placed::new(s.clone(), Xf::translate(p), Xf::translate(p));
        let near = World::new(vec![at(&floor, V3::ZERO), at(&ball, v3(5.0, 12.0, 0.0))]);
        let roof = Arc::new(Shape::new(shapes::rounded_box(v3(120.0, 2.0, 60.0), 0.0, 1)));
        let far = World::new(vec![at(&roof, v3(40.0, 150.0, 20.0))]);
        let dir = v3(0.4, 0.8, 0.1).norm();
        let map = Sunshine::new(dir, V3::ZERO, &near, &[&far]);
        let mut r = Rng::new(2);
        let (mut dark, mut known) = (0, 0);
        for _ in 0..20_000 {
            let p = v3(r.range(-50.0, 50.0), r.range(0.1, 40.0), r.range(-50.0, 50.0));
            let (x, y) = dir.basis();
            let open = (0..5).any(|k| {
                let k = k as f32 * 1.3;
                let d = (dir + (x * k.sin() + y * k.cos()) * SUN_ANGLE * (k / 5.2)).norm();
                let ray = Ray { o: p, d, tmin: 1e-3, tmax: f32::INFINITY };
                !near.blocked(ray, 0.0) && !far.blocked(ray, 0.0)
            });
            let may = map.may_reach(V3x8::splat(p)).all();
            assert!(!open || may, "{p:?}");
            dark += !open as u32;
            known += !may as u32;
        }
        assert!(known * 10 > dark * 8, "{known} of {dark}");
    }
}
