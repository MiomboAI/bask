//! Vectorised procedural noise tuned for cloud layers: hoisted 3D gradient
//! noise, horizontal-gradient and constant-height slice variants, fBm, and
//! nearest-cell Worley distance.

use em_base::{Fx8, Ix8, V3x8};

/// Strict upper bound on the magnitude of `gradient3::<false>(p).0`.
pub(super) const NOISE_MOST: f32 = 1.88;

const SCALE: f32 = 1.25;

#[inline(always)]
fn fade(t: Fx8) -> Fx8 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline(always)]
fn dfade(t: Fx8) -> Fx8 {
    t * t * 30.0 * (t * (t - 2.0) + 1.0)
}

/// 3D gradient noise, matching `em_field::noise::gradient::<G>(p)` while
/// hoisting lattice-hash axis terms and corner offsets out of the eight corners.
#[inline(always)]
pub(super) fn gradient3<const G: bool>(p: V3x8) -> (Fx8, V3x8) {
    let fl = V3x8::new(p.x.floor(), p.y.floor(), p.z.floor());
    let (ix, iy, iz) = (fl.x.to_int(), fl.y.to_int(), fl.z.to_int());
    let (dx0, dy0, dz0) = (p.x - fl.x, p.y - fl.y, p.z - fl.z);
    let (dx1, dy1, dz1) = (dx0 - 1.0, dy0 - 1.0, dz0 - 1.0);
    let (u, v, w) = (fade(dx0), fade(dy0), fade(dz0));

    let one = Ix8::splat(1);
    let (px, py, pz) = (Ix8::splat(0x27d4_eb2f), Ix8::splat(0x1656_67b1), Ix8::splat(0x9e37_79b1u32 as i32));
    let (hx0, hx1) = (ix * px, (ix + one) * px);
    let (hy0, hy1) = (iy * py, (iy + one) * py);
    let (hz0, hz1) = (iz * pz, (iz + one) * pz);
    let (hxy00, hxy10, hxy01, hxy11) = (hx0 + hy0, hx1 + hy0, hx0 + hy1, hx1 + hy1);

    let mix = Ix8::splat(0x85eb_ca77u32 as i32);
    let mask = Ix8::splat(1023);
    let k = Fx8::splat(1.0 / 512.0);
    let neg1 = Fx8::splat(-1.0);

    let corner = |hxy: Ix8, hz: Ix8, dx: Fx8, dy: Fx8, dz: Fx8| {
        let mut h = hxy + hz;
        h = (h ^ h.shr::<15>()) * mix;
        h = h ^ h.shr::<13>();
        let gx = (h & mask).to_float().mul_add(k, neg1);
        let gy = (h.shr::<10>() & mask).to_float().mul_add(k, neg1);
        let gz = (h.shr::<20>() & mask).to_float().mul_add(k, neg1);
        (gx.mul_add(dx, gy.mul_add(dy, gz * dz)), V3x8::new(gx, gy, gz))
    };

    let c0 = corner(hxy00, hz0, dx0, dy0, dz0);
    let c1 = corner(hxy10, hz0, dx1, dy0, dz0);
    let c2 = corner(hxy01, hz0, dx0, dy1, dz0);
    let c3 = corner(hxy11, hz0, dx1, dy1, dz0);
    let c4 = corner(hxy00, hz1, dx0, dy0, dz1);
    let c5 = corner(hxy10, hz1, dx1, dy0, dz1);
    let c6 = corner(hxy01, hz1, dx0, dy1, dz1);
    let c7 = corner(hxy11, hz1, dx1, dy1, dz1);

    let lerp = |t: Fx8, a: (Fx8, V3x8), b: (Fx8, V3x8)| {
        (t.mix(a.0, b.0), if G { V3x8::mix(a.1, b.1, t) } else { a.1 })
    };
    let (x00, x10) = (lerp(u, c0, c1), lerp(u, c2, c3));
    let (x01, x11) = (lerp(u, c4, c5), lerp(u, c6, c7));
    let (y0, y1) = (lerp(v, x00, x10), lerp(v, x01, x11));
    let (n, mut g) = lerp(w, y0, y1);
    if !G {
        return (n * SCALE, V3x8::zero());
    }
    let slope_x = w.mix(v.mix(c1.0 - c0.0, c3.0 - c2.0), v.mix(c5.0 - c4.0, c7.0 - c6.0));
    let slope_y = w.mix(x10.0 - x00.0, x11.0 - x01.0);
    g.x = slope_x.mul_add(dfade(dx0), g.x);
    g.y = slope_y.mul_add(dfade(dy0), g.y);
    g.z = (y1.0 - y0.0).mul_add(dfade(dz0), g.z);
    (n * SCALE, g * SCALE)
}

