//! Placement of copies on a shape that changes from frame to frame.

use super::{stand, twice_area, Taken};
use crate::group::Solid;
use em_base::simd::Ix8;
use em_base::{hash, par, v3, Aabb, Fx8, V3x8, Xf, V3};
use em_field::Program;
use em_geo::{Bvh8, Mesh, Ray, Shape};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Lines per round, rounds, and grazing cutoff.
const LINES: u32 = 48;
const ROUNDS: u32 = 50;
const TOTAL_LINES: u32 = LINES * ROUNDS;
const GRAZES: f32 = 0.5;
const GRID: usize = 32;

/// Active subset of a solid where `where(p)` can be positive.
struct Active {
    aabb: Aabb,
    delta: V3,
    far2: f32,
    bvh: Bvh8,
    boxes: Vec<Aabb>,
    /// Compact BVH of only triangles overlapping active cells (when < 25% of mesh).
    sub: Option<(Shape, Vec<u32>)>,
}

enum Region {
    All,
    Empty,
    Some(Active),
}

struct SolidPrep {
    shape: Arc<Shape>,
    xf: Xf,
    inv_xf: Xf,
    area: f32,
    middle: V3,
    far: f32,
    far2: f32,
    apart: f32,
    region: Region,
}

#[derive(Copy, Clone)]
struct HitRec {
    p: V3,
    i: u32,
    line: u32,
    solid: u32,
    tri: u32,
    u: f32,
    v: f32,
}

impl SolidPrep {
    fn new(shape: Arc<Shape>, xf: Xf, field: Option<&Program>) -> SolidPrep {
        let area = (0..shape.mesh.tri.len()).map(|t| twice_area(&shape.mesh, &xf, t)).sum::<f32>();
        let b = shape.bounds();
        let (middle, far) = (b.center(), 0.5 * b.size().len());
        let apart = 4f32.powf((2.0 * far.max(1e-6)).log(4.0).ceil());
        let region = if area <= 0.0 {
            Region::Empty
        } else if let Some(prog) = field {
            build_region(&shape.mesh, &b, &xf, middle, far, prog)
        } else {
            Region::All
        };
        let needs_full = match &region {
            Region::All => true,
            Region::Some(act) => act.sub.is_none(),
            Region::Empty => false,
        };
        if needs_full {
            // Warm the shape's BVH with all threads before entering per-worker loops.
            let mut probe = Ray { o: middle, d: V3::Y, tmin: 0.0, tmax: 0.0 };
            let _ = shape.hit(&mut probe, 0.0);
        }
        SolidPrep { shape, xf, inv_xf: xf.inverse(), area, middle, far, far2: far * far, apart, region }
    }

    #[inline(always)]
    fn line(&self, u: [f32; 4]) -> Option<Ray> {
        let (y, a) = (2.0 * u[0] - 1.0, TAU * u[1]);
        let flat = (1.0 - y * y).max(0.0).sqrt();
        let d = v3(flat * a.cos(), y, flat * a.sin());
        let (side, up) = d.basis();
        let off = |axis: V3, u: f32| {
            let past = u - self.middle.dot(axis) / self.apart;
            (past - past.round()) * self.apart
        };
        let (x, z) = (off(side, u[2]), off(up, u[3]));
        if x * x + z * z >= self.far2 {
            return None;
        }
        if let Region::Some(act) = &self.region {
            let dx = x - act.delta.dot(side);
            let dz = z - act.delta.dot(up);
            if dx * dx + dz * dz > act.far2 {
                return None;
            }
        }
        Some(Ray { o: self.middle + side * x + up * z - d * (1.01 * self.far), d, tmin: 0.0, tmax: 2.02 * self.far })
    }
}

