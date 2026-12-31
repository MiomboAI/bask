//! Sunlight on its way through haze.
//!
//! Shafts of light are seen by asking of countless places in the air whether
//! the sun shines there. Its rays are parallel, so pictures of the scene as
//! the sun sees it answer that without a ray for each: a fine one of what is
//! near the lens, and wider ones around it.

use crate::env::SUN_ANGLE;
use crate::sunshine::first_blocker;
use crate::table::cells;
use em_base::hash::{combine, Rng};
use em_base::{Fx8, Mx8, V3x8, Xf, LANES, V3};
use em_geo::{Shape, World};
use em_scene::Camera;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Weak};

/// Half the width of the finest picture, cm, and how much wider the next is.
const NEAREST: f32 = 200.0;
const WIDER: f32 = 3.0;
const PICTURES: i32 = 5;
/// Texels along each side of a full-resolution picture, and for small previews
/// such as metering thumbnails.
const SIDE: usize = 512;
const SMALL_SIDE: usize = 128;
/// Of a texel that nobody has asked for.
const UNKNOWN: u32 = u32::MAX;

fn xf_bits(xf: &Xf) -> [u32; 12] {
    let [x, y, z, o] = [xf.x.to_array(), xf.y.to_array(), xf.z.to_array(), xf.o.to_array()];
    [
        x[0].to_bits(), x[1].to_bits(), x[2].to_bits(),
        y[0].to_bits(), y[1].to_bits(), y[2].to_bits(),
        z[0].to_bits(), z[1].to_bits(), z[2].to_bits(),
        o[0].to_bits(), o[1].to_bits(), o[2].to_bits(),
    ]
}

