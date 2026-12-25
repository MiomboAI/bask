//! Light from outside the scene and how it is sampled.

use crate::table::{Grid, Table};
use em_base::{par, v3, Fx8, Image, V3};
use std::f32::consts::{PI, TAU};

/// Angular radius of the sun and the moon, radians.
pub const SUN_ANGLE: f32 = 0.004_65;

/// Cells along each side of the coarse picture, a few degrees each.
const COARSE: usize = 64;

/// Light from all around as a picture that can be looked up and sampled.
pub struct EnvMap {
    pub map: Image<V3>,
    table: Table,
    /// Mean radiance over the sphere, as far as it is sampled.
    pub mean: V3,
    /// Set when the picture shows things at a finite distance.
    near: Option<Near>,
    /// Directions worth a look.
    looks: Grid<Look>,
    /// The picture in few cells, spread over an octahedron.
    coarse: Grid<V3>,
}

/// A direction in which to look for light.
#[derive(Clone, Copy)]
pub struct Look {
    pub d: V3,
    /// Solid-angle density of such looks.
    pub pdf: f32,
    /// Light from there, as seen from the place where the picture was taken.
    pub light: V3,
}

/// Where a picture was taken, and how far from there each texel lies.
pub struct Near {
    pub center: V3,
    pub dist: Vec<f32>,
}

pub fn dir_to_uv(d: V3) -> (f32, f32) {
    // The vector versions of these functions take a third of the time.
    let [x, y, z] = d.to_array().map(Fx8::splat);
    ((x.atan2(-z) / TAU + 0.5).lane(0), (y.clamp(-1.0, 1.0).acos() / PI).lane(0))
}

pub fn uv_to_dir(u: f32, v: f32) -> V3 {
    let (st, ct) = (v * PI).sin_cos();
    let (sp, cp) = ((u - 0.5) * TAU).sin_cos();
    v3(sp * st, ct, -cp * st)
}

/// Place of direction `d` on an octahedron that is unfolded to the unit square.
fn fold(d: V3) -> (f32, f32) {
    let s = 1.0 / (d.x.abs() + d.y.abs() + d.z.abs());
    let (x, z) = (d.x * s, d.z * s);
    let (x, z) = if d.y >= 0.0 { (x, z) } else { ((1.0 - z.abs()).copysign(x), (1.0 - x.abs()).copysign(z)) };
    (x * 0.5 + 0.5, z * 0.5 + 0.5)
}

/// Inverse of `fold`.
fn unfold(u: f32, v: f32) -> V3 {
    let (x, z) = (2.0 * u - 1.0, 2.0 * v - 1.0);
    let y = 1.0 - x.abs() - z.abs();
    if y >= 0.0 { v3(x, y, z) } else { v3((1.0 - z.abs()).copysign(x), y, (1.0 - x.abs()).copysign(z)) }.norm()
}

