//! Exposure metering and white balance, as a careful photographer would set
//! them once per shot.

use em_base::{color, v3, V3};
use em_scene::Look;

/// What the camera is set to: a scale from cd/m^2 to scene-linear values in
/// which 0.18 is mid grey, and per-channel gains.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Exposure {
    pub scale: f32,
    pub balance: V3,
}

/// Meter a picture (any size, noise tolerated) and apply the look's
/// corrections.
pub fn meter(px: &[V3], w: usize, h: usize, look: &Look) -> Exposure {
    let scale = match look.ev100 {
        // Saturation-based speed: the scale puts 18% grey where a meter would.
        Some(ev) => 1.0 / (1.2 * 2f32.powf(ev)),
        None => automatic(px, w, h),
    };
    Exposure { scale: scale * 2f32.powf(look.ev), balance: balance(px, look) }
}

/// Centre-weighted log average, pulled down when highlights would burn.
fn automatic(px: &[V3], w: usize, h: usize) -> f32 {
    let mut lum: Vec<(f32, f32)> = Vec::with_capacity(px.len());
    for (i, p) in px.iter().enumerate() {
        let (x, y) = ((i % w) as f32 / w as f32 - 0.5, (i / w) as f32 / h as f32 - 0.5);
        let l = p.luma();
        if l.is_finite() {
            lum.push((l, (-(x * x + y * y) * 5.0).exp()));
        }
    }
    lum.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f32 = lum.iter().map(|l| l.1).sum();
    if total <= 0.0 {
        return 1.0;
    }
    let at = |q: f32| {
        let mut acc = 0.0;
        for l in &lum {
            acc += l.1;
            if acc >= q * total {
                return l.0;
            }
        }
        lum[lum.len() - 1].0
    };
    // Trim both ends so that a lamp or a black corner does not decide.
    let (lo, hi) = (at(0.05), at(0.97));
    let floor = hi * 1e-4 + 1e-6;
    let mean = |f: &dyn Fn(f32) -> f32| lum.iter().map(|l| f(l.0.clamp(lo, hi).max(floor)) * l.1).sum::<f32>() / total;
    let geo = mean(&|l| l.ln()).exp();
    let arith = mean(&|l| l);
    // Dark pictures stay darker than mid grey: aim lower as contrast grows.
    let key = 0.18 * (geo / arith).clamp(0.05, 1.0).powf(0.22);
    let mid = (geo * arith).sqrt();
    let exposure = key / mid;
    // Keep the brightest few percent below the shoulder's end.
    exposure.min(3.2 / hi.max(1e-9))
}

/// Partial adaptation to the light: a warm room stays warm, only less so.
fn balance(px: &[V3], look: &Look) -> V3 {
    let neutral = if look.white > 0.0 {
        // The colour of light that should come out neutral.
        color::blackbody(look.white) / color::blackbody(6500.0)
    } else {
        let mut sum = V3::ZERO;
        let mut n = 0.0;
        for p in px {
            let l = p.luma();
            if l > 0.0 && l.is_finite() {
                // Every pixel votes with its hue, bright ones a little more.
                let k = l.sqrt();
                sum += *p / l * k;
                n += k;
            }
        }
        if n <= 0.0 {
            return V3::ONE;
        }
        (sum / n).map(|c| c.clamp(0.35, 2.2).powf(0.45))
    };
    let g = v3(1.0 / neutral.x.max(1e-3), 1.0 / neutral.y.max(1e-3), 1.0 / neutral.z.max(1e-3));
    g / g.luma()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metering_is_independent_of_light_level() {
        let look = Look::default();
        let a: Vec<V3> = (0..4096).map(|i| V3::splat(1.0 + (i % 64) as f32)).collect();
        let b: Vec<V3> = a.iter().map(|p| *p * 1000.0).collect();
        let (x, y) = (meter(&a, 64, 64, &look).scale, meter(&b, 64, 64, &look).scale);
        assert!((x / y / 1000.0 - 1.0).abs() < 1e-3);
    }

    #[test]
    fn compensation_is_in_stops() {
        let px = vec![V3::splat(50.0); 256];
        let a = meter(&px, 16, 16, &Look::default());
        let b = meter(&px, 16, 16, &Look { ev: 1.0, ..Look::default() });
        assert!((b.scale / a.scale - 2.0).abs() < 1e-4);
    }
}
