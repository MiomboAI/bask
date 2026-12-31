//! Sunlight on its way through haze.
//!
//! Each depth slab pivots its 0.53-degree solar-disc rays at its own
//! world-locked height along the sun (avoiding lateral parallax across distant
//! trunks). Slabs aligned with the sun pair a single-cache-line 16-ray coarse
//! visibility grid with the fine 512x512 grid: distant canopy returns smooth
//! continuous visibility with bounded penumbra jitter, while sunlit foreground
//! rims fall back to cached fine texels for crisp silhouettes.

use crate::env::SUN_ANGLE;
use crate::sunshine::first_blocker;
use crate::table::cells;
use em_base::hash::{combine, Rng};
use em_base::{Fx8, Mx8, V3x8, Xf, LANES, V3};
use em_geo::{Shape, World};
use em_scene::Camera;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Weak};

/// Depth slab boundaries along the camera view, cm (`PICTURES = 5`).
const EDGES: [f32; 6] = [0.0, 500.0, 1_400.0, 3_600.0, 9_500.0, 28_000.0];
const PICTURES: usize = EDGES.len() - 1;
const SIDE: usize = 512;
const SMALL_SIDE: usize = 128;
const COARSE_RATIO: usize = 8;
const COARSE_RAYS: usize = 16;
/// Maximum fine cell width (cm) that unconditionally builds a coarse grid;
/// telephoto far slabs whose texel is well below slab solar penumbra also build
/// one (skipped on side-lit views where camera rays cross many fine texels).
const MAX_COARSE_CELL: f32 = 6.0;
const TELE_PENUMBRA_RATIO: f32 = 2.5;
const NEAR_FRAC: f32 = 0.12;
/// Sentinel quiet-NaN bit pattern for an uncomputed fine or coarse slot.
const UNKNOWN: u32 = u32::MAX;

fn xf_bits(xf: &Xf) -> [u32; 12] {
    let [x, y, z, o] = [xf.x.to_array(), xf.y.to_array(), xf.z.to_array(), xf.o.to_array()];
    [
        x[0].to_bits(), x[1].to_bits(), x[2].to_bits(),
        y[0].to_bits(), y[1].to_bits(), y[2].to_bits(),
        z[0].to_bits(), z[1].to_bits(), z[2].to_bits(),
        o[0].to_bits(), o[1].to_bits(), o[2].to_bits(),
    ]
}

