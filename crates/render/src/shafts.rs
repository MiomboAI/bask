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
use em_base::{Fx8, Mx8, V3x8, LANES, V3};
use em_geo::World;
use em_scene::Camera;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering};

/// Half the width of the finest picture, cm, and how much wider the next is.
const NEAREST: f32 = 200.0;
const WIDER: f32 = 3.0;
const PICTURES: i32 = 5;
/// Texels along each side of a picture.
const SIDE: usize = 512;
/// Of a texel that nobody has asked for.
const UNKNOWN: u32 = u32::MAX;

struct Picture {
    /// First column and row, counted from the origin of the world, and size of
    /// a texel.
    first: (f32, f32),
    cell: f32,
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
    pictures: Vec<Picture>,
    lot: u32,
}

impl Shafts {
    /// `lot` decides which part of the sun each texel looks from. A texel
    /// belongs to its place in the world, wherever the lens is: then what is
    /// wrong with a shaft stays wrong in the same way from picture to picture,
    /// instead of flickering.
    pub fn new((dir, lux): (V3, V3), camera: &Camera, world: &World, lot: u32) -> Shafts {
        let (a, b) = dir.basis();
        let eye = &camera.xf[0];
        let picture = |k: i32| {
            let half = NEAREST * em_base::power(WIDER, k);
            let cell = 2.0 * half / SIDE as f32;
            // What is behind the lens does not show.
            let c = eye.o - eye.z.norm() * (0.8 * half);
            let first = |axis: V3| (c.dot(axis) / cell).floor() - (SIDE / 2) as f32;
            Picture { first: (first(a), first(b)), cell, roof: (0..SIDE * SIDE).map(|_| AtomicU32::new(UNKNOWN)).collect() }
        };
        let top = world.bounds().corners().iter().map(|q| q.dot(dir)).fold(f32::MIN, f32::max) + 1.0;
        Shafts { a, b, dir, lux, lens: eye.o.dot(dir), top, pictures: (0..PICTURES).map(picture).collect(), lot }
    }

    /// Height of the topmost thing in texel `at` of picture `k`. Most texels
    /// are never asked for, so each is looked at when it is.
    fn roof(&self, world: &World, k: usize, at: usize) -> f32 {
        let q = &self.pictures[k];
        let known = q.roof[at].load(Ordering::Relaxed);
        if known != UNKNOWN {
            return f32::from_bits(known);
        }
        let (x, y) = (q.first.0 + (at % SIDE) as f32, q.first.1 + (at / SIDE) as f32);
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
        for (k, q) in self.pictures.iter().enumerate() {
            let (i, j) = (x / q.cell - q.first.0 + u - 0.5, y / q.cell - q.first.1 + v - 0.5);
            let inside = |k: Fx8| k.ge(Fx8::zero()) & k.lt(Fx8::splat(SIDE as f32));
            let here = inside(i) & inside(j) & !known;
            if here.any() {
                let at = cells(i, j, SIDE, SIDE);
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
}
