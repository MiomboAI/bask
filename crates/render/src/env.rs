//! Light from outside the scene and how it is sampled.

use em_base::{par, v3, Image, V3};
use std::f32::consts::{PI, TAU};

/// Angular radius of the sun and the moon, radians.
pub const SUN_ANGLE: f32 = 0.004_65;

pub struct EnvMap {
    pub map: Image<V3>,
    /// Row and per-row column cumulative distributions, each ending at 1.
    rows: Vec<f32>,
    cols: Vec<f32>,
    /// Mean radiance luminance over the sphere.
    pub mean: f32,
}

pub fn dir_to_uv(d: V3) -> (f32, f32) {
    (d.x.atan2(-d.z) / TAU + 0.5, d.y.clamp(-1.0, 1.0).acos() / PI)
}

pub fn uv_to_dir(u: f32, v: f32) -> V3 {
    let (st, ct) = (v * PI).sin_cos();
    let (sp, cp) = ((u - 0.5) * TAU).sin_cos();
    v3(sp * st, ct, -cp * st)
}

impl EnvMap {
    /// Map of a function of direction.
    pub fn paint(w: usize, h: usize, f: impl Fn(V3) -> V3 + Sync) -> EnvMap {
        let at = |x: usize, y: usize| f(uv_to_dir((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32));
        let rows = par::map(h, |y| (0..w).map(|x| at(x, y)).collect::<Vec<_>>());
        EnvMap::new(Image { w, h, px: rows.concat() })
    }

    pub fn new(map: Image<V3>) -> EnvMap {
        let (w, h) = (map.w, map.h);
        let mut rows = vec![0.0; h + 1];
        let mut cols = vec![0.0; (w + 1) * h];
        let mut total = 0.0;
        for y in 0..h {
            let s = ((y as f32 + 0.5) / h as f32 * PI).sin();
            let c = &mut cols[y * (w + 1)..][..w + 1];
            for x in 0..w {
                c[x + 1] = c[x] + map.at(x, y).luma().max(1e-6) * s;
            }
            let sum = c[w];
            c.iter_mut().for_each(|v| *v /= sum);
            rows[y + 1] = rows[y] + sum;
            total += sum;
        }
        rows.iter_mut().for_each(|v| *v /= total);
        // Integral over the sphere / 4 pi; each texel covers 2 pi^2 sin / (w h).
        let mean = total * PI / (2.0 * (w * h) as f32);
        EnvMap { map, rows, cols, mean }
    }

    pub fn radiance(&self, d: V3) -> V3 {
        let (u, v) = dir_to_uv(d);
        let (x, y) = (u * self.map.w as f32 - 0.5, v * self.map.h as f32);
        // Wrap horizontally, clamp vertically.
        let w = self.map.w as i32;
        let (x0, y0) = (x.floor(), (y - 0.5).floor());
        let (fx, fy) = (x - x0, y - 0.5 - y0);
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

/// Bin and fractional position where a cumulative table reaches `u`.
fn invert(cdf: &[f32], u: f32) -> (usize, f32) {
    let i = cdf.partition_point(|&c| c <= u).clamp(1, cdf.len() - 1) - 1;
    (i, ((u - cdf[i]) / (cdf[i + 1] - cdf[i]).max(1e-12)).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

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