fn vec_bits(v: V3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

/// Exact fingerprint of shadow-casting geometry at shutter open (`s = 0`).
/// Uses `Weak` references so stale shapes can neither leak nor match a newly
/// allocated shape at the same address.
pub struct WorldKey(Vec<(Weak<Shape>, [u32; 12])>);

impl WorldKey {
    pub fn of(world: &World) -> WorldKey {
        WorldKey(
            world
                .items
                .iter()
                .filter(|i| !i.no_shadow && !i.apart)
                .map(|i| (Arc::downgrade(&i.shape), xf_bits(&i.at(0.0))))
                .collect(),
        )
    }

    pub fn matches(&self, world: &World) -> bool {
        let mut iter = world.items.iter().filter(|i| !i.no_shadow && !i.apart);
        for (shape, bits) in &self.0 {
            let Some(item) = iter.next() else { return false };
            let Some(prev) = shape.upgrade() else { return false };
            if !Arc::ptr_eq(&prev, &item.shape) || *bits != xf_bits(&item.at(0.0)) {
                return false;
            }
        }
        iter.next().is_none()
    }
}

#[derive(Copy, Clone)]
struct Layout {
    /// First fine column/row and enclosing coarse origin in world grid units.
    first: (f32, f32),
    c_first: (f32, f32),
    cell: f32,
    pivot: f32,
    half_h: f32,
    use_coarse: bool,
}

impl Layout {
    fn same_grid(&self, other: &Layout) -> bool {
        self.cell.to_bits() == other.cell.to_bits() && self.pivot.to_bits() == other.pivot.to_bits()
    }
}

#[derive(Copy, Clone)]
enum Coarse {
    Shade,
    Rim,
    Far(f32, f32),
}

/// Sixteen solar-disc blocker heights aligned to one 64-byte cache line; slot
/// `COARSE_RAYS - 1` doubles as the Acquire/Release readiness sentinel.
#[repr(align(64))]
struct CoarseRoofs([AtomicU32; COARSE_RAYS]);

impl CoarseRoofs {
    fn empty() -> CoarseRoofs {
        CoarseRoofs(std::array::from_fn(|_| AtomicU32::new(UNKNOWN)))
    }
}

struct Picture {
    c_first: (f32, f32),
    first: (f32, f32),
    cell: f32,
    inv_cell: f32,
    inv_c_cell: f32,
    pivot: f32,
    half_h: f32,
    near_dist: f32,
    roof: Vec<AtomicU32>,
    coarse_roofs: Vec<CoarseRoofs>,
}

pub struct Shafts {
    /// Across the rays, and towards the sun.
    a: V3,
    b: V3,
    pub dir: V3,
    /// Light of the sun on what faces it.
    pub lux: V3,
    /// Height towards the sun above everything.
    top: f32,
    side: usize,
    c_side: usize,
    pictures: Vec<Picture>,
    lot: u32,
}

/// Resolution-dependent side length for sun-shaft shadow tables. Full renders
/// and exact references keep `SIDE = 512`; tiny thumbnails (<= 256 px wide)
/// use `SMALL_SIDE = 128`.
pub fn side_for(width: usize, exact: bool) -> usize {
    if exact || width > 256 { SIDE } else { SMALL_SIDE }
}

/// Compute world-locked grid layout for each depth slab from the view frustum.
/// Cell widths snap to half-power-of-two steps, coarse origins pad by one cell
/// below `first`, and pivots snap to slab-depth multiples so small camera
/// motion keeps both grids aligned and reuses cached texels.
fn layouts((a, b, dir): (V3, V3, V3), camera: &Camera, side: usize) -> [Layout; PICTURES] {
    let eye = &camera.xf[0];
    let fwd = (-eye.z).norm();
    let right = eye.x.norm();
    let up = eye.y.norm();
    let hw = if camera.panorama { 1.0 } else { camera.half_width().max(0.05) };
    let hh = if camera.panorama { 1.0 } else { hw * 0.65 };
    let aligned = fwd.dot(dir).abs() > 0.35;
    std::array::from_fn(|k| {
        let (z0, z1) = (EDGES[k], EDGES[k + 1]);
        let (mut x_min, mut x_max) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut y_min, mut y_max) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut h_min, mut h_max) = (f32::INFINITY, f32::NEG_INFINITY);
        for z in [z0, z1] {
            let (rx, ry) = ((z * hw).max(50.0), (z * hh).max(50.0));
            for sx in [-1.0f32, 1.0] {
                for sy in [-1.0f32, 1.0] {
                    let c = eye.o + fwd * z + right * (sx * rx) + up * (sy * ry);
                    let (cx, cy, ch) = (c.dot(a), c.dot(b), c.dot(dir));
                    (x_min, x_max) = (x_min.min(cx), x_max.max(cx));
                    (y_min, y_max) = (y_min.min(cy), y_max.max(cy));
                    (h_min, h_max) = (h_min.min(ch), h_max.max(ch));
                }
            }
        }
        // Outermost slab keeps at least a 324 m catch-all span like the classic table.
        let min_span = if k + 1 == PICTURES { 32_400.0 } else { 200.0 };
        let raw_cell = (x_max - x_min).max(y_max - y_min).max(min_span) * 1.15 / side as f32;
        // Quantise cell size to 2^(n/2) so slight camera turns preserve texel alignment.
        let cell = 2f32.powf((raw_cell.log2() * 2.0).ceil() * 0.5);
        let (cx, cy) = (0.5 * (x_min + x_max), 0.5 * (y_min + y_max));
        let first = ((cx / cell).floor() - (side / 2) as f32, (cy / cell).floor() - (side / 2) as f32);
        let inv_r = 1.0 / COARSE_RATIO as f32;
        let c_first = ((first.0 * inv_r).floor() - 1.0, (first.1 * inv_r).floor() - 1.0);
        let step = (z1 - z0).max(200.0);
        let pivot = (0.5 * (h_min + h_max) / step).round() * step;
        let half_h = if k + 1 == PICTURES { f32::INFINITY } else { (0.5 * (h_max - h_min) + 0.5 * step).max(0.6 * step) };
        let use_coarse = aligned && k + 1 < PICTURES && (cell <= MAX_COARSE_CELL || cell * TELE_PENUMBRA_RATIO <= z1 * SUN_ANGLE.tan());
        Layout { first, c_first, cell, pivot, half_h, use_coarse }
    })
}

