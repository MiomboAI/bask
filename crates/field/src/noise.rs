//! Procedural noise on `Fx8`, with analytic gradients.

use em_base::{Fx8, Ix8, Mx8, V3x8};

#[inline(always)]
fn lattice_hash(x: Ix8, y: Ix8, z: Ix8) -> Ix8 {
    let mut h = x * Ix8::splat(0x27d4_eb2f) + y * Ix8::splat(0x1656_67b1) + z * Ix8::splat(0x9e37_79b1u32 as i32);
    h = (h ^ h.shr::<15>()) * Ix8::splat(0x85eb_ca77u32 as i32);
    h ^ h.shr::<13>()
}

/// Three independent values in [-1, 1) from one hash.
#[inline(always)]
fn signed3(h: Ix8) -> V3x8 {
    let m = Ix8::splat(1023);
    let k = 1.0 / 512.0;
    let f = |v: Ix8| (v & m).to_float() * k - 1.0;
    V3x8::new(f(h), f(h.shr::<10>()), f(h.shr::<20>()))
}

/// Gradient noise, roughly in [-1, 1], and its gradient.
#[inline(always)]
pub fn gradient(p: V3x8) -> (Fx8, V3x8) {
    let (fx, fy, fz) = (p.x.floor(), p.y.floor(), p.z.floor());
    let (ix, iy, iz) = (fx.to_int(), fy.to_int(), fz.to_int());
    let (x, y, z) = (p.x - fx, p.y - fy, p.z - fz);
    // Quintic fade and its derivative.
    let fade = |t: Fx8| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let dfade = |t: Fx8| t * t * 30.0 * (t * (t - 2.0) + 1.0);
    let (u, v, w) = (fade(x), fade(y), fade(z));
    let (du, dv, dw) = (dfade(x), dfade(y), dfade(z));
    let one = Ix8::splat(1);
    let corner = |i: i32| {
        let (cx, cy, cz) = (i & 1, i >> 1 & 1, i >> 2);
        let pick = |b: Ix8, c: i32| if c == 1 { b + one } else { b };
        let g = signed3(lattice_hash(pick(ix, cx), pick(iy, cy), pick(iz, cz)));
        let d = V3x8::new(x - cx as f32, y - cy as f32, z - cz as f32);
        (g.dot(d), g)
    };
    let c: [(Fx8, V3x8); 8] = std::array::from_fn(|i| corner(i as i32));
    let lerp = |t: Fx8, a: (Fx8, V3x8), b: (Fx8, V3x8)| (t.mix(a.0, b.0), V3x8::mix(a.1, b.1, t));
    let (x00, x10) = (lerp(u, c[0], c[1]), lerp(u, c[2], c[3]));
    let (x01, x11) = (lerp(u, c[4], c[5]), lerp(u, c[6], c[7]));
    let (y0, y1) = (lerp(v, x00, x10), lerp(v, x01, x11));
    let (n, mut g) = lerp(w, y0, y1);
    let slope_x = w.mix(v.mix(c[1].0 - c[0].0, c[3].0 - c[2].0), v.mix(c[5].0 - c[4].0, c[7].0 - c[6].0));
    let slope_y = w.mix(x10.0 - x00.0, x11.0 - x01.0);
    g.x += slope_x * du;
    g.y += slope_y * dv;
    g.z += (y1.0 - y0.0) * dw;
    const SCALE: f32 = 1.25;
    (n * SCALE, g * SCALE)
}

