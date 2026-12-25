//! Light from outside the scene: a physically based sky and its sampling.
//!
//! The sky follows Hillaire 2020: Rayleigh, Mie and ozone in a spherical
//! atmosphere, single scattering integrated along the view ray and all higher
//! orders folded into a small table. It is baked to a latitude-longitude map.

use em_base::{color, par, v3, Image, V3};
use em_scene::Sky;
use std::f32::consts::{PI, TAU};

/// Kilometres.
const GROUND: f32 = 6360.0;
const TOP: f32 = 6460.0;
/// Illuminance of the sun above the atmosphere, lux.
const SUN_LUX: f32 = 128_000.0;
/// Angular radius of the sun, radians.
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

struct Atmosphere {
    haze: f32,
    ground: V3,
}

struct Local {
    rayleigh: V3,
    mie: V3,
    extinct: V3,
}

impl Atmosphere {
    fn at(&self, alt: f32) -> Local {
        let r = (-alt / 8.0).exp();
        let m = (-alt / 1.2).exp() * self.haze;
        let o = (1.0 - (alt - 25.0).abs() / 15.0).max(0.0);
        let rayleigh = v3(5.802e-3, 13.558e-3, 33.1e-3) * r;
        let mie = V3::splat(3.996e-3 * m);
        let absorb = v3(0.650e-3, 1.881e-3, 0.085e-3) * o + V3::splat(0.444e-3 * m);
        Local { rayleigh, mie, extinct: rayleigh + mie + absorb }
    }

    /// Distance to the top of the atmosphere, or to the ground if hit first.
    fn exit(r: f32, mu: f32) -> (f32, bool) {
        let b = r * mu;
        let g = b * b - r * r + GROUND * GROUND;
        if mu < 0.0 && g > 0.0 {
            return ((-b - g.sqrt()).max(0.0), true);
        }
        (-b + (b * b - r * r + TOP * TOP).max(0.0).sqrt(), false)
    }

    fn transmittance(&self, r: f32, mu: f32) -> V3 {
        let (len, hit) = Atmosphere::exit(r, mu);
        if hit {
            return V3::ZERO;
        }
        let n = 40;
        let mut tau = V3::ZERO;
        for i in 0..n {
            let t = (i as f32 + 0.5) / n as f32 * len;
            let alt = (r * r + t * t + 2.0 * r * mu * t).sqrt() - GROUND;
            tau += self.at(alt).extinct * (len / n as f32);
        }
        tau.map(|t| (-t).exp())
    }
}

/// Bilinear table over altitude and sun cosine.
struct Lut {
    n: usize,
    v: Vec<V3>,
}

impl Lut {
    fn build(n: usize, f: impl Fn(f32, f32) -> V3 + Sync) -> Lut {
        let v = par::map(n * n, |i| {
            let (a, m) = ((i / n) as f32 / (n - 1) as f32, (i % n) as f32 / (n - 1) as f32);
            f(GROUND + 0.001 + a * a * (TOP - GROUND - 0.01), warp(m))
        });
        Lut { n, v }
    }
    fn get(&self, r: f32, mu: f32) -> V3 {
        let k = (self.n - 1) as f32;
        let a = ((r - GROUND) / (TOP - GROUND)).clamp(0.0, 1.0).sqrt() * k;
        let m = unwarp(mu) * k;
        let (i, j) = ((a as usize).min(self.n - 2), (m as usize).min(self.n - 2));
        let (fa, fm) = (a - i as f32, m - j as f32);
        let g = |i: usize, j: usize| self.v[i * self.n + j];
        g(i, j).mix(g(i, j + 1), fm).mix(g(i + 1, j).mix(g(i + 1, j + 1), fm), fa)
    }
}

// Spend table resolution near the horizon.
fn warp(m: f32) -> f32 {
    let s = m * 2.0 - 1.0;
    s * s.abs()
}
fn unwarp(mu: f32) -> f32 {
    (mu.abs().sqrt().copysign(mu) + 1.0) * 0.5
}

fn phase_rayleigh(c: f32) -> f32 {
    3.0 / (16.0 * PI) * (1.0 + c * c)
}
fn phase_mie(c: f32) -> f32 {
    let g = 0.8f32;
    let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
    k * (1.0 + c * c) / (1.0 + g * g - 2.0 * g * c).powf(1.5)
}