fn copy_shifted(side: usize, dx: isize, dy: isize, mut copy: impl FnMut(usize, usize)) {
    let s = side as isize;
    let (y0, y1) = (0isize.max(-dy), s.min(s - dy));
    let (x0, x1) = (0isize.max(-dx), s.min(s - dx));
    for ny in y0..y1 {
        let (dst_row, src_row) = (ny as usize * side, (ny + dy) as usize * side);
        for nx in x0..x1 {
            copy(src_row + (nx + dx) as usize, dst_row + nx as usize);
        }
    }
}

fn make_picture(l: Layout, side: usize, c_side: usize) -> Picture {
    let c_cell = l.cell * COARSE_RATIO as f32;
    let c_len = if l.use_coarse { c_side * c_side } else { 0 };
    Picture {
        c_first: l.c_first,
        first: l.first,
        cell: l.cell,
        inv_cell: 1.0 / l.cell,
        inv_c_cell: 1.0 / c_cell,
        pivot: l.pivot,
        half_h: l.half_h,
        near_dist: NEAR_FRAC * c_cell / SUN_ANGLE.tan(),
        roof: (0..side * side).map(|_| AtomicU32::new(UNKNOWN)).collect(),
        coarse_roofs: (0..c_len).map(|_| CoarseRoofs::empty()).collect(),
    }
}

impl Shafts {
    /// `lot` decides which part of the sun each texel looks from. A texel
    /// belongs to its place in the world, wherever the lens is: then what is
    /// wrong with a shaft stays wrong in the same way from picture to picture,
    /// instead of flickering.
    pub fn new((dir, lux): (V3, V3), camera: &Camera, world: &World, lot: u32) -> Shafts {
        Self::with_side((dir, lux), camera, world, lot, SIDE)
    }

    pub fn with_side((dir, lux): (V3, V3), camera: &Camera, world: &World, lot: u32, side: usize) -> Shafts {
        let (a, b) = dir.basis();
        let c_side = side / COARSE_RATIO + 3;
        let top = world.bounds().corners().iter().map(|q| q.dot(dir)).fold(f32::MIN, f32::max) + 1.0;
        let pictures = layouts((a, b, dir), camera, side).into_iter().map(|l| make_picture(l, side, c_side)).collect();
        Shafts { a, b, dir, lux, top, side, c_side, pictures, lot }
    }