/// Horizontal gradient `(gx, gz)` of 3D gradient noise, omitting the scalar
/// value and vertical derivative when only horizontal warping is needed.
#[inline(always)]
pub(super) fn gradient_xz(p: V3x8) -> (Fx8, Fx8) {
    let fl = V3x8::new(p.x.floor(), p.y.floor(), p.z.floor());
    let (ix, iy, iz) = (fl.x.to_int(), fl.y.to_int(), fl.z.to_int());
    let (dx0, dy0, dz0) = (p.x - fl.x, p.y - fl.y, p.z - fl.z);
    let (dx1, dy1, dz1) = (dx0 - 1.0, dy0 - 1.0, dz0 - 1.0);
    let (u, v, w) = (fade(dx0), fade(dy0), fade(dz0));

    let one = Ix8::splat(1);
    let (px, py, pz) = (Ix8::splat(0x27d4_eb2f), Ix8::splat(0x1656_67b1), Ix8::splat(0x9e37_79b1u32 as i32));
    let (hx0, hx1) = (ix * px, (ix + one) * px);
    let (hy0, hy1) = (iy * py, (iy + one) * py);
    let (hz0, hz1) = (iz * pz, (iz + one) * pz);
    let (hxy00, hxy10, hxy01, hxy11) = (hx0 + hy0, hx1 + hy0, hx0 + hy1, hx1 + hy1);

    let mix = Ix8::splat(0x85eb_ca77u32 as i32);
    let mask = Ix8::splat(1023);
    let k = Fx8::splat(1.0 / 512.0);
    let neg1 = Fx8::splat(-1.0);

    let corner = |hxy: Ix8, hz: Ix8, dx: Fx8, dy: Fx8, dz: Fx8| {
        let mut h = hxy + hz;
        h = (h ^ h.shr::<15>()) * mix;
        h = h ^ h.shr::<13>();
        let gx = (h & mask).to_float().mul_add(k, neg1);
        let gy = (h.shr::<10>() & mask).to_float().mul_add(k, neg1);
        let gz = (h.shr::<20>() & mask).to_float().mul_add(k, neg1);
        (gx.mul_add(dx, gy.mul_add(dy, gz * dz)), gx, gz)
    };

    let c0 = corner(hxy00, hz0, dx0, dy0, dz0);
    let c1 = corner(hxy10, hz0, dx1, dy0, dz0);
    let c2 = corner(hxy01, hz0, dx0, dy1, dz0);
    let c3 = corner(hxy11, hz0, dx1, dy1, dz0);
    let c4 = corner(hxy00, hz1, dx0, dy0, dz1);
    let c5 = corner(hxy10, hz1, dx1, dy0, dz1);
    let c6 = corner(hxy01, hz1, dx0, dy1, dz1);
    let c7 = corner(hxy11, hz1, dx1, dy1, dz1);

    let lerp3 = |t: Fx8, a: (Fx8, Fx8, Fx8), b: (Fx8, Fx8, Fx8)| (t.mix(a.0, b.0), t.mix(a.1, b.1), t.mix(a.2, b.2));
    let (x00, x10) = (lerp3(u, c0, c1), lerp3(u, c2, c3));
    let (x01, x11) = (lerp3(u, c4, c5), lerp3(u, c6, c7));
    let (y0, y1) = (lerp3(v, x00, x10), lerp3(v, x01, x11));
    let gx = w.mix(y0.1, y1.1);
    let gz = w.mix(y0.2, y1.2);
    let slope_x = w.mix(v.mix(c1.0 - c0.0, c3.0 - c2.0), v.mix(c5.0 - c4.0, c7.0 - c6.0));
    (slope_x.mul_add(dfade(dx0), gx) * SCALE, (y1.0 - y0.0).mul_add(dfade(dz0), gz) * SCALE)
}