/// Fractal sum of `octaves` layers. `width` is the footprint of one sample in
/// the same space as `p`; layers finer than it fade out instead of aliasing.
#[inline(always)]
pub fn fbm(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> (Fx8, V3x8) {
    let (mut sum, mut grad) = (Fx8::zero(), V3x8::zero());
    let (mut amp, mut freq) = (1.0f32, 1.0f32);
    let mut q = p;
    for _ in 0..octaves {
        let keep = (Fx8::splat(1.5) - width * (freq * 2.0)).saturate();
        if !keep.gt(Fx8::zero()).any() {
            break;
        }
        let (n, g) = gradient(q);
        sum += n * keep * amp;
        grad += g * (keep * (amp * freq));
        amp *= gain;
        freq *= 2.0;
        // The offset hides the lattice alignment between layers.
        q = q * 2.0 + V3x8::new(Fx8::splat(17.13), Fx8::splat(-9.71), Fx8::splat(31.37));
    }
    (sum, grad)
}

pub struct Cells {
    /// Distance to the nearest and second-nearest feature point.
    pub f1: Fx8,
    pub f2: Fx8,
    /// Random value in [0, 1) identifying the nearest point.
    pub id: Fx8,
    pub g1: V3x8,
    pub g2: V3x8,
}

/// Worley noise with one jittered point per unit cell.
#[inline(always)]
pub fn cells(p: V3x8) -> Cells {
    let (fx, fy, fz) = (p.x.floor(), p.y.floor(), p.z.floor());
    let (ix, iy, iz) = (fx.to_int(), fy.to_int(), fz.to_int());
    let f = V3x8::new(p.x - fx, p.y - fy, p.z - fz);
    let mut d1 = Fx8::splat(1e9);
    let mut d2 = Fx8::splat(1e9);
    let (mut v1, mut v2) = (V3x8::zero(), V3x8::zero());
    let mut id = Ix8::splat(0);
    for k in 0..27 {
        let (cx, cy, cz) = (k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1);
        let h = lattice_hash(ix + Ix8::splat(cx), iy + Ix8::splat(cy), iz + Ix8::splat(cz));
        let j = signed3(h) * 0.5 + 0.5;
        let d = f - V3x8::new(j.x + cx as f32, j.y + cy as f32, j.z + cz as f32);
        let q = d.len2();
        let first: Mx8 = q.lt(d1);
        let second = q.lt(d2) & !first;
        d2 = first.select(d1, second.select(q, d2));
        v2 = V3x8::select(first, v1, V3x8::select(second, d, v2));
        d1 = first.select(q, d1);
        v1 = V3x8::select(first, d, v1);
        id = first.select_int(h, id);
    }
    let (f1, f2) = (d1.max(Fx8::splat(1e-12)).sqrt(), d2.max(Fx8::splat(1e-12)).sqrt());
    let id = (id * Ix8::splat(0x2c1b_3c6d)).shr::<8>().to_float() * (1.0 / 16_777_216.0);
    Cells { f1, f2, id, g1: v1 / f1, g2: v2 / f2 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(k: i32) -> V3x8 {
        let f = |s: f32| Fx8::from_array(std::array::from_fn(|i| (k as f32 * 1.7 + i as f32 * 0.37 + s) * 0.731));
        V3x8::new(f(0.1), f(5.3) * 0.7, f(-9.2) * 1.3)
    }

    #[test]
    fn gradients_match_finite_differences() {
        let e = 1e-2;
        for k in 0..200 {
            let p = at(k);
            let axes = [(e, 0.0, 0.0), (0.0, e, 0.0), (0.0, 0.0, e)];
            let (_, g) = gradient(p);
            let (_, gf) = fbm(p, Fx8::splat(0.02), 3, 0.5);
            for (axis, (x, y, z)) in axes.into_iter().enumerate() {
                let d = V3x8::new(Fx8::splat(x), Fx8::splat(y), Fx8::splat(z));
                let pick = |v: V3x8| [v.x, v.y, v.z][axis];
                let fd = (gradient(p + d).0 - gradient(p - d).0) / (2.0 * e);
                assert!((fd - pick(g)).abs().lt(Fx8::splat(2e-2)).all(), "{fd:?} vs {:?}", pick(g));
                let w = Fx8::splat(0.02);
                let fd = (fbm(p + d, w, 3, 0.5).0 - fbm(p - d, w, 3, 0.5).0) / (2.0 * e);
                assert!((fd - pick(gf)).abs().lt(Fx8::splat(8e-2)).all(), "{fd:?} vs {:?}", pick(gf));
            }
        }
    }

    #[test]
    fn noise_fills_its_range() {
        let (mut lo, mut hi, mut sum) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..20000 {
            let a = gradient(at(k)).0.to_array();
            for v in a {
                lo = lo.min(v);
                hi = hi.max(v);
                sum += v;
            }
        }
        assert!(lo < -0.7 && lo > -1.6 && hi > 0.7 && hi < 1.6, "{lo} {hi}");
        assert!((sum / 160_000.0).abs() < 0.02);
    }
}