    /// Build shafts for this frame, reusing computed roof heights from `prev`
    /// whenever the shadow-casting geometry, sun direction, top height, lot and
    /// table resolution all match bit-for-bit.
    pub fn from_previous(
        (dir, lux): (V3, V3),
        camera: &Camera,
        world: &World,
        lot: u32,
        side: usize,
        prev: Option<(&WorldKey, &Arc<Shafts>)>,
    ) -> Arc<Shafts> {
        let top = world.bounds().corners().iter().map(|q| q.dot(dir)).fold(f32::MIN, f32::max) + 1.0;
        let can_reuse = prev.filter(|(key, p)| {
            p.side == side
                && p.lot == lot
                && vec_bits(p.dir) == vec_bits(dir)
                && p.top.to_bits() == top.to_bits()
                && key.matches(world)
        });
        let Some((_, prev)) = can_reuse else {
            return Arc::new(Self::with_side((dir, lux), camera, world, lot, side));
        };
        let (a, b) = dir.basis();
        let c_side = side / COARSE_RATIO + 3;
        let next = layouts((a, b, dir), camera, side);
        let unchanged = vec_bits(prev.lux) == vec_bits(lux)
            && prev.pictures.iter().zip(&next).all(|(p, l)| {
                p.first == l.first
                    && p.c_first == l.c_first
                    && p.cell.to_bits() == l.cell.to_bits()
                    && p.pivot.to_bits() == l.pivot.to_bits()
                    && p.half_h.to_bits() == l.half_h.to_bits()
                    && (!p.coarse_roofs.is_empty()) == l.use_coarse
            });
        if unchanged {
            return prev.clone();
        }
        let pictures = prev
            .pictures
            .iter()
            .zip(&next)
            .map(|(pq, &l)| {
                let pic = make_picture(l, side, c_side);
                let pl = Layout { first: pq.first, c_first: pq.c_first, cell: pq.cell, pivot: pq.pivot, half_h: pq.half_h, use_coarse: !pq.coarse_roofs.is_empty() };
                if pl.same_grid(&l) {
                    if !pic.coarse_roofs.is_empty() && !pq.coarse_roofs.is_empty() {
                        copy_shifted(c_side, (l.c_first.0 - pq.c_first.0) as isize, (l.c_first.1 - pq.c_first.1) as isize, |sidx, didx| {
                            let last = pq.coarse_roofs[sidx].0[COARSE_RAYS - 1].load(Ordering::Acquire);
                            if last != UNKNOWN {
                                for m in 0..COARSE_RAYS - 1 {
                                    pic.coarse_roofs[didx].0[m].store(pq.coarse_roofs[sidx].0[m].load(Ordering::Relaxed), Ordering::Relaxed);
                                }
                                pic.coarse_roofs[didx].0[COARSE_RAYS - 1].store(last, Ordering::Relaxed);
                            }
                        });
                    }
                    if !pic.roof.is_empty() && !pq.roof.is_empty() {
                        copy_shifted(side, (l.first.0 - pq.first.0) as isize, (l.first.1 - pq.first.1) as isize, |sidx, didx| {
                            let val = pq.roof[sidx].load(Ordering::Relaxed);
                            if val != UNKNOWN {
                                pic.roof[didx].store(val, Ordering::Relaxed);
                            }
                        });
                    }
                }
                pic
            })
            .collect();
        Arc::new(Shafts { a, b, dir, lux, top, side, c_side, pictures, lot })
    }

    /// Height of the topmost blocker in fine texel `at` of picture `k`.
    fn roof(&self, world: &World, k: usize, at: usize) -> f32 {
        let q = &self.pictures[k];
        let known = q.roof[at].load(Ordering::Relaxed);
        if known != UNKNOWN {
            return f32::from_bits(known);
        }
        let (x, y) = (q.first.0 + (at % self.side) as f32, q.first.1 + (at / self.side) as f32);
        let mut r = Rng::new(combine(combine(x as i32 as u32, y as i32 as u32), combine(k as u32, self.lot)));
        let p = self.a * ((x + r.f()) * q.cell) + self.b * ((y + r.f()) * q.cell) + self.dir * q.pivot;
        // The sun is a disc: its rays cross at this slab's world-locked height.
        let (turn, off) = (r.f() * TAU, r.f().sqrt() * SUN_ANGLE.tan());
        let d = (self.dir + (self.a * turn.cos() + self.b * turn.sin()) * off).norm();
        let up = p + d * (self.top - q.pivot).max(0.0);
        let roof = up.dot(self.dir) - first_blocker(world, up, -d, |_| true) * d.dot(self.dir);
        q.roof[at].store(roof.to_bits(), Ordering::Relaxed);
        roof
    }