/// Gradient noise on a constant-`y` slice, matching
/// `em_field::noise::gradient::<false>(V3x8::new(x, Fx8::splat(y), z)).0` while
/// hoisting scalar `y` terms and axis hashes out of the eight corners.
#[inline(always)]
pub(super) fn gradient_slice(x: Fx8, y: f32, z: Fx8) -> Fx8 {
    let fx0 = x.floor();
    let fz0 = z.floor();
    let ix = fx0.to_int();
    let iz = fz0.to_int();
    let dx0 = x - fx0;
    let dz0 = z - fz0;
    let dx1 = dx0 - 1.0;
    let dz1 = dz0 - 1.0;

    let fy0 = y.floor();
    let iy = fy0 as i32;
    let dy0 = y - fy0;
    let dy1 = dy0 - 1.0;
    let v = dy0 * dy0 * dy0 * (dy0 * (dy0 * 6.0 - 15.0) + 10.0);

    let (u, w) = (fade(dx0), fade(dz0));

    let one = Ix8::splat(1);
    let (px, py, pz) = (Ix8::splat(0x27d4_eb2f), 0x1656_67b1i32, Ix8::splat(0x9e37_79b1u32 as i32));
    let (hx0, hx1) = (ix * px, (ix + one) * px);
    let (hy0, hy1) = (Ix8::splat(iy.wrapping_mul(py)), Ix8::splat(iy.wrapping_add(1).wrapping_mul(py)));
    let (hz0, hz1) = (iz * pz, (iz + one) * pz);
    let (hxy00, hxy10, hxy01, hxy11) = (hx0 + hy0, hx1 + hy0, hx0 + hy1, hx1 + hy1);
    let (dy0s, dy1s) = (Fx8::splat(dy0), Fx8::splat(dy1));
    let mix = Ix8::splat(0x85eb_ca77u32 as i32);
    let mask = Ix8::splat(1023);
    let k = Fx8::splat(1.0 / 512.0);
    let neg1 = Fx8::splat(-1.0);

    let dot = |hxy: Ix8, hz: Ix8, dx: Fx8, dy: Fx8, dz: Fx8| {
        let mut h = hxy + hz;
        h = (h ^ h.shr::<15>()) * mix;
        h = h ^ h.shr::<13>();
        let gx = (h & mask).to_float().mul_add(k, neg1);
        let gy = (h.shr::<10>() & mask).to_float().mul_add(k, neg1);
        let gz = (h.shr::<20>() & mask).to_float().mul_add(k, neg1);
        gx.mul_add(dx, gy.mul_add(dy, gz * dz))
    };

    let c000 = dot(hxy00, hz0, dx0, dy0s, dz0);
    let c100 = dot(hxy10, hz0, dx1, dy0s, dz0);
    let c010 = dot(hxy01, hz0, dx0, dy1s, dz0);
    let c110 = dot(hxy11, hz0, dx1, dy1s, dz0);
    let c001 = dot(hxy00, hz1, dx0, dy0s, dz1);
    let c101 = dot(hxy10, hz1, dx1, dy0s, dz1);
    let c011 = dot(hxy01, hz1, dx0, dy1s, dz1);
    let c111 = dot(hxy11, hz1, dx1, dy1s, dz1);

    let x00 = u.mix(c000, c100);
    let x10 = u.mix(c010, c110);
    let x01 = u.mix(c001, c101);
    let x11 = u.mix(c011, c111);
    let y0 = (x10 - x00).mul_add(Fx8::splat(v), x00);
    let y1 = (x11 - x01).mul_add(Fx8::splat(v), x01);
    w.mix(y0, y1) * SCALE
}

