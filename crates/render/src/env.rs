//! Light from outside the scene and how it is sampled.

use em_base::{par, v3, Image, V3};
use std::f32::consts::{PI, TAU};

/// Angular radius of the sun and the moon, radians.
pub const SUN_ANGLE: f32 = 0.004_65;

/// Light from all around as a picture that can be looked up and sampled.
pub struct EnvMap {
    pub map: Image<V3>,
    /// Row and per-row column cumulative distributions, each ending at 1.
    rows: Vec<f32>,
    cols: Vec<f32>,
    /// Mean radiance luminance over the sphere, as far as it is sampled.
    pub mean: f32,
    /// Set when the picture shows things at a finite distance.
    near: Option<Near>,
}

/// Where a picture was taken, and how far from there each texel lies.
pub struct Near {
    pub center: V3,
    pub dist: Vec<f32>,
}

pub fn dir_to_uv(d: V3) -> (f32, f32) {
    (d.x.atan2(-d.z) / TAU + 0.5, d.y.clamp(-1.0, 1.0).acos() / PI)
}

pub fn uv_to_dir(u: f32, v: f32) -> V3 {
    let (st, ct) = (v * PI).sin_cos();
    let (sp, cp) = ((u - 0.5) * TAU).sin_cos();
    v3(sp * st, ct, -cp * st)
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
        let mut rows = vec![0.0; h + 1];
        let mut cols = vec![0.0; (w + 1) * h];
        let mut total = 0.0;
        for y in 0..h {
            let a = texel_angle(y, w, h);
            let c = &mut cols[y * (w + 1)..][..w + 1];
            for x in 0..w {
                c[x + 1] = c[x] + (map.at(x, y).luma() * share(x, y)).max(1e-6) * a;
            }
            let sum = c[w];
            c.iter_mut().for_each(|v| *v /= sum);
            rows[y + 1] = rows[y] + sum;
            total += sum;
        }
        rows.iter_mut().for_each(|v| *v /= total);
        EnvMap { map, rows, cols, mean: total / (4.0 * PI), near: None }
    }

    /// Radiance arriving at `p` from direction `d`.
    pub fn radiance(&self, p: V3, d: V3) -> V3 {
        let (u, v) = dir_to_uv(self.near.as_ref().map_or(d, |n| n.seen(p, d, self.map.w, self.map.h)));
        let (x, y) = (u * self.map.w as f32 - 0.5, v * self.map.h as f32 - 0.5);
        // Wrap horizontally, clamp vertically.
        let w = self.map.w as i32;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |i: i32, j: i32| self.map.at((x0 as i32 + i).rem_euclid(w) as usize, (y0 as i32 + j).clamp(0, self.map.h as i32 - 1) as usize);
        at(0, 0).mix(at(1, 0), fx).mix(at(0, 1).mix(at(1, 1), fx), fy)
    }

    /// Direction chosen in proportion to brightness, and its solid-angle pdf.
    pub fn sample(&self, u: f32, v: f32) -> (V3, f32) {
        let (y, fy) = invert(&self.rows, v);
        let c = &self.cols[y * (self.map.w + 1)..][..self.map.w + 1];
        let (x, fx) = invert(c, u);
        let d = uv_to_dir((x as f32 + fx) / self.map.w as f32, (y as f32 + fy) / self.map.h as f32);
        (d, self.pdf(d))
    }

    pub fn pdf(&self, d: V3) -> f32 {
        let (u, v) = dir_to_uv(d);
        let (w, h) = (self.map.w, self.map.h);
        let x = ((u * w as f32) as usize).min(w - 1);
        let y = ((v * h as f32) as usize).min(h - 1);
        let c = &self.cols[y * (w + 1)..];
        let p = (c[x + 1] - c[x]) * (self.rows[y + 1] - self.rows[y]) * (w * h) as f32;
        p / (2.0 * PI * PI * (v * PI).sin().max(1e-4))
    }
}

impl Near {
    /// Direction from the centre to what a ray from `p` along `d` meets.
    ///
    /// The ray is cut with the sphere on which the texel in question lies,
    /// which names a new texel, and so on; the offset of `p` is small against
    /// the distances, so this settles within a few steps.
    fn seen(&self, p: V3, d: V3, w: usize, h: usize) -> V3 {
        let o = p - self.center;
        let b = o.dot(d);
        let miss2 = o.len2() - b * b;
        let mut q = d;
        for _ in 0..3 {
            let (u, v) = dir_to_uv(q);
            let (x, y) = (((u * w as f32) as usize).min(w - 1), ((v * h as f32) as usize).min(h - 1));
            let r = self.dist[y * w + x];
            q = (o + d * ((r * r - miss2).max(0.0).sqrt() - b)).norm();
        }
        q
    }
}

/// Bin and fractional position where a cumulative table reaches `u`.
fn invert(cdf: &[f32], u: f32) -> (usize, f32) {
    let i = cdf.partition_point(|&c| c <= u).clamp(1, cdf.len() - 1) - 1;
    (i, ((u - cdf[i]) / (cdf[i + 1] - cdf[i]).max(1e-12)).clamp(0.0, 1.0))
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
        // Mean of 1/pdf over samples is the sphere's solid angle.
        let mut s = 0.0;
        let n = 20_000;
        for i in 0..n {
            let (u, v) = ((i as f32 + 0.5) / n as f32, (i as u32).reverse_bits() as f32 / 4_294_967_296.0);
            let (_, p) = e.sample(u, v);
            s += 1.0 / p;
        }
        assert!((s / n as f32 - 4.0 * PI).abs() < 0.3, "{}", s / n as f32);
    }
}