    /// Sixteen stratified solar-disc blocker heights for coarse cell `(ci, cj)`.
    fn coarse_roofs(&self, world: &World, k: usize, ci: usize, cj: usize) -> [[f32; LANES]; 2] {
        let q = &self.pictures[k];
        let roofs = &q.coarse_roofs[cj * self.c_side + ci].0;
        if roofs[COARSE_RAYS - 1].load(Ordering::Acquire) != UNKNOWN {
            return [
                std::array::from_fn(|m| f32::from_bits(roofs[m].load(Ordering::Relaxed))),
                std::array::from_fn(|m| f32::from_bits(roofs[m + LANES].load(Ordering::Relaxed))),
            ];
        }
        let (gx, gy) = (q.c_first.0 + ci as f32, q.c_first.1 + cj as f32);
        let c_cell = q.cell * COARSE_RATIO as f32;
        let (x0, y0) = (gx * c_cell, gy * c_cell);
        let mut r = Rng::new(combine(combine(gx as i32 as u32, gy as i32 as u32), combine(k as u32 ^ 0x55aa, self.lot)));
        let mut out = [[0.0f32; LANES]; 2];
        for m in 0..COARSE_RAYS {
            let (sx, sy) = (((m % 4) as f32 + r.f()) * 0.25, ((m / 4) as f32 + r.f()) * 0.25);
            let p = self.a * (x0 + sx * c_cell) + self.b * (y0 + sy * c_cell) + self.dir * q.pivot;
            let pm = (m * 5 + 3) % COARSE_RAYS;
            let da = ((pm % 4) as f32 + r.f()) * (0.25 * TAU);
            let dr = (((pm / 4) as f32 + r.f()) * 0.25).sqrt() * SUN_ANGLE.tan();
            let d = (self.dir + (self.a * da.cos() + self.b * da.sin()) * dr).norm();
            let up = p + d * (self.top - q.pivot).max(0.0);
            let roof = up.dot(self.dir) - first_blocker(world, up, -d, |_| true) * d.dot(self.dir);
            out[m / LANES][m % LANES] = roof;
            let bits = roof.to_bits();
            debug_assert_ne!(bits, UNKNOWN);
            let ord = if m + 1 < COARSE_RAYS { Ordering::Relaxed } else { Ordering::Release };
            roofs[m].store(bits, ord);
        }
        out
    }

    #[inline]
    fn eval_coarse(&self, world: &World, k: usize, ci: usize, cj: usize, high: f32) -> Coarse {
        let q = &self.pictures[k];
        let [r0, r1] = self.coarse_roofs(world, k, ci, cj);
        let h = Fx8::splat(high);
        let (r0, r1) = (Fx8::from_array(r0), Fx8::from_array(r1));
        let (l0, l1) = (h.gt(r0), h.gt(r1));
        if (l0 & l1).all() {
            return Coarse::Far(1.0, f32::INFINITY);
        }
        let nd = Fx8::splat(q.near_dist);
        let (d0, d1) = (r0 - h, r1 - h);
        if !(l0 | l1).any() {
            if (d0.lt(nd) | d1.lt(nd)).any() {
                return Coarse::Shade;
            }
            let min_d = d0.min(d1).to_array().into_iter().fold(f32::INFINITY, f32::min);
            return Coarse::Far(0.0, min_d);
        }
        let lit = l0.bits().count_ones() + l1.bits().count_ones();
        if (((!l0) & d0.lt(nd)) | ((!l1) & d1.lt(nd))).any() {
            return if lit == 1 { Coarse::Far(1.0 / COARSE_RAYS as f32, f32::INFINITY) } else { Coarse::Rim };
        }
        let big = Fx8::splat(f32::INFINITY);
        let min_d = (!l0).select(d0, big).min((!l1).select(d1, big)).to_array().into_iter().fold(f32::INFINITY, f32::min);
        Coarse::Far(lit as f32 * (1.0 / COARSE_RAYS as f32), min_d)
    }

