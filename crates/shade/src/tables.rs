//! Precomputed directional albedo of the microfacet interface and the fuzz.
//!
//! Used to keep layered materials energy conserving and to return the light
//! lost to multiple scattering between microfacets. To work them out takes some
//! 20 ms of a processor, longer than many a small picture, so they come with the
//! program; `tables.bin` is written by the test at the end when asked to.

#[cfg(test)]
use crate::{fresnel, fuzz, microfacet as facet};
use em_base::{Fx8, Ix8};
#[cfg(test)]
use em_base::{par, sampler, V3x8};
use std::sync::OnceLock;

const N: usize = 32;

/// Grid of the rough-glass table: cosine, roughness, and the logarithm of the
/// index ratio from leaving diamond-like glass to entering it.
const G: usize = 16;
const LAYERS: usize = 9;
const LN_ETA: f32 = 0.64;

pub struct Tables {
    /// Split-sum terms: albedo for normal reflectance F0 is `F0 * a + b`.
    a: Vec<f32>,
    b: Vec<f32>,
    /// Light that leaves a rough clear boundary after one interaction.
    clear: Vec<f32>,
    fuzz: Vec<f32>,
}

/// Stratified points for lanes of sample group `k` out of `n`.
#[cfg(test)]
fn points(k: usize, n: usize) -> (Fx8, Fx8) {
    let i = Ix8::from_array(std::array::from_fn(|l| (k * 8 + l) as i32));
    ((i.to_float() + 0.5) / (n * 8) as f32, i.reverse_bits().shr::<8>().to_float() / 16_777_216.0)
}

#[cfg(test)]
fn view(mu: f32) -> V3x8 {
    V3x8::new(Fx8::splat((1.0 - mu * mu).sqrt()), Fx8::zero(), Fx8::splat(mu))
}

impl Tables {
    pub fn get() -> &'static Tables {
        static T: OnceLock<Tables> = OnceLock::new();
        T.get_or_init(|| Tables::read(include_bytes!("tables.bin")))
    }

    /// From the bytes of all numbers, one table after the other.
    fn read(bytes: &[u8]) -> Tables {
        let mut all = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let mut next = |n: usize| all.by_ref().take(n).collect();
        Tables { a: next(N * N), b: next(N * N), clear: next(G * G * LAYERS), fuzz: next(N) }
    }

    #[cfg(test)]
    fn build() -> Tables {
        let rows = par::map(N, metal_row);
        let (a, b) = rows.into_iter().fold((vec![], vec![]), |(mut a, mut b), (ra, rb)| {
            a.extend(ra);
            b.extend(rb);
            (a, b)
        });
        let clear = par::map(G * LAYERS, |k| clear_row(k / G, k % G)).concat();
        let fuzz = par::map(N, |m| {
            const SAMPLES: usize = 512;
            let wo = view((m as f32 / (N - 1) as f32).max(0.01));
            let sum: f32 = (0..SAMPLES)
                .map(|k| {
                    let (u, v) = points(k, SAMPLES);
                    fuzz::eval(wo, sampler::cone(u, v, Fx8::zero())).sum()
                })
                .sum();
            sum * std::f32::consts::TAU / (SAMPLES * 8) as f32
        });
        Tables { a, b, clear, fuzz }
    }

    /// Split-sum terms at cosine `mu` and perceptual roughness `rough`.
    #[inline(always)]
    pub fn interface(&self, mu: Fx8, rough: Fx8) -> (Fx8, Fx8) {
        let at = Cell::new(mu, rough, N, 0);
        (at.read(&self.a), at.read(&self.b))
    }

    /// Share of light that leaves a rough clear boundary, reflected or
    /// refracted, without hitting a second facet.
    #[inline(always)]
    pub fn clear(&self, mu: Fx8, rough: Fx8, eta: Fx8) -> Fx8 {
        let z = ((eta.ln() / LN_ETA + 1.0) * 0.5).saturate() * (LAYERS - 1) as f32;
        let z0 = z.min(Fx8::splat((LAYERS - 2) as f32)).floor();
        let near = Cell::new(mu, rough, G, 0).shifted(z0.to_int() * Ix8::splat((G * G) as i32));
        let far = near.shifted(Ix8::splat((G * G) as i32));
        (z - z0).mix(near.read(&self.clear), far.read(&self.clear))
    }

    /// Albedo of a white layer of fuzz.
    #[inline(always)]
    pub fn fuzz(&self, mu: Fx8) -> Fx8 {
        let x = mu.saturate() * (N - 1) as f32;
        let x0 = x.min(Fx8::splat((N - 2) as f32)).floor();
        let i = x0.to_int();
        (x - x0).mix(Fx8::gather(&self.fuzz, i), Fx8::gather(&self.fuzz, i + Ix8::splat(1)))
    }
}