/// Horizontal gradient `(gx, gz)` on a constant-`y` slice.
#[inline(always)]
pub(super) fn gradient_slice_xz(x: Fx8, y: f32, z: Fx8) -> (Fx8, Fx8) {
    let fx0 = x.floor();
    let fz0 = z.floor();
    let ix = fx0.to_int();
    let iz = fz0.to_int();
    let dx0 = x - fx0;
    let dz0 = z - fz0;
    let dx1 = dx0 - 1.0;
    let dz1 = dz0 - 1.0;

    let fy0 = y.floor();
    let iy = fy0 as i32;
    let dy0 = y - fy0;
    let dy1 = dy0 - 1.0;
    let v = Fx8::splat(dy0 * dy0 * dy0 * (dy0 * (dy0 * 6.0 - 15.0) + 10.0));
    let (u, w) = (fade(dx0), fade(dz0));

    let one = Ix8::splat(1);
    let (px, py, pz) = (Ix8::splat(0x27d4_eb2f), 0x1656_67b1i32, Ix8::splat(0x9e37_79b1u32 as i32));
    let (hx0, hx1) = (ix * px, (ix + one) * px);
    let (hy0, hy1) = (Ix8::splat(iy.wrapping_mul(py)), Ix8::splat(iy.wrapping_add(1).wrapping_mul(py)));
    let (hz0, hz1) = (iz * pz, (iz + one) * pz);
    let (hxy00, hxy10, hxy01, hxy11) = (hx0 + hy0, hx1 + hy0, hx0 + hy1, hx1 + hy1);
    let (dy0s, dy1s) = (Fx8::splat(dy0), Fx8::splat(dy1));
    let mix = Ix8::splat(0x85eb_ca77u32 as i32);
    let mask = Ix8::splat(1023);
    let k = Fx8::splat(1.0 / 512.0);
    let neg1 = Fx8::splat(-1.0);

    let corner = |hxy: Ix8, hz: Ix8, dx: Fx8, dy: Fx8, dz: Fx8| {
        let mut h = hxy + hz;
        h = (h ^ h.shr::<15>()) * mix;
        h = h ^ h.shr::<13>();
        let gx = (h & mask).to_float().mul_add(k, neg1);
        let gy = (h.shr::<10>() & mask).to_float().mul_add(k, neg1);
        let gz = (h.shr::<20>() & mask).to_float().mul_add(k, neg1);
        (gx.mul_add(dx, gy.mul_add(dy, gz * dz)), gx, gz)
    };

    let c0 = corner(hxy00, hz0, dx0, dy0s, dz0);
    let c1 = corner(hxy10, hz0, dx1, dy0s, dz0);
    let c2 = corner(hxy01, hz0, dx0, dy1s, dz0);
    let c3 = corner(hxy11, hz0, dx1, dy1s, dz0);
    let c4 = corner(hxy00, hz1, dx0, dy0s, dz1);
    let c5 = corner(hxy10, hz1, dx1, dy0s, dz1);
    let c6 = corner(hxy01, hz1, dx0, dy1s, dz1);
    let c7 = corner(hxy11, hz1, dx1, dy1s, dz1);

    let lerp3 = |t: Fx8, a: (Fx8, Fx8, Fx8), b: (Fx8, Fx8, Fx8)| (t.mix(a.0, b.0), t.mix(a.1, b.1), t.mix(a.2, b.2));
    let (x00, x10) = (lerp3(u, c0, c1), lerp3(u, c2, c3));
    let (x01, x11) = (lerp3(u, c4, c5), lerp3(u, c6, c7));
    let (y0, y1) = (lerp3(v, x00, x10), lerp3(v, x01, x11));
    let gx = w.mix(y0.1, y1.1);
    let gz = w.mix(y0.2, y1.2);
    let slope_x = w.mix(v.mix(c1.0 - c0.0, c3.0 - c2.0), v.mix(c5.0 - c4.0, c7.0 - c6.0));
    (slope_x.mul_add(dfade(dx0), gx) * SCALE, (y1.0 - y0.0).mul_add(dfade(dz0), gz) * SCALE)
}

/// Value-only fractal sum matching `em_field::noise::fbm::<false>(p, width, octaves, gain).v`.
#[inline(always)]
pub(super) fn fbm3(p: V3x8, width: Fx8, octaves: u32, gain: f32) -> Fx8 {
    const M: [[f32; 3]; 3] = [
        [0.788_078, -0.208_106, 0.579_331],
        [0.521_089, 0.726_561, -0.447_857],
        [-0.327_717, 0.654_829, 0.681_029],
    ];
    let mut q = V3x8::new(
        p.x * M[0][0] + p.y * M[0][1] + p.z * M[0][2],
        p.x * M[1][0] + p.y * M[1][1] + p.z * M[1][2],
        p.x * M[2][0] + p.y * M[2][1] + p.z * M[2][2],
    );
    let mut sum = Fx8::zero();
    let (mut amp, mut freq) = (1.0f32, 1.0f32);
    let shift = V3x8::new(Fx8::splat(17.13), Fx8::splat(-9.71), Fx8::splat(31.37));
    for _ in 0..octaves {
        let k = (Fx8::splat(1.5) - width * (freq * 2.0)).saturate();
        if !k.gt(Fx8::zero()).any() {
            break;
        }
        sum = gradient3::<false>(q).0.mul_add(k * amp, sum);
        q = q * 2.0 + shift;
        amp *= gain;
        freq *= 2.0;
    }
    sum
}