/// Direction of the centre of texel `(x, y)`.
pub fn texel_dir(x: usize, y: usize, w: usize, h: usize) -> V3 {
    uv_to_dir((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)
}

/// Solid angle of a texel in row `y`.
pub fn texel_angle(y: usize, w: usize, h: usize) -> f32 {
    2.0 * PI * PI / (w * h) as f32 * ((y as f32 + 0.5) / h as f32 * PI).sin()
}

impl EnvMap {
    /// Map of a function of direction.
    pub fn paint(w: usize, h: usize, f: impl Fn(V3) -> V3 + Sync) -> EnvMap {
        let at = |x: usize, y: usize| f(uv_to_dir((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32));
        let rows = par::map(h, |y| (0..w).map(|x| at(x, y)).collect::<Vec<_>>());
        EnvMap::new(Image { w, h, px: rows.concat() })
    }

    pub fn new(map: Image<V3>) -> EnvMap {
        EnvMap::sampled(map, |_, _| 1.0)
    }

    /// A picture taken from a point among the things it shows.
    pub fn around(map: Image<V3>, near: Near, share: impl Fn(usize, usize) -> f32) -> EnvMap {
        EnvMap { near: Some(near), ..EnvMap::sampled(map, share) }
    }

    /// `share` scales how often a texel is sampled relative to its brightness.
    fn sampled(map: Image<V3>, share: impl Fn(usize, usize) -> f32) -> EnvMap {
        let (w, h) = (map.w, map.h);
        let light = |x, y| (map.at(x, y).luma() * share(x, y)).max(1e-6) * texel_angle(y, w, h);
        let table = Table::new(w, h, light);
        let mean = |y: usize| (0..w).fold(V3::ZERO, |s, x| s + map.at(x, y) * share(x, y)) * (texel_angle(y, w, h) / (4.0 * PI));
        let mean = (0..h).fold(V3::ZERO, |s, y| s + mean(y));
        // A spot that is dark in the picture may still be bright from nearby.
        let least = mean * 0.01;
        let looks = Grid::new((w / 2).clamp(32, 256), |u, v| {
            let (u, v) = table.sample(u, v);
            let d = uv_to_dir(u, v);
            Look { d, pdf: density(&table, d), light: texel(&map, d).max(least) }
        });
        let coarse = Grid::new(COARSE, |u, v| texel(&map, unfold(u, v)).max(least));
        EnvMap { mean, map, table, near: None, looks, coarse }
    }

    /// Looks different from different places.
    pub fn is_near(&self) -> bool {
        self.near.is_some()
    }

    /// Radiance arriving at `p` from direction `d`.
    pub fn radiance(&self, p: V3, d: V3) -> V3 {
        texel(&self.map, self.near.as_ref().map_or(d, |n| n.seen(p, d, self.map.w, self.map.h)))
    }

    /// Roughly the radiance from direction `d`, never quite dark. Takes a
    /// tenth of the time that `radiance` does.
    #[inline(always)]
    pub fn glance(&self, d: V3) -> V3 {
        let (u, v) = fold(d);
        *self.coarse.at(u, v)
    }

    /// How far it is from `p` along `d` to what the picture shows there.
    pub fn distance(&self, p: V3, d: V3) -> f32 {
        self.near.as_ref().map_or(f32::INFINITY, |n| n.distance(p, d, self.map.w, self.map.h))
    }

    /// A direction chosen in proportion to brightness.
    #[inline(always)]
    pub fn sample(&self, u: f32, v: f32) -> Look {
        *self.looks.at(u, v)
    }

    /// Solid-angle density of `sample` in direction `d`.
    pub fn pdf(&self, d: V3) -> f32 {
        density(&self.table, d)
    }
}

/// A picture of all directions seen in direction `d`, smooth between texels.
fn texel(map: &Image<V3>, d: V3) -> V3 {
    let (u, v) = dir_to_uv(d);
    let (x, y) = (u * map.w as f32 - 0.5, v * map.h as f32 - 0.5);
    // Wrap horizontally, clamp vertically.
    let w = map.w as i32;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |i: i32, j: i32| map.at((x0 as i32 + i).rem_euclid(w) as usize, (y0 as i32 + j).clamp(0, map.h as i32 - 1) as usize);
    at(0, 0).mix(at(1, 0), fx).mix(at(0, 1).mix(at(1, 1), fx), fy)
}

/// Solid-angle density of directions drawn from a table of texel weights.
fn density(table: &Table, d: V3) -> f32 {
    let (u, v) = dir_to_uv(d);
    table.density(u, v) / (2.0 * PI * PI * (d.x * d.x + d.z * d.z).sqrt().max(1e-4))
}

impl Near {
    /// Direction from the centre to what a ray from `p` along `d` meets.
    fn seen(&self, p: V3, d: V3, w: usize, h: usize) -> V3 {
        (p - self.center + d * self.distance(p, d, w, h)).norm()
    }

    /// Where a ray from `p` along `d` meets what the picture shows.
    ///
    /// The ray is cut with the sphere on which the texel in question lies,
    /// which names a new texel, and so on; the offset of `p` is small against
    /// the distances, so this settles within a few steps.
    fn distance(&self, p: V3, d: V3, w: usize, h: usize) -> f32 {
        let o = p - self.center;
        let b = o.dot(d);
        let miss2 = o.len2() - b * b;
        let mut t = f32::INFINITY;
        for _ in 0..3 {
            let (u, v) = dir_to_uv(if t.is_finite() { (o + d * t).norm() } else { d });
            let (x, y) = (((u * w as f32) as usize).min(w - 1), ((v * h as f32) as usize).min(h - 1));
            let r = self.dist[y * w + x];
            t = (r * r - miss2).max(0.0).sqrt() - b;
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inside a sphere of radius 100 painted with its own direction, any point
    /// must see the paint where its ray really meets the sphere.
    #[test]
    fn pictures_taken_nearby_shift_with_the_viewer() {
        let (w, h) = (256, 128);
        let mut map = Image::new(w, h);
        (0..w * h).for_each(|i| map.px[i] = texel_dir(i % w, i / w, w, h) + V3::ONE);
        let c = v3(5.0, 80.0, -3.0);
        let e = EnvMap::around(map, Near { center: c, dist: vec![100.0; w * h] }, |_, _| 1.0);
        for (p, d) in [(v3(30.0, 60.0, 10.0), v3(0.2, 0.1, -1.0)), (v3(-20.0, 95.0, 25.0), v3(-1.0, -0.4, 0.3))] {
            let (o, d) = (p - c, d.norm());
            let t = -o.dot(d) + (o.dot(d).powi(2) - o.len2() + 1e4).sqrt();
            let want = (o + d * t) / 100.0 + V3::ONE;
            assert!((e.radiance(p, d) - want).len() < 0.02);
            assert!((e.glance(d) - e.radiance(c, d)).len() < 0.05);
        }
    }

    #[test]
    fn sampling_density_integrates_to_one_and_matches() {
        let mut m = Image::new(64, 32);
        for (i, p) in m.px.iter_mut().enumerate() {
            let d = uv_to_dir((i % 64) as f32 / 64.0, (i / 64) as f32 / 32.0);
            *p = V3::splat(1.0 + 60.0 * d.dot(v3(0.6, 0.64, 0.48)).max(0.0).powi(30));
        }
        let e = EnvMap::new(m);
        // Mean of 1/pdf over samples is the sphere's solid angle; that of
        // light/pdf is all the light there is.
        let (mut s, mut light) = (0.0, V3::ZERO);
        let n = 20_000;
        for i in 0..n {
            let (u, v) = ((i as f32 + 0.5) / n as f32, (i as u32).reverse_bits() as f32 / 4_294_967_296.0);
            let l = e.sample(u, v);
            s += 1.0 / l.pdf / n as f32;
            light += l.light / (l.pdf * n as f32);
        }
        assert!((s - 4.0 * PI).abs() < 0.3, "{s}");
        assert!((light.luma() / (e.mean.luma() * 4.0 * PI) - 1.0).abs() < 0.03, "{light:?} {:?}", e.mean);
    }
}