/// Sky radiance map, plus the sun's illuminance (lux) at the ground.
pub fn bake_sky(sky: &Sky, w: usize, h: usize) -> (Image<V3>, V3) {
    let atm = Atmosphere { haze: sky.haze.max(0.0), ground: sky.ground };
    let sun_color = color::blackbody(5800.0) * SUN_LUX;
    let trans = Lut::build(64, |r, mu| atm.transmittance(r, mu));
    let sun = sky.sun.norm();

    // Second and higher orders: isotropic light field at each altitude, with
    // the infinite series summed as 1 / (1 - f).
    let multi = Lut::build(24, |r, mu_s| {
        let (mut l2, mut fms) = (V3::ZERO, V3::ZERO);
        let dirs = 64;
        for k in 0..dirs {
            let z = 1.0 - 2.0 * (k as f32 + 0.5) / dirs as f32;
            let phi = k as f32 * 2.399_963;
            let s = (1.0 - z * z).sqrt();
            let d = v3(s * phi.cos(), z, s * phi.sin());
            let ls = v3((1.0 - mu_s * mu_s).max(0.0).sqrt(), mu_s, 0.0);
            let (len, hit) = Atmosphere::exit(r, d.y);
            let n = 20;
            let dt = len / n as f32;
            let mut t = V3::ONE;
            let mut p = v3(0.0, r, 0.0) + d * (dt * 0.5);
            for _ in 0..n {
                let rr = p.len();
                let m = atm.at(rr - GROUND);
                let sc = m.rayleigh + m.mie;
                let step = m.extinct.map(|e| (-e * dt).exp());
                let gain = t * sc * (V3::ONE - step) / m.extinct.max(V3::splat(1e-9));
                l2 += gain * trans.get(rr, p.dot(ls) / rr) * (1.0 / (4.0 * PI));
                fms += gain;
                t = t * step;
                p += d * dt;
            }
            if hit {
                let q = v3(0.0, r, 0.0) + d * len;
                let mu = q.dot(ls) / q.len();
                l2 += t * trans.get(GROUND + 0.001, mu) * atm.ground * (mu.max(0.0) / PI);
            }
        }
        let k = 1.0 / dirs as f32;
        (l2 * k) / (V3::ONE - (fms * k).min(V3::splat(0.99)))
    });

    let eye = GROUND + 0.2;
    let radiance = |d: V3| -> V3 {
        let (len, hit) = Atmosphere::exit(eye, d.y);
        let n = 40;
        let c = d.dot(sun);
        let (pr, pm) = (phase_rayleigh(c), phase_mie(c));
        let mut sum = V3::ZERO;
        let mut t = V3::ONE;
        let mut prev = 0.0;
        for i in 0..n {
            // Finer steps close to the eye, where the air is dense.
            let e = ((i + 1) as f32 / n as f32).powi(2) * len;
            let dt = e - prev;
            let p = v3(0.0, eye, 0.0) + d * (prev + dt * 0.5);
            prev = e;
            let r = p.len();
            let m = atm.at(r - GROUND);
            let mu_s = p.dot(sun) / r;
            let lit = trans.get(r, mu_s);
            let src = (m.rayleigh * pr + m.mie * pm) * lit + (m.rayleigh + m.mie) * multi.get(r, mu_s);
            let step = m.extinct.map(|e| (-e * dt).exp());
            sum += t * src * (V3::ONE - step) / m.extinct.max(V3::splat(1e-9));
            t = t * step;
        }
        if hit {
            let mu = sun.y.max(0.0);
            let lit = trans.get(GROUND + 0.001, sun.y) * (mu / PI) + multi.get(GROUND + 0.001, sun.y);
            sum += t * atm.ground * lit;
        }
        sum * sun_color
    };

    let clear = par::map(h, |y| {
        (0..w)
            .map(|x| radiance(uv_to_dir((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)))
            .collect::<Vec<_>>()
    });
    let mut img = Image { w, h, px: clear.concat() };
    let direct = trans.get(eye, sun.y) * sun_color * if sun.y > -0.01 { 1.0 } else { 0.0 };

    if sky.overcast > 0.0 {
        // CIE overcast dome carrying the same total light, thinned by cloud.
        let up: f32 = (0..h / 2)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                let v = (y as f32 + 0.5) / h as f32 * PI;
                img.at(x, y).luma() * v.sin() * v.cos() * 2.0 * PI * PI / (w * h) as f32
            })
            .sum::<f32>()
            + direct.luma() * sun.y.max(0.0);
        let zenith = up * 0.35 / (PI * 7.0 / 9.0);
        for y in 0..h {
            let c = ((y as f32 + 0.5) / h as f32 * PI).cos();
            let l = if c > 0.0 { zenith * (1.0 + 2.0 * c) / 3.0 } else { zenith * 0.77 * sky.ground.luma() };
            for x in 0..w {
                let p = &mut img.px[y * w + x];
                *p = p.mix(v3(0.97, 1.0, 1.05) * l, sky.overcast);
            }
        }
    }
    (img, direct * (1.0 - sky.overcast).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_sky_is_blue_and_plausibly_bright() {
        let sky = Sky { sun: v3(0.5, 0.8, 0.0).norm(), haze: 1.0, overcast: 0.0, ground: V3::splat(0.2) };
        let (m, sun) = bake_sky(&sky, 64, 32);
        let zenith = m.at(10, 2);
        assert!(zenith.z > 2.0 * zenith.x, "{zenith:?}");
        assert!(zenith.luma() > 1500.0 && zenith.luma() < 9000.0, "{}", zenith.luma());
        assert!(sun.luma() > 80_000.0 && sun.luma() < 115_000.0, "{}", sun.luma());
        let low = Sky { sun: v3(1.0, 0.03, 0.0).norm(), ..sky };
        let (_, sun) = bake_sky(&low, 64, 32);
        assert!(sun.x > 3.0 * sun.z && sun.luma() < 20_000.0, "{sun:?}");
    }

    #[test]
    fn sampling_density_integrates_to_one_and_matches() {
        let sky = Sky { sun: v3(0.5, 0.3, 0.2).norm(), haze: 2.0, overcast: 0.0, ground: V3::splat(0.2) };
        let e = EnvMap::new(bake_sky(&sky, 64, 32).0);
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