/// Squared distance to the nearest Worley feature point, matching
/// `em_field::noise::cells::<false>(p, Fx8::zero()).near.sq()` without
/// computing the second-nearest distance, cell id or square roots.
#[inline(always)]
pub(super) fn cells_near_sq(p: V3x8) -> Fx8 {
    const M: [[f32; 3]; 3] = [
        [0.788_078, -0.208_106, 0.579_331],
        [0.521_089, 0.726_561, -0.447_857],
        [-0.327_717, 0.654_829, 0.681_029],
    ];
    let q = V3x8::new(
        p.x * M[0][0] + p.y * M[0][1] + p.z * M[0][2],
        p.x * M[1][0] + p.y * M[1][1] + p.z * M[1][2],
        p.x * M[2][0] + p.y * M[2][1] + p.z * M[2][2],
    );
    let fl = V3x8::new(q.x.floor(), q.y.floor(), q.z.floor());
    let (ix, iy, iz) = (fl.x.to_int(), fl.y.to_int(), fl.z.to_int());
    let f = q - fl;
    let one = Ix8::splat(1);
    let (px, py, pz) = (Ix8::splat(0x27d4_eb2f), Ix8::splat(0x1656_67b1), Ix8::splat(0x9e37_79b1u32 as i32));
    let hx = [(ix - one) * px, ix * px, (ix + one) * px];
    let hy = [(iy - one) * py, iy * py, (iy + one) * py];
    let hz = [(iz - one) * pz, iz * pz, (iz + one) * pz];
    let fx = [f.x + 1.0, f.x, f.x - 1.0];
    let fy = [f.y + 1.0, f.y, f.y - 1.0];
    let fz = [f.z + 1.0, f.z, f.z - 1.0];
    let mask = Ix8::splat(1023);
    let mix = Ix8::splat(0x85eb_ca77u32 as i32);
    let scale = Fx8::splat(-1.0 / 1024.0);
    let mut d1 = Fx8::splat(1e9);
    for cz in 0..3 {
        let fzc = fz[cz];
        for cy in 0..3 {
            let hyz = hy[cy] + hz[cz];
            let fyc = fy[cy];
            for cx in 0..3 {
                let mut h = hx[cx] + hyz;
                h = (h ^ h.shr::<15>()) * mix;
                h = h ^ h.shr::<13>();
                let dx = (h & mask).to_float().mul_add(scale, fx[cx]);
                let dy = (h.shr::<10>() & mask).to_float().mul_add(scale, fyc);
                let dz = (h.shr::<20>() & mask).to_float().mul_add(scale, fzc);
                d1 = d1.min(dx.mul_add(dx, dy.mul_add(dy, dz * dz)));
            }
        }
    }
    d1.max(Fx8::splat(1e-12))
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::hash::Rng;
    use em_base::v3;
    use em_field::noise as field;

    #[test]
    fn hoisted_noise_matches_field_noise() {
        let mut r = Rng::new(41);
        for _ in 0..400 {
            let pts: [em_base::V3; 8] = std::array::from_fn(|_| v3(r.range(-40.0, 40.0), r.range(-40.0, 40.0), r.range(-40.0, 40.0)));
            let p = V3x8::from_lanes(|l| pts[l]);
            let w = Fx8::from_array(std::array::from_fn(|_| r.range(0.0, 0.5)));
            let (v0, _) = gradient3::<false>(p);
            let (want0, _) = field::gradient::<false>(p);
            assert!((v0 - want0).abs().lt(Fx8::splat(1e-5)).all(), "{v0:?} vs {want0:?}");

            let (v1, g1) = gradient3::<true>(p);
            let (want1, wantg) = field::gradient::<true>(p);
            assert!((v1 - want1).abs().lt(Fx8::splat(1e-5)).all());
            assert!((g1.x - wantg.x).abs().lt(Fx8::splat(1e-5)).all());
            assert!((g1.y - wantg.y).abs().lt(Fx8::splat(1e-5)).all());
            assert!((g1.z - wantg.z).abs().lt(Fx8::splat(1e-5)).all());

            let (gx, gz) = gradient_xz(p);
            assert!((gx - wantg.x).abs().lt(Fx8::splat(1e-5)).all());
            assert!((gz - wantg.z).abs().lt(Fx8::splat(1e-5)).all());

            let y = r.range(-20.0, 60.0);
            let ps = V3x8::new(p.x, Fx8::splat(y), p.z);
            let (_, want_sg) = field::gradient::<true>(ps);
            let (sgx, sgz) = gradient_slice_xz(p.x, y, p.z);
            assert!((sgx - want_sg.x).abs().lt(Fx8::splat(1e-5)).all());
            assert!((sgz - want_sg.z).abs().lt(Fx8::splat(1e-5)).all());

            let f = fbm3(p, w, 4, 0.55);
            let want_f = field::fbm::<false>(p, w, 4, 0.55).v;
            assert!((f - want_f).abs().lt(Fx8::splat(2e-5)).all(), "{f:?} vs {want_f:?}");

            let c = cells_near_sq(p);
            let want_c = field::cells::<false>(p, Fx8::zero()).near.sq();
            assert!((c - want_c).abs().lt(Fx8::splat(1e-5)).all());
        }
    }
}
