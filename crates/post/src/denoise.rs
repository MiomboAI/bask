//! Noise filtering guided by the noise-free features of a frame.
//!
//! First version: an edge-stopping a-trous wavelet filter on each light
//! component separately. Body light is divided by albedo first, so texture
//! is never blurred.

use em_base::{par, V3};
use em_render::Frame;

/// Filtered radiance of a frame.
pub fn denoise(f: &Frame) -> Vec<V3> {
    let safe = |a: V3| a.map(|c| c.max(0.02));
    let irr: Vec<V3> = f.diffuse.iter().zip(&f.albedo).map(|(d, a)| *d / safe(*a)).collect();
    let var: Vec<f32> = f.var_diffuse.iter().zip(&f.albedo).map(|(v, a)| v / safe(*a).luma().powi(2)).collect();
    let d = atrous(f, irr, var, 5, 1.0);
    let g = atrous(f, f.glossy.clone(), f.var_glossy.clone(), 4, 0.35);
    d.iter().zip(&f.albedo).zip(&g).map(|((d, a), g)| *d * safe(*a) + *g).collect()
}

fn atrous(f: &Frame, mut c: Vec<V3>, mut var: Vec<f32>, levels: u32, albedo_free: f32) -> Vec<V3> {
    let (w, h) = (f.w as isize, f.h as isize);
    const K: [f32; 3] = [3.0 / 8.0, 1.0 / 4.0, 1.0 / 16.0];
    for level in 0..levels {
        let step = 1isize << level;
        // Smoothed variance: a single estimate is itself noisy.
        let sv: Vec<f32> = blur3(&var, f.w, f.h);
        let rows = par::map(f.h, |y| {
            let mut out = Vec::with_capacity(f.w);
            for x in 0..f.w {
                let i = y * f.w + x;
                let (cp, np, zp) = (c[i], f.normal[i], f.depth[i]);
                let lp = cp.luma();
                let sigma = 1.0 / (2.6 * sv[i].max(0.0).sqrt() + 1e-3 * lp + 1e-9);
                let (mut s, mut sv_out, mut sw) = (cp * K[0] * K[0], var[i] * (K[0] * K[0]).powi(2), K[0] * K[0]);
                for dy in -2isize..=2 {
                    for dx in -2isize..=2 {
                        let (qx, qy) = (x as isize + dx * step, y as isize + dy * step);
                        if (dx == 0 && dy == 0) || qx < 0 || qy < 0 || qx >= w || qy >= h {
                            continue;
                        }
                        let q = (qy * w + qx) as usize;
                        let n = np.dot(f.normal[q]).clamp(0.0, 1.0).powi(48);
                        let dist = ((dx * dx + dy * dy) as f32).sqrt() * step as f32;
                        let z = (zp - f.depth[q]).abs() / (zp * 0.004 * dist + 1e-3);
                        let l = (lp - c[q].luma()).abs() * sigma;
                        let a = (f.albedo[i] - f.albedo[q]).len() * (1.0 - albedo_free) * 12.0;
                        let k = K[dx.unsigned_abs()] * K[dy.unsigned_abs()] * n * (-z - l - a).exp();
                        s += c[q] * k;
                        sv_out += var[q] * k * k;
                        sw += k;
                    }
                }
                out.push((s / sw, sv_out / (sw * sw)));
            }
            out
        });
        for (i, (nc, nv)) in rows.into_iter().flatten().enumerate() {
            c[i] = nc;
            var[i] = nv;
        }
    }
    c
}

fn blur3(v: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0; v.len()];
    par::chunks_mut(&mut out, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (mut s, mut n) = (0.0, 0.0);
            for (dy, ky) in [(-1isize, 1.0), (0, 2.0), (1, 1.0)] {
                for (dx, kx) in [(-1isize, 1.0), (0, 2.0), (1, 1.0)] {
                    let (qx, qy) = (x as isize + dx, y as isize + dy);
                    if qx >= 0 && qy >= 0 && qx < w as isize && qy < h as isize {
                        s += v[qy as usize * w + qx as usize] * kx * ky;
                        n += kx * ky;
                    }
                }
            }
            *o = s / n;
        }
    });
    out
}