/// Partition `mesh` into a coarse grid and keep only cells where `prog` can be > 0.
fn build_region(mesh: &Mesh, b: &Aabb, xf: &Xf, middle: V3, far: f32, prog: &Program) -> Region {
    let size = b.size();
    let inv = v3(
        if size.x > 1e-9 { GRID as f32 / size.x } else { 0.0 },
        if size.y > 1e-9 { GRID as f32 / size.y } else { 0.0 },
        if size.z > 1e-9 { GRID as f32 / size.z } else { 0.0 },
    );
    let mut map = vec![u32::MAX; GRID * GRID * GRID];
    let mut cells: Vec<Aabb> = Vec::new();
    let last = (GRID - 1) as f32;
    for &[ia, ib, ic] in &mesh.tri {
        let (a, bp, c) = (mesh.p[ia as usize], mesh.p[ib as usize], mesh.p[ic as usize]);
        let ctr = (a + bp + c) * (1.0 / 3.0);
        let ix = ((ctr.x - b.lo.x) * inv.x).clamp(0.0, last) as usize;
        let iy = ((ctr.y - b.lo.y) * inv.y).clamp(0.0, last) as usize;
        let iz = ((ctr.z - b.lo.z) * inv.z).clamp(0.0, last) as usize;
        let slot = (iz * GRID + iy) * GRID + ix;
        let cid = map[slot];
        let cell = if cid == u32::MAX {
            let n = cells.len() as u32;
            map[slot] = n;
            cells.push(Aabb::EMPTY);
            &mut cells[n as usize]
        } else {
            &mut cells[cid as usize]
        };
        cell.grow(a);
        cell.grow(bp);
        cell.grow(c);
    }
    let step = 1e-4 * (2.02 * far);
    let pad = V3::splat(2.0 * step + 1e-5);
    let mut boxes: Vec<Aabb> = Vec::new();
    for local in &cells {
        let w = local.transformed(xf);
        let [_, hi] = prog.eval_bounds([w.lo.x, w.hi.x], [w.lo.y, w.hi.y], [w.lo.z, w.hi.z], [0.0, 0.0]);
        if !(hi <= -1e-6) {
            boxes.push(Aabb::new(local.lo - pad, local.hi + pad));
        }
    }
    if boxes.is_empty() {
        return Region::Empty;
    }
    if boxes.len() * 10 > cells.len() * 9 {
        return Region::All;
    }
    let aabb = boxes.iter().fold(Aabb::EMPTY, |a, b| a.union(b));
    let delta = aabb.center() - middle;
    let act_far = 0.5 * aabb.size().len() + 1e-4;
    let sub = if boxes.len() * 4 < cells.len() { build_sub_mesh(mesh, b, inv, &aabb, &boxes, middle) } else { None };
    let bvh = Bvh8::build(&boxes, 1, |leaf| leaf[0]);
    Region::Some(Active { aabb, delta, far2: act_far * act_far, bvh, boxes, sub })
}

/// Build a compact `Shape` containing every triangle overlapping any padded active cell.
fn build_sub_mesh(mesh: &Mesh, b: &Aabb, inv: V3, aabb: &Aabb, boxes: &[Aabb], middle: V3) -> Option<(Shape, Vec<u32>)> {
    let last = (GRID - 1) as f32;
    let mut active_slot = vec![false; GRID * GRID * GRID];
    let range = |lo: V3, hi: V3| {
        let ax = |k: usize| {
            let a = ((lo[k] - b.lo[k]) * inv[k]).clamp(0.0, last) as usize;
            let c = ((hi[k] - b.lo[k]) * inv[k]).clamp(0.0, last) as usize;
            a..=c
        };
        (ax(0), ax(1), ax(2))
    };
    for ab in boxes {
        let (rx, ry, rz) = range(ab.lo, ab.hi);
        for iz in rz {
            for iy in ry.clone() {
                active_slot[(iz * GRID + iy) * GRID + *rx.start()..=(iz * GRID + iy) * GRID + *rx.end()].fill(true);
            }
        }
    }
    let mut orig_tri: Vec<u32> = Vec::new();
    for (t, &[ia, ib, ic]) in mesh.tri.iter().enumerate() {
        let (va, vb, vc) = (mesh.p[ia as usize], mesh.p[ib as usize], mesh.p[ic as usize]);
        let (tlo, thi) = (va.min(vb).min(vc), va.max(vb).max(vc));
        if thi.x < aabb.lo.x || tlo.x > aabb.hi.x || thi.y < aabb.lo.y || tlo.y > aabb.hi.y || thi.z < aabb.lo.z || tlo.z > aabb.hi.z {
            continue;
        }
        let (rx, ry, rz) = range(tlo, thi);
        'cells: for iz in rz {
            for iy in ry.clone() {
                let row = (iz * GRID + iy) * GRID;
                if active_slot[row + *rx.start()..=row + *rx.end()].iter().any(|&v| v) {
                    orig_tri.push(t as u32);
                    break 'cells;
                }
            }
        }
    }
    if orig_tri.is_empty() || orig_tri.len() * 4 >= mesh.tri.len() {
        return None;
    }
    let (mut vmap, mut p, mut tri) = (vec![u32::MAX; mesh.p.len()], Vec::new(), Vec::with_capacity(orig_tri.len()));
    for &t in &orig_tri {
        let mut remap = |idx: u32| {
            let v = &mut vmap[idx as usize];
            if *v == u32::MAX {
                *v = p.len() as u32;
                p.push(mesh.p[idx as usize]);
            }
            *v
        };
        let [ia, ib, ic] = mesh.tri[t as usize];
        tri.push([remap(ia), remap(ib), remap(ic)]);
    }
    let shape = Shape::new(Mesh { p, tri, ..Mesh::default() });
    let mut probe = Ray { o: middle, d: V3::Y, tmin: 0.0, tmax: 0.0 };
    let _ = shape.hit(&mut probe, 0.0);
    Some((shape, orig_tri))
}