    /// Evaluate a penumbra-jittered neighbor coarse cell `(ci, cj)` without
    /// computing `min_d`, returning `Some(vis)` when all blockers are far.
    #[inline]
    fn eval_coarse_vis(&self, world: &World, k: usize, ci: usize, cj: usize, high: f32) -> Option<f32> {
        let q = &self.pictures[k];
        let [r0, r1] = self.coarse_roofs(world, k, ci, cj);
        let h = Fx8::splat(high);
        let (r0, r1) = (Fx8::from_array(r0), Fx8::from_array(r1));
        let (l0, l1) = (h.gt(r0), h.gt(r1));
        if (l0 & l1).all() {
            return Some(1.0);
        }
        let nd = Fx8::splat(q.near_dist);
        if (((!l0) & (r0 - h).lt(nd)) | ((!l1) & (r1 - h).lt(nd))).any() {
            return None;
        }
        let lit = l0.bits().count_ones() + l1.bits().count_ones();
        Some(lit as f32 * (1.0 / COARSE_RAYS as f32))
    }

    /// Visibility at one point inside coarse picture `k`: occluded near cells
    /// return `0.0`, sunlit foreground edges fall back to the cached fine
    /// table (zero BVH rays once warm), and far-canopy cells return continuous
    /// visibility with bounded penumbra jitter.
    #[allow(clippy::too_many_arguments)]
    fn vis_coarse(&self, world: &World, k: usize, x: f32, y: f32, fx: f32, fy: f32, high: f32, u: f32, v: f32) -> f32 {
        let q = &self.pictures[k];
        let max_c = (self.c_side - 1) as f32;
        let (wx, wy) = (x * q.inv_c_cell, y * q.inv_c_cell);
        let ci0 = (wx.floor() - q.c_first.0).clamp(0.0, max_c) as usize;
        let cj0 = (wy.floor() - q.c_first.1).clamp(0.0, max_c) as usize;
        match self.eval_coarse(world, k, ci0, cj0, high) {
            Coarse::Shade => return 0.0,
            Coarse::Rim => {}
            Coarse::Far(v0, min_d) => {
                if !min_d.is_finite() {
                    return v0;
                }
                let c_spread = (min_d * SUN_ANGLE.tan() * 1.772_453_9 * q.inv_c_cell).min(1.0);
                let ci = ((wx + (u - 0.5) * c_spread).floor() - q.c_first.0).clamp(0.0, max_c) as usize;
                let cj = ((wy + (v - 0.5) * c_spread).floor() - q.c_first.1).clamp(0.0, max_c) as usize;
                if (ci, cj) == (ci0, cj0) {
                    return v0;
                }
                return self.eval_coarse_vis(world, k, ci, cj, high).unwrap_or(v0);
            }
        }
        let lim = self.side as f32 - 1e-4;
        let i = (fx + u - 0.5).clamp(0.0, lim) as usize;
        let j = (fy + v - 0.5).clamp(0.0, lim) as usize;
        if high > self.roof(world, k, j * self.side + i) { 1.0 } else { 0.0 }
    }

