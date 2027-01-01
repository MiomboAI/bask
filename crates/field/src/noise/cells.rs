//! Worley cellular noise in eight-wide SIMD.

use super::{cell, keep, turned, unit};
use em_base::{Fx8, Ix8, Mx8, V3x8};

pub struct Cells {
    /// Distance to the nearest feature point.
    pub near: Fx8,
    /// How much further the second-nearest is: 0 where two cells meet.
    pub gap: Fx8,
    /// Random value in [0, 1) identifying the nearest point.
    pub id: Fx8,
    /// Share of all variance that was filtered out.
    pub lost: Fx8,
    pub g_near: V3x8,
    pub g_gap: V3x8,
}

/// Mean, variance, and variance of the slope along one axis, with one point
/// per unit cell. Distances have unit slope in a random direction.
const NEAR: (f32, f32, f32) = (0.520, 0.0297, 1.0 / 3.0);
const GAP: (f32, f32, f32) = (0.197, 0.0251, 0.754);
pub const CELLS_VARIANCE: [f32; 3] = [NEAR.1, GAP.1, 1.0 / 12.0];
pub const CELLS_SLOPE_VARIANCE: [f32; 2] = [NEAR.2, GAP.2];

/// Visit order for the 27 neighbour cells: centre first, then the 6 faces,
/// 12 edges and 8 corners so the distance bound shrinks early and skips distant
/// cells that cannot beat the best candidate in any lane.
const CELL_ORDER: [(usize, usize, usize); 27] = [
    (1, 1, 1),
    (0, 1, 1), (2, 1, 1), (1, 0, 1), (1, 2, 1), (1, 1, 0), (1, 1, 2),
    (0, 0, 1), (2, 0, 1), (0, 2, 1), (2, 2, 1),
    (0, 1, 0), (2, 1, 0), (0, 1, 2), (2, 1, 2),
    (1, 0, 0), (1, 2, 0), (1, 0, 2), (1, 2, 2),
    (0, 0, 0), (2, 0, 0), (0, 2, 0), (2, 2, 0),
    (0, 0, 2), (2, 0, 2), (0, 2, 2), (2, 2, 2),
];

#[inline(always)]
fn mix_cell_hash(h: Ix8) -> Ix8 {
    let h = (h ^ h.shr::<15>()) * Ix8::splat(0x85eb_ca77u32 as i32);
    h ^ h.shr::<13>()
}

/// Nearest-point Worley distance alone, skipping second-nearest tracking,
/// gradients and distant neighbour cells that cannot improve `d1` in any lane.
#[inline(never)]
pub fn cells_near(p: V3x8, width: Fx8) -> Fx8 {
    let keep = keep(width, 1.0);
    if !keep.gt(Fx8::zero()).any() {
        return Fx8::splat(NEAR.0);
    }
    let ([ix, iy, iz], f) = cell(turned::<false>(p));
    let one = Ix8::splat(1);
    let c0 = Ix8::splat(0x27d4_eb2f);
    let c1 = Ix8::splat(0x1656_67b1);
    let c2 = Ix8::splat(0x9e37_79b1u32 as i32);
    let hx = [(ix - one) * c0, ix * c0, (ix + one) * c0];
    let hy = [(iy - one) * c1, iy * c1, (iy + one) * c1];
    let hz = [(iz - one) * c2, iz * c2, (iz + one) * c2];
    let fx = [f.x + 1.0, f.x, f.x - 1.0];
    let fy = [f.y + 1.0, f.y, f.y - 1.0];
    let fz = [f.z + 1.0, f.z, f.z - 1.0];
    let rx = Fx8::one() - f.x;
    let ry = Fx8::one() - f.y;
    let rz = Fx8::one() - f.z;
    let bx = [f.x * f.x, Fx8::zero(), rx * rx];
    let by = [f.y * f.y, Fx8::zero(), ry * ry];
    let bz = [f.z * f.z, Fx8::zero(), rz * rz];
    let m = Ix8::splat(1023);
    let scale = 1.0 / 1024.0;
    let mut d1 = Fx8::splat(1e9);
    for (step, &(ux, uy, uz)) in CELL_ORDER.iter().enumerate() {
        if step > 0 {
            let min_d2 = bx[ux] + by[uy] + bz[uz];
            if !min_d2.lt(d1).any() {
                continue;
            }
        }
        let h = mix_cell_hash(hx[ux] + hy[uy] + hz[uz]);
        let dx = fx[ux] - (h & m).to_float() * scale;
        let dy = fy[uy] - (h.shr::<10>() & m).to_float() * scale;
        let dz = fz[uz] - (h.shr::<20>() & m).to_float() * scale;
        let q = dx * dx + dy * dy + dz * dz;
        d1 = d1.min(q);
    }
    let f1 = d1.max(Fx8::splat(1e-12)).sqrt();
    (f1 - NEAR.0) * keep + NEAR.0
}