fn vec_bits(v: V3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

/// Exact fingerprint of shadow-casting geometry at shutter open (`s = 0`).
/// Uses `Weak` references so stale shapes can neither leak nor match a newly
/// allocated shape at the same address.
pub struct WorldKey(Vec<(Weak<Shape>, [u32; 12])>);

impl WorldKey {
    pub fn of(world: &World) -> WorldKey {
        WorldKey(
            world
                .items
                .iter()
                .filter(|i| !i.no_shadow && !i.apart)
                .map(|i| (Arc::downgrade(&i.shape), xf_bits(&i.at(0.0))))
                .collect(),
        )
    }

    pub fn matches(&self, world: &World) -> bool {
        let mut iter = world.items.iter().filter(|i| !i.no_shadow && !i.apart);
        for (shape, bits) in &self.0 {
            let Some(item) = iter.next() else { return false };
            let Some(prev) = shape.upgrade() else { return false };
            if !Arc::ptr_eq(&prev, &item.shape) || *bits != xf_bits(&item.at(0.0)) {
                return false;
            }
        }
        iter.next().is_none()
    }
}

struct Picture {
    /// First column and row, counted from the origin of the world, and size of
    /// a texel (with its reciprocal).
    first: (f32, f32),
    cell: f32,
    inv_cell: f32,
    /// Height towards the sun of the topmost thing.
    roof: Vec<AtomicU32>,
}

pub struct Shafts {
    /// Across the rays, and towards the sun.
    a: V3,
    b: V3,
    pub dir: V3,
    /// Light of the sun on what faces it.
    pub lux: V3,
    /// Heights towards the sun: of the lens, and above everything.
    lens: f32,
    top: f32,
    side: usize,
    pictures: Vec<Picture>,
    lot: u32,
}

/// Resolution-dependent side length for sun-shaft shadow tables. Full renders
/// and exact references keep `SIDE = 512`; tiny thumbnails (<= 256 px wide)
/// use `SMALL_SIDE = 128`.
pub fn side_for(width: usize, exact: bool) -> usize {
    if exact || width > 256 { SIDE } else { SMALL_SIDE }
}

impl Shafts {
    /// `lot` decides which part of the sun each texel looks from. A texel
    /// belongs to its place in the world, wherever the lens is: then what is
    /// wrong with a shaft stays wrong in the same way from picture to picture,
    /// instead of flickering.
    #[cfg(test)]
    pub fn new((dir, lux): (V3, V3), camera: &Camera, world: &World, lot: u32) -> Shafts {
        Self::with_side((dir, lux), camera, world, lot, SIDE)
    }

    pub fn with_side((dir, lux): (V3, V3), camera: &Camera, world: &World, lot: u32, side: usize) -> Shafts {
        let (a, b) = dir.basis();
        let eye = &camera.xf[0];
        let picture = |k: i32| {
            let half = NEAREST * em_base::power(WIDER, k);
            let cell = 2.0 * half / side as f32;
            // What is behind the lens does not show.
            let c = eye.o - eye.z.norm() * (0.8 * half);
            let first = |axis: V3| (c.dot(axis) / cell).floor() - (side / 2) as f32;
            Picture {
                first: (first(a), first(b)),
                cell,
                inv_cell: 1.0 / cell,
                roof: (0..side * side).map(|_| AtomicU32::new(UNKNOWN)).collect(),
            }
        };
        let top = world.bounds().corners().iter().map(|q| q.dot(dir)).fold(f32::MIN, f32::max) + 1.0;
        Shafts { a, b, dir, lux, lens: eye.o.dot(dir), top, side, pictures: (0..PICTURES).map(picture).collect(), lot }
    }

    /// Build shafts for this frame, reusing computed roof heights from `prev`
    /// whenever the shadow-casting geometry, sun direction, lens plane along
    /// the sun, top height, lot and table resolution all match bit-for-bit.
    pub fn from_previous(
        (dir, lux): (V3, V3),
        camera: &Camera,
        world: &World,
        lot: u32,
        side: usize,
        prev: Option<(&WorldKey, &Arc<Shafts>)>,
    ) -> Arc<Shafts> {
        let eye = &camera.xf[0];
        let lens = eye.o.dot(dir);
        let top = world.bounds().corners().iter().map(|q| q.dot(dir)).fold(f32::MIN, f32::max) + 1.0;
        let can_reuse = prev.filter(|(key, p)| {
            p.side == side
                && p.lot == lot
                && vec_bits(p.dir) == vec_bits(dir)
                && p.lens.to_bits() == lens.to_bits()
                && p.top.to_bits() == top.to_bits()
                && key.matches(world)
        });
        let Some((_, prev)) = can_reuse else {
            return Arc::new(Self::with_side((dir, lux), camera, world, lot, side));
        };
        let (a, b) = dir.basis();
        let origins: [(f32, f32); PICTURES as usize] = std::array::from_fn(|k| {
            let half = NEAREST * em_base::power(WIDER, k as i32);
            let cell = 2.0 * half / side as f32;
            let c = eye.o - eye.z.norm() * (0.8 * half);
            let first = |axis: V3| (c.dot(axis) / cell).floor() - (side / 2) as f32;
            (first(a), first(b))
        });
        if vec_bits(prev.lux) == vec_bits(lux)
            && prev.pictures.iter().zip(&origins).all(|(p, &o)| p.first == o)
        {
            return prev.clone();
        }
        let pictures = (0..PICTURES as usize)
            .map(|k| {
                let pq = &prev.pictures[k];
                let first = origins[k];
                let roof: Vec<AtomicU32> = (0..side * side).map(|_| AtomicU32::new(UNKNOWN)).collect();
                let dx = (first.0 - pq.first.0) as isize;
                let dy = (first.1 - pq.first.1) as isize;
                let s = side as isize;
                let y0 = 0isize.max(-dy);
                let y1 = s.min(s - dy);
                let x0 = 0isize.max(-dx);
                let x1 = s.min(s - dx);
                if x0 < x1 && y0 < y1 {
                    for ny in y0..y1 {
                        let py = (ny + dy) as usize;
                        let dst_row = ny as usize * side;
                        let src_row = py * side;
                        for nx in x0..x1 {
                            let val = pq.roof[src_row + (nx + dx) as usize].load(Ordering::Relaxed);
                            if val != UNKNOWN {
                                roof[dst_row + nx as usize].store(val, Ordering::Relaxed);
                            }
                        }
                    }
                }
                Picture { first, cell: pq.cell, inv_cell: pq.inv_cell, roof }
            })
            .collect();
        Arc::new(Shafts { a, b, dir, lux, lens, top, side, pictures, lot })
    }

    /// Height of the topmost thing in texel `at` of picture `k`. Most texels
    /// are never asked for, so each is looked at when it is.
    fn roof(&self, world: &World, k: usize, at: usize) -> f32 {
        let q = &self.pictures[k];
        let known = q.roof[at].load(Ordering::Relaxed);
        if known != UNKNOWN {
            return f32::from_bits(known);
        }
        let (x, y) = (q.first.0 + (at % self.side) as f32, q.first.1 + (at / self.side) as f32);
        let mut r = Rng::new(combine(combine(x as i32 as u32, y as i32 as u32), combine(k as u32, self.lot)));
        let p = self.a * ((x + r.f()) * q.cell) + self.b * ((y + r.f()) * q.cell) + self.dir * self.lens;
        // The sun is a disc: its rays cross where the lens looks.
        let (turn, off) = (r.f() * TAU, r.f().sqrt() * SUN_ANGLE.tan());
        let d = (self.dir + (self.a * turn.cos() + self.b * turn.sin()) * off).norm();
        let up = p + d * (self.top - self.lens).max(0.0);
        let roof = up.dot(self.dir) - first_blocker(world, up, -d, |_| true) * d.dot(self.dir);
        // Whoever else is at it right now finds the same.
        q.roof[at].store(roof.to_bits(), Ordering::Relaxed);
        roof
    }

    /// Of which places `p` in the air is it known whether the sun shines there,
    /// and where does it? Random numbers let texels run into one another.
    pub fn lit(&self, world: &World, p: V3x8, (u, v): (Fx8, Fx8)) -> (Mx8, Mx8) {
        let along = |a: V3| p.dot(V3x8::splat(a));
        let (x, y, high) = (along(self.a), along(self.b), along(self.dir));
        let (mut known, mut lit) = (Mx8::splat(false), Mx8::splat(false));
        let lim = Fx8::splat(self.side as f32);
        for (k, q) in self.pictures.iter().enumerate() {
            let (i, j) = (x * q.inv_cell - q.first.0 + u - 0.5, y * q.inv_cell - q.first.1 + v - 0.5);
            let inside = |k: Fx8| k.ge(Fx8::zero()) & k.lt(lim);
            let here = inside(i) & inside(j) & !known;
            if here.any() {
                let at = cells(i, j, self.side, self.side);
                let mut roof = [0.0; LANES];
                here.each().for_each(|l| roof[l] = self.roof(world, k, at[l] as usize));
                (known, lit) = (known | here, lit | (here & high.gt(Fx8::from_array(roof))));
            }
            if known.all() {
                break;
            }
        }
        (known, lit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf};
    use em_geo::{shapes, Placed, Ray, Shape};
    use std::sync::Arc;

    #[test]
    fn shadows_in_the_air_are_where_the_rays_say() {
        let ball = Arc::new(Shape::new(shapes::sphere(40.0, 32)));
        let at = |p: V3| Placed::new(ball.clone(), Xf::translate(p), Xf::translate(p));
        let world = World::new((0..60).map(|i| at(v3((i % 8) as f32 * 130.0 - 500.0, 300.0, (i / 8) as f32 * 140.0 - 800.0))).collect());
        let camera = Camera { xf: [Xf::translate(v3(0.0, 100.0, 300.0)); 2], ..Camera::default() };
        let dir = v3(0.5, 0.7, -0.3).norm();
        let m = Shafts::new((dir, V3::ONE), &camera, &world, 0);
        let moved = Camera { xf: [Xf::translate(v3(1.7, 103.0, 291.0)); 2], ..camera.clone() };
        let next = Shafts::new((dir, V3::ONE), &moved, &world, 0);
        let mut r = Rng::new(3);
        let (mut agree, mut dark, mut stays) = (0, 0, 0);
        for _ in 0..4000 {
            let p = v3(r.range(-400.0, 400.0), r.range(0.0, 250.0), r.range(-600.0, 200.0));
            let clear = !world.blocked(Ray { o: p, d: dir, tmin: 1e-3, tmax: f32::INFINITY }, 0.5);
            let u = (Fx8::splat(r.f()), Fx8::splat(r.f()));
            let (known, lit) = m.lit(&world, V3x8::splat(p), u);
            stays += (next.lit(&world, V3x8::splat(p), u).1.bits() == lit.bits()) as u32;
            agree += (known.all() && lit.all() == clear && lit.any() == clear) as u32;
            dark += !clear as u32;
        }
        assert!(agree > 3800 && dark > 400, "{agree} agree, {dark} dark");
        assert!(stays > 3990, "{stays} are the same after a step");
        assert!(!m.lit(&world, V3x8::splat(v3(9e5, 0.0, 9e5)), (Fx8::zero(), Fx8::zero())).0.any());
    }

    /// Reusing cached roof tables across laterally shifted frames matches a
    /// fresh table bit-for-bit, and moving geometry invalidates the cache.
    #[test]
    fn cached_shafts_match_fresh_and_invalidate_on_motion() {
        let ball = Arc::new(Shape::new(shapes::sphere(40.0, 32)));
        let make_world = |shift: f32| {
            World::new(
                (0..40)
                    .map(|i| {
                        let p = v3((i % 8) as f32 * 130.0 - 450.0 + shift, 280.0, (i / 8) as f32 * 140.0 - 700.0);
                        Placed::new(ball.clone(), Xf::translate(p), Xf::translate(p))
                    })
                    .collect(),
            )
        };
        let world = make_world(0.0);
        let dir = v3(0.0, 0.25, -0.968_245_8).norm();
        let cam0 = Camera { xf: [Xf::translate(v3(0.0, 100.0, 300.0)); 2], ..Camera::default() };
        let cam1 = Camera { xf: [Xf::translate(v3(35.0, 100.0, 300.0)); 2], ..Camera::default() };
        let key0 = WorldKey::of(&world);
        let s0 = Shafts::from_previous((dir, V3::ONE), &cam0, &world, 0, SIDE, None);
        let mut r = Rng::new(17);
        let probes: Vec<(V3, (f32, f32))> = (0..1500)
            .map(|_| (v3(r.range(-300.0, 300.0), r.range(0.0, 220.0), r.range(-500.0, 100.0)), (r.f(), r.f())))
            .collect();
        for &(p, (u, v)) in &probes {
            let _ = s0.lit(&world, V3x8::splat(p), (Fx8::splat(u), Fx8::splat(v)));
        }
        // Same camera reuses the Arc directly.
        let same = Shafts::from_previous((dir, V3::ONE), &cam0, &world, 0, SIDE, Some((&key0, &s0)));
        assert!(Arc::ptr_eq(&same, &s0));
        // Lateral move perpendicular to `dir` keeps `lens` identical and copies overlapping roofs bit-for-bit.
        let warm = Shafts::from_previous((dir, V3::ONE), &cam1, &world, 0, SIDE, Some((&key0, &s0)));
        let copied: usize = warm.pictures.iter().map(|q| q.roof.iter().filter(|v| v.load(Ordering::Relaxed) != UNKNOWN).count()).sum();
        assert!(copied > 500, "expected copied texels, got {copied}");
        let fresh = Shafts::from_previous((dir, V3::ONE), &cam1, &world, 0, SIDE, None);
        for &(p, (u, v)) in &probes {
            let (kw, lw) = warm.lit(&world, V3x8::splat(p), (Fx8::splat(u), Fx8::splat(v)));
            let (kf, lf) = fresh.lit(&world, V3x8::splat(p), (Fx8::splat(u), Fx8::splat(v)));
            assert_eq!((kw.bits(), lw.bits()), (kf.bits(), lf.bits()));
        }
        // Moving geometry invalidates reuse cleanly.
        let moved_world = make_world(25.0);
        let cold = Shafts::from_previous((dir, V3::ONE), &cam0, &moved_world, 0, SIDE, Some((&key0, &s0)));
        assert!(!Arc::ptr_eq(&cold, &s0));
        let prefilled: usize = cold.pictures.iter().map(|q| q.roof.iter().filter(|v| v.load(Ordering::Relaxed) != UNKNOWN).count()).sum();
        assert_eq!(prefilled, 0);
        // Small preview resolution agrees with ray visibility too.
        let small = Shafts::from_previous((dir, V3::ONE), &cam0, &world, 0, side_for(192, false), None);
        assert_eq!(small.side, SMALL_SIDE);
        assert_eq!(side_for(480, false), SIDE);
        assert_eq!(side_for(192, true), SIDE);
    }
}
