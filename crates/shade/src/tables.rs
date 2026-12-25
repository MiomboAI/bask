//! Precomputed directional albedo of the microfacet interface.
//!
//! Used to keep layered materials energy conserving and to return the light
//! lost to multiple scattering between microfacets.

use crate::bsdf::{ggx_g1, ggx_g2, ggx_sample};
use em_base::{Fx8, Ix8, V3x8};
use std::sync::OnceLock;

const N: usize = 32;

pub struct Tables {
    /// Split-sum terms: albedo for normal reflectance F0 is `F0 * a + b`.
    a: Vec<f32>,
    b: Vec<f32>,
}

impl Tables {
    pub fn get() -> &'static Tables {
        static T: OnceLock<Tables> = OnceLock::new();
        T.get_or_init(Tables::build)
    }

    fn build() -> Tables {
        let (mut a, mut b) = (vec![0.0; N * N], vec![0.0; N * N]);
        const SAMPLES: usize = 256; // groups of 8
        for r in 0..N {
            let alpha = Fx8::splat((r as f32 / (N - 1) as f32).powi(2).max(1e-3));
            for m in 0..N {
                let mu = (m as f32 / (N - 1) as f32).max(0.01);
                let wo = V3x8::new(Fx8::splat((1.0 - mu * mu).sqrt()), Fx8::zero(), Fx8::splat(mu));
                let (mut sa, mut sb) = (0.0, 0.0);
                for k in 0..SAMPLES {
                    let i = Ix8::from_array(std::array::from_fn(|l| (k * 8 + l) as i32));
                    let u = (i.to_float() + 0.5) / (SAMPLES * 8) as f32;
                    let v = i.reverse_bits().shr::<8>().to_float() / 16_777_216.0;
                    let h = ggx_sample(wo, alpha, alpha, u, v);
                    let c = wo.dot(h).max(Fx8::zero());
                    let wi = wo.reflect(h);
                    let up = wi.z.gt(Fx8::zero());
                    let w = ggx_g2(wo, wi, alpha, alpha) / ggx_g1(wo, alpha, alpha);
                    let w = up.select(w, Fx8::zero());
                    let f = c.inv().sq().sq() * c.inv();
                    sa += (w * f.inv()).sum();
                    sb += (w * f).sum();
                }
                a[r * N + m] = sa / (SAMPLES * 8) as f32;
                b[r * N + m] = sb / (SAMPLES * 8) as f32;
            }
        }
        Tables { a, b }
    }

    /// Split-sum terms at cosine `mu` and perceptual roughness `rough`.
    #[inline(always)]
    pub fn lookup(&self, mu: Fx8, rough: Fx8) -> (Fx8, Fx8) {
        let k = (N - 1) as f32;
        let (x, y) = (mu.saturate() * k, rough.saturate() * k);
        let (x0, y0) = (x.min(Fx8::splat(k - 1.0)).floor(), y.min(Fx8::splat(k - 1.0)).floor());
        let (fx, fy) = (x - x0, y - y0);
        let i = y0.to_int() * Ix8::splat(N as i32) + x0.to_int();
        let f = |t: &[f32]| {
            let g = |d: i32| Fx8::gather(t, i + Ix8::splat(d));
            fy.mix(fx.mix(g(0), g(1)), fx.mix(g(N as i32), g(N as i32 + 1)))
        };
        (f(&self.a), f(&self.b))
    }
}