#[inline(always)]
fn ray_aabb(ray: &Ray, inv_d: V3, b: &Aabb) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = (ray.tmin, ray.tmax);
    for a in 0..3 {
        if ray.d[a] == 0.0 {
            if ray.o[a] < b.lo[a] || ray.o[a] > b.hi[a] {
                return None;
            }
        } else {
            let (t0, t1) = ((b.lo[a] - ray.o[a]) * inv_d[a], (b.hi[a] - ray.o[a]) * inv_d[a]);
            lo = lo.max(t0.min(t1));
            hi = hi.min(t0.max(t1));
        }
    }
    (lo <= hi).then_some((lo, hi))
}

#[inline(always)]
fn pos_at(m: &Mesh, xf: &Xf, t: usize, u: f32, v: f32) -> V3 {
    let [a, b, c] = m.tri[t].map(|i| i as usize);
    xf.point(m.p[a] * (1.0 - u - v) + m.p[b] * u + m.p[c] * v)
}

#[inline(always)]
fn normal_at(m: &Mesh, inv_xf: &Xf, t: usize, u: f32, v: f32) -> V3 {
    let [a, b, c] = m.tri[t].map(|i| i as usize);
    inv_xf.normal_by_inverse(m.n[a] * (1.0 - u - v) + m.n[b] * u + m.n[c] * v).norm()
}

/// Conservative 8-wide SIMD pre-filter for lines `line..line+8` against a single solid.
/// Returns a bitmask of lanes that may pass `solid.line(..)`; each set lane is then
/// evaluated in exact scalar arithmetic so no ULP can ever differ.
#[inline(always)]
fn line_mask8(solid: &SolidPrep, copy_hash: u32, line: u32) -> u32 {
    let lines = Ix8::splat(line as i32) + Ix8::from_array([0, 1, 2, 3, 4, 5, 6, 7]);
    let h_line = hash::mix8(
        Ix8::splat(copy_hash as i32)
            ^ (lines * Ix8::splat(0x9e37_79b9u32 as i32) + Ix8::splat(0x7f4a_7c15)),
    );
    let u0 = hash::unit8(hash::combine8(h_line, 0));
    let u1 = hash::unit8(hash::combine8(h_line, 1));
    let u2 = hash::unit8(hash::combine8(h_line, 2));
    let u3 = hash::unit8(hash::combine8(h_line, 3));
    let y = u0 * 2.0 - Fx8::one();
    let (sa, ca) = (u1 * TAU).sin_cos();
    let flat = (Fx8::one() - y * y).max(Fx8::zero()).sqrt();
    let d = V3x8::new(flat * ca, y, flat * sa);
    let (side, up) = d.basis();
    let middle = V3x8::splat(solid.middle);
    let inv_apart = Fx8::splat(1.0 / solid.apart);
    let apart = Fx8::splat(solid.apart);
    let off = |axis: V3x8, u: Fx8| {
        let past = u - middle.dot(axis) * inv_apart;
        (past - past.round()) * apart
    };
    let (x, z) = (off(side, u2), off(up, u3));
    let near_z0 = d.z.abs().lt(Fx8::splat(1e-4));
    let mut m = (x * x + z * z).lt(Fx8::splat(solid.far2 * 1.0005)) | near_z0;
    if let Region::Some(act) = &solid.region {
        let half = Fx8::splat(0.499 * solid.apart);
        let wrap = x.abs().gt(half) | z.abs().gt(half);
        let delta = V3x8::splat(act.delta);
        let dx = x - delta.dot(side);
        let dz = z - delta.dot(up);
        m = m & ((dx * dx + dz * dz).le(Fx8::splat(act.far2 * 1.005)) | wrap | near_z0);
    }
    m.bits()
}