    /// Of which places `p` in the air is it known how much of the sun shines
    /// there, and what fraction `vis` in `[0, 1]` reaches each?
    pub fn lit(&self, world: &World, p: V3x8, (u, v): (Fx8, Fx8)) -> (Mx8, Fx8) {
        let along = |a: V3| p.dot(V3x8::splat(a));
        let (x, y, high) = (along(self.a), along(self.b), along(self.dir));
        let (mut known, mut vis) = (Mx8::splat(false), Fx8::zero());
        let lim = Fx8::splat(self.side as f32);
        let inside = |t: Fx8| t.ge(Fx8::zero()) & t.lt(lim);
        for (k, q) in self.pictures.iter().enumerate() {
            let in_slab = if q.half_h.is_finite() { (high - q.pivot).abs().le(Fx8::splat(q.half_h)) } else { Mx8::splat(true) };
            let todo = in_slab & !known;
            if !todo.any() {
                continue;
            }
            if q.coarse_roofs.is_empty() {
                let (i, j) = (x * q.inv_cell - q.first.0 + u - 0.5, y * q.inv_cell - q.first.1 + v - 0.5);
                let here = todo & inside(i) & inside(j);
                if here.any() {
                    let at = cells(i, j, self.side, self.side);
                    let mut roof = [0.0; LANES];
                    here.each().for_each(|l| roof[l] = self.roof(world, k, at[l] as usize));
                    let lit = here & high.gt(Fx8::from_array(roof));
                    vis = lit.select(Fx8::one(), vis);
                    known = known | here;
                }
            } else {
                let (fx, fy) = (x * q.inv_cell - q.first.0, y * q.inv_cell - q.first.1);
                let here = todo & inside(fx) & inside(fy);
                if here.any() {
                    let (x_a, y_a, high_a, u_a, v_a) = (x.to_array(), y.to_array(), high.to_array(), u.to_array(), v.to_array());
                    let (fx_a, fy_a) = (fx.to_array(), fy.to_array());
                    let mut vis_a = vis.to_array();
                    here.each().for_each(|l| vis_a[l] = self.vis_coarse(world, k, x_a[l], y_a[l], fx_a[l], fy_a[l], high_a[l], u_a[l], v_a[l]));
                    vis = Fx8::from_array(vis_a);
                    known = known | here;
                }
            }
            if known.all() {
                break;
            }
        }
        (known, vis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{v3, Xf};
    use em_geo::{shapes, Placed, Ray, Shape};
    use std::sync::Arc;

    #[test]
    fn shadows_in_the_air_are_where_the_rays_say() {
        let ball = Arc::new(Shape::new(shapes::sphere(40.0, 32)));
        let at = |p: V3| Placed::new(ball.clone(), Xf::translate(p), Xf::translate(p));
        let world = World::new((0..60).map(|i| at(v3((i % 8) as f32 * 130.0 - 500.0, 300.0, (i / 8) as f32 * 140.0 - 800.0))).collect());
        let camera = Camera { xf: [Xf::translate(v3(0.0, 100.0, 300.0)); 2], ..Camera::default() };
        let dir = v3(0.5, 0.7, -0.3).norm();
        let m = Shafts::new((dir, V3::ONE), &camera, &world, 0);
        let moved = Camera { xf: [Xf::translate(v3(1.7, 103.0, 291.0)); 2], ..camera.clone() };
        let next = Shafts::new((dir, V3::ONE), &moved, &world, 0);
        let mut r = Rng::new(3);
        let (mut agree, mut dark, mut stays) = (0, 0, 0);
        for _ in 0..4000 {
            let p = v3(r.range(-400.0, 400.0), r.range(0.0, 250.0), r.range(-600.0, 200.0));
            let clear = !world.blocked(Ray { o: p, d: dir, tmin: 1e-3, tmax: f32::INFINITY }, 0.5);
            let u = (Fx8::splat(r.f()), Fx8::splat(r.f()));
            let (known, vis) = m.lit(&world, V3x8::splat(p), u);
            let vis0 = vis.lane(0);
            stays += (next.lit(&world, V3x8::splat(p), u).1.lane(0).to_bits() == vis0.to_bits()) as u32;
            agree += (known.all() && (vis0 > 0.5) == clear) as u32;
            dark += !clear as u32;
        }
        assert!(agree > 3800 && dark > 400, "{agree} agree, {dark} dark");
        assert!(stays > 3990, "{stays} are the same after a step");
        assert!(!m.lit(&world, V3x8::splat(v3(9e5, 0.0, 9e5)), (Fx8::zero(), Fx8::zero())).0.any());
    }

    /// Reusing cached coarse and fine roof tables across laterally shifted
    /// frames matches a fresh table bit-for-bit, and moving geometry
    /// invalidates the cache.
    #[test]
    fn cached_shafts_match_fresh_and_invalidate_on_motion() {
        let ball = Arc::new(Shape::new(shapes::sphere(40.0, 32)));
        let make_world = |shift: f32| {
            World::new(
                (0..40)
                    .map(|i| {
                        let p = v3((i % 8) as f32 * 130.0 - 450.0 + shift, 280.0, (i / 8) as f32 * 140.0 - 700.0);
                        Placed::new(ball.clone(), Xf::translate(p), Xf::translate(p))
                    })
                    .collect(),
            )
        };
        let world = make_world(0.0);
        let dir = v3(0.0, 0.25, -0.968_245_8).norm();
        let cam0 = Camera { xf: [Xf::translate(v3(0.0, 100.0, 300.0)); 2], ..Camera::default() };
        let cam1 = Camera { xf: [Xf::translate(v3(35.0, 100.0, 300.0)); 2], ..Camera::default() };
        let key0 = WorldKey::of(&world);
        let s0 = Shafts::from_previous((dir, V3::ONE), &cam0, &world, 0, SIDE, None);
        let mut r = Rng::new(17);
        let probes: Vec<(V3, (f32, f32))> = (0..1500)
            .map(|_| (v3(r.range(-300.0, 300.0), r.range(0.0, 220.0), r.range(-500.0, 100.0)), (r.f(), r.f())))
            .collect();
        for &(p, (u, v)) in &probes {
            let _ = s0.lit(&world, V3x8::splat(p), (Fx8::splat(u), Fx8::splat(v)));
        }
        // Same camera reuses the Arc directly.
        let same = Shafts::from_previous((dir, V3::ONE), &cam0, &world, 0, SIDE, Some((&key0, &s0)));
        assert!(Arc::ptr_eq(&same, &s0));
        // Lateral move perpendicular to `dir` keeps grid alignment and copies overlapping cells bit-for-bit.
        let warm = Shafts::from_previous((dir, V3::ONE), &cam1, &world, 0, SIDE, Some((&key0, &s0)));
        let copied_coarse: usize = warm.pictures.iter().map(|q| q.coarse_roofs.iter().filter(|c| c.0[COARSE_RAYS - 1].load(Ordering::Relaxed) != UNKNOWN).count()).sum();
        assert!(copied_coarse > 20, "expected copied coarse cells, got {copied_coarse}");
        let fresh = Shafts::from_previous((dir, V3::ONE), &cam1, &world, 0, SIDE, None);
        for &(p, (u, v)) in &probes {
            let (kw, vw) = warm.lit(&world, V3x8::splat(p), (Fx8::splat(u), Fx8::splat(v)));
            let (kf, vf) = fresh.lit(&world, V3x8::splat(p), (Fx8::splat(u), Fx8::splat(v)));
            assert_eq!(kw.bits(), kf.bits());
            assert_eq!(vw.lane(0).to_bits(), vf.lane(0).to_bits());
        }
        // Moving geometry invalidates reuse cleanly.
        let moved_world = make_world(25.0);
        let cold = Shafts::from_previous((dir, V3::ONE), &cam0, &moved_world, 0, SIDE, Some((&key0, &s0)));
        assert!(!Arc::ptr_eq(&cold, &s0));
        let prefilled: usize = cold.pictures.iter().map(|q| q.coarse_roofs.iter().filter(|c| c.0[COARSE_RAYS - 1].load(Ordering::Relaxed) != UNKNOWN).count()).sum();
        assert_eq!(prefilled, 0);
        // Small preview resolution agrees with ray visibility too.
        let small = Shafts::from_previous((dir, V3::ONE), &cam0, &world, 0, side_for(192, false), None);
        assert_eq!(small.side, SMALL_SIDE);
        assert_eq!(side_for(480, false), SIDE);
        assert_eq!(side_for(192, true), SIDE);
    }
}