/// Position in a square table with rows of roughness and columns of cosine.
#[derive(Copy, Clone)]
struct Cell {
    i: Ix8,
    fx: Fx8,
    fy: Fx8,
    n: i32,
}

impl Cell {
    #[inline(always)]
    fn new(mu: Fx8, rough: Fx8, n: usize, first: i32) -> Cell {
        let k = (n - 1) as f32;
        let (x, y) = (mu.saturate() * k, rough.saturate() * k);
        let (x0, y0) = (x.min(Fx8::splat(k - 1.0)).floor(), y.min(Fx8::splat(k - 1.0)).floor());
        let i = y0.to_int() * Ix8::splat(n as i32) + x0.to_int() + Ix8::splat(first);
        Cell { i, fx: x - x0, fy: y - y0, n: n as i32 }
    }
    #[inline(always)]
    fn shifted(self, by: Ix8) -> Cell {
        Cell { i: self.i + by, ..self }
    }
    #[inline(always)]
    fn read(&self, t: &[f32]) -> Fx8 {
        let g = |d: i32| Fx8::gather(t, self.i + Ix8::splat(d));
        self.fy.mix(self.fx.mix(g(0), g(1)), self.fx.mix(g(self.n), g(self.n + 1)))
    }
}

/// Width of the facets in row `r` of `n`.
#[cfg(test)]
fn alpha(r: usize, n: usize) -> Fx8 {
    Fx8::splat((r as f32 / (n - 1) as f32).powi(2).max(1e-3))
}

#[cfg(test)]
fn metal_row(r: usize) -> (Vec<f32>, Vec<f32>) {
    const SAMPLES: usize = 256;
    let alpha = alpha(r, N);
    (0..N)
        .map(|m| {
            let wo = view((m as f32 / (N - 1) as f32).max(0.01));
            let (mut sa, mut sb) = (0.0, 0.0);
            for k in 0..SAMPLES {
                let (u, v) = points(k, SAMPLES);
                let h = facet::sample(wo, alpha, alpha, u, v);
                let c = wo.dot(h).max(Fx8::zero());
                let wi = wo.reflect(h);
                let w = facet::g2(wo, wi, alpha, alpha) / facet::g1(wo, alpha, alpha);
                let w = wi.z.gt(Fx8::zero()).select(w, Fx8::zero());
                let f = c.inv().sq().sq() * c.inv();
                sa += (w * f.inv()).sum();
                sb += (w * f).sum();
            }
            (sa / (SAMPLES * 8) as f32, sb / (SAMPLES * 8) as f32)
        })
        .unzip()
}

#[cfg(test)]
fn clear_row(layer: usize, r: usize) -> Vec<f32> {
    const SAMPLES: usize = 96;
    let eta = Fx8::splat(((layer as f32 / (LAYERS - 1) as f32 * 2.0 - 1.0) * LN_ETA).exp());
    let alpha = alpha(r, G);
    (0..G)
        .map(|m| {
            let wo = view((m as f32 / (G - 1) as f32).max(0.02));
            let sum: f32 = (0..SAMPLES)
                .map(|k| {
                    let (u, v) = points(k, SAMPLES);
                    let h = facet::sample(wo, alpha, alpha, u, v);
                    let c = wo.dot(h).max(Fx8::zero());
                    let f = fresnel::dielectric(c, eta);
                    let (up, down) = (wo.reflect(h), facet::refract(wo, h, c, eta));
                    let seen = |w: V3x8| facet::g2(wo, V3x8::new(w.x, w.y, w.z.abs()), alpha, alpha);
                    let back = up.z.gt(Fx8::zero()).select(f * seen(up), Fx8::zero());
                    let on = down.z.lt(Fx8::zero()).select(f.inv() * seen(down), Fx8::zero());
                    ((back + on) / facet::g1(wo, alpha, alpha)).sum()
                })
                .sum();
            (sum / (SAMPLES * 8) as f32).max(0.05)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What comes with the program is what working it out gives. After a change of
    /// the lobes, `EM_WRITE_TABLES=1 cargo test -p em-shade` writes it anew.
    #[test]
    fn the_tables_that_are_kept_are_right() {
        let new = Tables::build();
        let of = |t: &Tables| [&t.a[..], &t.b[..], &t.clear[..], &t.fuzz[..]].concat();
        if std::env::var_os("EM_WRITE_TABLES").is_some() {
            let bytes: Vec<u8> = of(&new).iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/tables.bin"), bytes).unwrap();
            return;
        }
        let (new, kept) = (of(&new), of(Tables::get()));
        assert_eq!(new.len(), kept.len());
        assert!(new.iter().zip(&kept).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