#[inline(always)]
fn trace_line(solids: &[SolidPrep], single: Option<usize>, copy_hash: u32, i: u32, line: u32, hits: &mut Vec<HitRec>, pts: &mut Vec<V3>) {
    let h_line = hash::combine(copy_hash, line);
    let k = match single {
        Some(k) => k,
        None => {
            let lot = |k: usize| -hash::unit(hash::combine(h_line, 8 + k as u32)).max(1e-9).ln() / solids[k].area;
            let Some(k) = (0..solids.len()).filter(|&k| solids[k].area > 0.0).min_by(|&a, &b| lot(a).total_cmp(&lot(b))) else { return };
            k
        }
    };
    let solid = &solids[k];
    if matches!(solid.region, Region::Empty) {
        return;
    }
    let Some(mut ray) = solid.line([0, 1, 2, 3].map(|n| hash::unit(hash::combine(h_line, n)))) else { return };
    let (mut end, step) = (ray.tmax, 1e-4 * ray.tmax);
    let mut sub: Option<&(Shape, Vec<u32>)> = None;
    if let Region::Some(act) = &solid.region {
        let inv_d = v3(1.0 / ray.d.x, 1.0 / ray.d.y, 1.0 / ray.d.z);
        if ray_aabb(&ray, inv_d, &act.aabb).is_none() {
            return;
        }
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        act.bvh.any(&ray, |_| {}, |idx| {
            if let Some((a, b)) = ray_aabb(&ray, inv_d, &act.boxes[idx as usize]) {
                lo = lo.min(a);
                hi = hi.max(b);
            }
            false
        });
        if lo > hi {
            return;
        }
        ray.tmin = lo;
        ray.tmax = hi;
        end = hi;
        sub = act.sub.as_ref();
    }
    let (hit_shape, remap) = match sub {
        Some((s, r)) => (s, Some(r.as_slice())),
        None => (&*solid.shape, None),
    };
    while let (Some((u, v, raw_t)), _) = hit_shape.hit(&mut ray, 0.0) {
        let t = remap.map_or(raw_t, |r| r[raw_t as usize]);
        if ray.d.dot(solid.shape.mesh.face_normal(t as usize, 1.0).norm()).abs() > GRAZES {
            let p = pos_at(&solid.shape.mesh, &solid.xf, t as usize, u, v);
            hits.push(HitRec { p, i, line, solid: k as u32, tri: t, u, v });
            pts.push(p);
        }
        (ray.tmin, ray.tmax) = (ray.tmax + step, end);
    }
}

#[inline(always)]
fn trace_range(solids: &[SolidPrep], single: Option<usize>, copy: u32, i: u32, from: u32, to: u32, hits: &mut Vec<HitRec>, pts: &mut Vec<V3>) {
    if let Some(k) = single {
        let solid = &solids[k];
        let mut line = from;
        while line + 8 <= to {
            let mut mask = line_mask8(solid, copy, line);
            while mask != 0 {
                let l = mask.trailing_zeros();
                mask &= mask - 1;
                trace_line(solids, single, copy, i, line + l, hits, pts);
            }
            line += 8;
        }
        while line < to {
            trace_line(solids, single, copy, i, line, hits, pts);
            line += 1;
        }
    } else {
        for line in from..to {
            trace_line(solids, single, copy, i, line, hits, pts);
        }
    }
}