/// Worley noise with one jittered point per unit cell.
#[inline(never)]
pub fn cells<const G: bool>(p: V3x8, width: Fx8) -> Cells {
    let keep = keep(width, 1.0);
    let lost = (keep * keep).inv();
    if !keep.gt(Fx8::zero()).any() {
        let z = V3x8::zero();
        let k = Fx8::splat;
        return Cells { near: k(NEAR.0), gap: k(GAP.0), id: k(0.5), lost, g_near: z, g_gap: z };
    }
    let ([ix, iy, iz], f) = cell(turned::<false>(p));
    let one = Ix8::splat(1);
    let c0 = Ix8::splat(0x27d4_eb2f);
    let c1 = Ix8::splat(0x1656_67b1);
    let c2 = Ix8::splat(0x9e37_79b1u32 as i32);
    let hx = [(ix - one) * c0, ix * c0, (ix + one) * c0];
    let hy = [(iy - one) * c1, iy * c1, (iy + one) * c1];
    let hz = [(iz - one) * c2, iz * c2, (iz + one) * c2];
    let fx = [f.x + 1.0, f.x, f.x - 1.0];
    let fy = [f.y + 1.0, f.y, f.y - 1.0];
    let fz = [f.z + 1.0, f.z, f.z - 1.0];
    let rx = Fx8::one() - f.x;
    let ry = Fx8::one() - f.y;
    let rz = Fx8::one() - f.z;
    let bx = [f.x * f.x, Fx8::zero(), rx * rx];
    let by = [f.y * f.y, Fx8::zero(), ry * ry];
    let bz = [f.z * f.z, Fx8::zero(), rz * rz];
    let m = Ix8::splat(1023);
    let scale = 1.0 / 1024.0;
    let mut d1 = Fx8::splat(1e9);
    let mut d2 = Fx8::splat(1e9);
    let (mut v1, mut v2) = (V3x8::zero(), V3x8::zero());
    let mut id = Ix8::splat(0);
    for (step, &(ux, uy, uz)) in CELL_ORDER.iter().enumerate() {
        if step > 1 {
            let min_d2 = bx[ux] + by[uy] + bz[uz];
            if !min_d2.lt(d2).any() {
                continue;
            }
        }
        let h = mix_cell_hash(hx[ux] + hy[uy] + hz[uz]);
        let dx = fx[ux] - (h & m).to_float() * scale;
        let dy = fy[uy] - (h.shr::<10>() & m).to_float() * scale;
        let dz = fz[uz] - (h.shr::<20>() & m).to_float() * scale;
        let q = dx * dx + dy * dy + dz * dz;
        let first: Mx8 = q.lt(d1);
        let second = q.lt(d2) & !first;
        d2 = first.select(d1, second.select(q, d2));
        d1 = first.select(q, d1);
        if G {
            let d = V3x8::new(dx, dy, dz);
            v2 = V3x8::select(first, v1, V3x8::select(second, d, v2));
            v1 = V3x8::select(first, d, v1);
        }
        id = first.select_int(h, id);
    }
    let (f1, f2) = (d1.max(Fx8::splat(1e-12)).sqrt(), d2.max(Fx8::splat(1e-12)).sqrt());
    let part = |v: Fx8, mean: f32| (v - mean) * keep + mean;
    let (g_near, g_gap) = if G {
        let (g1, g2) = (v1 * (keep / f1), v2 * (keep / f2));
        (turned::<true>(g1), turned::<true>(g2 - g1))
    } else {
        (V3x8::zero(), V3x8::zero())
    };
    Cells {
        near: part(f1, NEAR.0),
        gap: part(f2 - f1, GAP.0),
        id: part(unit(id), 0.5),
        lost,
        g_near,
        g_gap,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, moments, near};
    use super::super::{lattice_hash, signed3};
    use super::*;


    #[test]
    fn cells_keep_their_means() {
        let of = |w: f32, pick: fn(Cells) -> (Fx8, V3x8)| moments(20_000, [0, 1], |p| pick(cells::<true>(p, Fx8::splat(w))));
        let picks: [fn(Cells) -> (Fx8, V3x8); 3] = [|c| (c.near, c.g_near), |c| (c.gap, c.g_gap), |c| (c.id, V3x8::zero())];
        for (i, pick) in picks.into_iter().enumerate() {
            let (full, half, gone) = (of(0.0, pick), of(0.5, pick), of(2.0, pick));
            assert!(near(half.0, full.0, 0.02) && near(gone.0, full.0, 0.02), "output {i}: {full:?} {half:?} {gone:?}");
            assert!(near(full.1, CELLS_VARIANCE[i], 0.05), "output {i}: variance {}", full.1);
            assert!(i == 2 || near(full.2, CELLS_SLOPE_VARIANCE[i], 0.05), "output {i}: slope variance {}", full.2);
        }
    }

    #[test]
    fn cells_pruning_matches_full_scan() {
        let brute = |p: V3x8| {
            let ([ix, iy, iz], f) = cell(turned::<false>(p));
            let (mut d1, mut d2) = (Fx8::splat(1e9), Fx8::splat(1e9));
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
                d1 = first.select(q, d1);
                id = first.select_int(h, id);
            }
            let (f1, f2) = (d1.max(Fx8::splat(1e-12)).sqrt(), d2.max(Fx8::splat(1e-12)).sqrt());
            (f1, f2 - f1, unit(id))
        };
        for k in 0..500 {
            let base = at(k);
            // Check both scattered lanes and tight grid-like clusters.
            let tight = V3x8::new(
                Fx8::splat(base.x.lane(0)) + Fx8::from_array([0.0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.35]),
                Fx8::splat(base.y.lane(0)),
                Fx8::splat(base.z.lane(0)),
            );
            for p in [base, tight] {
                let (w_near, w_gap, w_id) = brute(p);
                let got_near = cells_near(p, Fx8::zero());
                let got_full = cells::<true>(p, Fx8::zero());
                for lane in 0..8 {
                    assert!((got_near.lane(lane) - w_near.lane(lane)).abs() < 1e-6);
                    assert!((got_full.near.lane(lane) - w_near.lane(lane)).abs() < 1e-6);
                    assert!((got_full.gap.lane(lane) - w_gap.lane(lane)).abs() < 1e-6);
                    assert!((got_full.id.lane(lane) - w_id.lane(lane)).abs() < 1e-6);
                }
            }
        }
    }
}