/// Place copies on `base`, optionally using `field` bounds to cull inactive surface regions.
pub(super) fn rooted_in(
    base: &Solid,
    reach: &[f32],
    field: Option<&Program>,
    keep: impl Fn(&[V3]) -> Vec<f32> + Sync,
    seed: u64,
) -> Vec<Option<Xf>> {
    let solids: Vec<SolidPrep> = base.group.solids().map(|(p, xf)| SolidPrep::new(p.shape.clone(), xf, field)).collect();
    let live: Vec<usize> = (0..solids.len()).filter(|&k| solids[k].area > 0.0).collect();
    if live.is_empty() || live.iter().all(|&k| matches!(solids[k].region, Region::Empty)) {
        return vec![None; reach.len()];
    }
    let single = (live.len() == 1).then(|| live[0]);
    let seed_mix = hash::combine(seed as u32, (seed >> 32) as u32);
    let mut spots = vec![None; reach.len()];
    if reach.iter().all(|&r| r < 0.0) {
        rooted_free(&solids, single, seed_mix, &keep, &mut spots);
        return spots;
    }
    let mut taken = Taken::new(reach);
    let mut open: Vec<usize> = (0..reach.len()).collect();
    let workers = par::threads().max(1);
    for round in 0..ROUNDS {
        let share = open.len().div_ceil(workers * 4).clamp(256, 2048);
        let found = par::map(open.len().div_ceil(share), |k| {
            let (mut hits, mut pts) = (Vec::new(), Vec::new());
            for &i in open.iter().skip(k * share).take(share) {
                let copy = hash::combine(seed_mix, i as u32);
                trace_range(&solids, single, copy, i as u32, round * LINES, (round + 1) * LINES, &mut hits, &mut pts);
            }
            let shares = keep(&pts);
            hits.into_iter()
                .zip(shares)
                .filter(|(h, s)| {
                    let copy = hash::combine(seed_mix, h.i);
                    hash::unit(hash::combine(hash::combine(copy, h.line), 5)) < *s
                })
                .map(|(h, _)| h)
                .collect::<Vec<_>>()
        });
        for h in found.into_iter().flatten() {
            let i = h.i as usize;
            if spots[i].is_none() && taken.is_free(h.p, reach[i]) {
                taken.take(h.p, reach[i]);
                let s = &solids[h.solid as usize];
                let n = normal_at(&s.shape.mesh, &s.inv_xf, h.tri as usize, h.u, h.v);
                spots[i] = Some(stand(h.p, n));
            }
        }
        open.retain(|&i| spots[i].is_none());
        if open.is_empty() {
            break;
        }
    }
    spots
}

/// Fast path when every `reach[i] < 0`: copies cannot block one another, so each
/// thread resolves its own slice independently in progressive line waves.
fn rooted_free(
    solids: &[SolidPrep],
    single: Option<usize>,
    seed_mix: u32,
    keep: &(impl Fn(&[V3]) -> Vec<f32> + Sync),
    spots: &mut [Option<Xf>],
) {
    let workers = par::threads().max(1);
    let chunk = spots.len().div_ceil(workers * 4).clamp(256, 2048);
    par::chunks_mut(spots, chunk, |c, out| {
        let start = c * chunk;
        let mut open: Vec<u32> = (0..out.len() as u32).collect();
        let (mut hits, mut pts) = (Vec::new(), Vec::new());
        let (mut from, mut step) = (0u32, 8u32);
        let flush = |hits: &mut Vec<HitRec>, pts: &mut Vec<V3>, out: &mut [Option<Xf>]| {
            if pts.is_empty() {
                return;
            }
            let shares = keep(pts);
            for (h, s) in hits.iter().zip(shares) {
                let local = (h.i - start as u32) as usize;
                if out[local].is_none() {
                    let copy = hash::combine(seed_mix, h.i);
                    if hash::unit(hash::combine(hash::combine(copy, h.line), 5)) < s {
                        let sp = &solids[h.solid as usize];
                        let n = normal_at(&sp.shape.mesh, &sp.inv_xf, h.tri as usize, h.u, h.v);
                        out[local] = Some(stand(h.p, n));
                    }
                }
            }
            hits.clear();
            pts.clear();
        };
        while from < TOTAL_LINES && !open.is_empty() {
            let to = (from + step).min(TOTAL_LINES);
            for &local in &open {
                let i = start as u32 + local;
                let copy = hash::combine(seed_mix, i);
                trace_range(solids, single, copy, i, from, to, &mut hits, &mut pts);
                if pts.len() >= 2048 {
                    flush(&mut hits, &mut pts, out);
                }
            }
            flush(&mut hits, &mut pts, out);
            open.retain(|&local| out[local as usize].is_none());
            from = to;
            step = (step * 2).min(512);
        }
    });
}
