//! The shape of heaped clouds: where there are droplets, and how many.
//!
//! A sheet of them grows from one level, the height at which rising air begins
//! to condense. Each heap is a rounded body on that level. Where it still grows
//! it is covered with bubbles upon bubbles and has a hard edge; elsewhere dry
//! air has mixed in and it dissolves into rags one can see through. Such an
//! edge is as rough at one scale as at any other, down to the finest that a
//! picture shows (Lovejoy 1982), and this is what tells a cloud from a cut-out.

use super::light::BESIDE;
use super::march::{Detail, Droplets};
use super::noise::{cells_near_sq, gradient3, gradient_xz, NOISE_MOST};
use super::{reach, FAR};
use em_base::hash::Rng;
use em_base::simd::columns4;
use em_base::{hash, par, v3, Fx8, Ix8, Mx8, V3x8, V3};
use std::sync::Arc;

/// Heaps leave the disc of the sun free if they end this far beside the way to
/// it: per distance, and for the bubbles that stand out from them.
const CLEAR: (f32, f32) = (0.015, 0.25);
/// How far bubbles and rags stand out from the smooth body at most, in units of
/// the distance between heaps.
const OUT: f32 = 0.42;
/// How far rags hang below the level that heaps stand on, in the same units.
const HANG: f32 = 0.06;
/// Exponent of the mean that joins neighbouring heaps, as a power of two.
const JOIN: usize = 3;
/// Layers of rags: each is twice as fine as the one before.
const RAGS: u32 = 8;
/// Which of all the ways heaps could stand: one that leaves something to see on
/// every side, some of it close to where a low sun is put.
const LAYOUT: u32 = 6;

/// Largest radius of a heap in units of the distance between them.
const LARGE: f32 = 0.6;
/// Length of a step in a heap, in the same units.
const FINE: f32 = 0.007;

fn splat(v: f32) -> Fx8 {
    Fx8::splat(v)
}

/// Safe clearance (in cell units) from the nearest heap surface beyond which
/// gradient bending, smooth blending and bubbles/rags cannot produce droplets.
/// Accounts for bend (empirically < 0.72 cells) plus smooth-join margin (0.56).
const CLEAR_MARGIN: f32 = 1.35;

/// Minimum distance in cell units from any point in cell `(x, y)` (the unit
/// square `[x, x + 1] x [y, y + 1]`) to the surface of the nearest heap.
fn surface_gap(all: &[Heap], side: usize) -> Vec<f32> {
    let half = (side / 2) as f32;
    let occ: Vec<bool> = all.iter().map(|h| h.0[2] > 0.0).collect();
    let mut out = distance_field(&occ, side);
    // For far cells, subtract cell-diagonal (sqrt(2)) and largest heap radius.
    for d in &mut out {
        *d = (*d - (std::f32::consts::SQRT_2 + LARGE)).max(0.0);
    }
    // For cells within 4 cells of any heap, compute the tight distance from the
    // cell square to each nearby heap circle.
    for j in 0..side {
        for i in 0..side {
            if out[j * side + i] >= 2.0 {
                continue;
            }
            let (x0, x1) = (i as f32 - half, i as f32 + 1.0 - half);
            let (z0, z1) = (j as f32 - half, j as f32 + 1.0 - half);
            let mut best = f32::INFINITY;
            for y in j.saturating_sub(4)..=(j + 4).min(side - 1) {
                for x in i.saturating_sub(4)..=(i + 4).min(side - 1) {
                    let [mx, mz, r, _] = all[y * side + x].0;
                    if r <= 0.0 {
                        continue;
                    }
                    let dx = (x0 - mx).max(0.0).max(mx - x1);
                    let dz = (z0 - mz).max(0.0).max(mz - z1);
                    best = best.min(dx.hypot(dz) - r);
                }
            }
            out[j * side + i] = best.max(0.0);
        }
    }
    out
}

/// Exact Euclidean distance, in cell units, from each cell of a `side x side`
/// lattice to the nearest cell where `busy` is true.
fn distance_field(busy: &[bool], side: usize) -> Vec<f32> {
    const INF: f32 = 1e12;
    let mut g = vec![INF; side * side];
    for x in 0..side {
        let mut d = INF;
        for y in 0..side {
            d = if busy[y * side + x] { 0.0 } else { d + 1.0 };
            g[y * side + x] = d * d;
        }
        let mut d = INF;
        for y in (0..side).rev() {
            d = if busy[y * side + x] { 0.0 } else { d + 1.0 };
            let d2 = d * d;
            if d2 < g[y * side + x] {
                g[y * side + x] = d2;
            }
        }
    }
    let mut out = vec![0.0f32; side * side];
    let mut v = vec![0usize; side];
    let mut z = vec![0.0f32; side + 1];
    for y in 0..side {
        let row = &g[y * side..(y + 1) * side];
        let mut k = 0usize;
        v[0] = 0;
        z[0] = -INF;
        z[1] = INF;
        for q in 1..side {
            let fq = row[q];
            if fq >= INF * 0.5 {
                continue;
            }
            loop {
                let p = v[k];
                let fp = row[p];
                let s = if fp >= INF * 0.5 {
                    -INF
                } else {
                    ((fq + (q * q) as f32) - (fp + (p * p) as f32)) / (2.0 * (q as f32 - p as f32))
                };
                if s <= z[k] {
                    if k == 0 {
                        v[0] = q;
                        z[0] = -INF;
                        z[1] = INF;
                        break;
                    }
                    k -= 1;
                } else {
                    k += 1;
                    v[k] = q;
                    z[k] = s;
                    z[k + 1] = INF;
                    break;
                }
            }
        }
        let mut k = 0usize;
        for q in 0..side {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            let dx = q as f32 - p as f32;
            let d2 = dx * dx + row[p];
            out[y * side + q] = if d2 >= INF * 0.5 { side as f32 } else { d2.sqrt() };
        }
    }
    out
}

/// Conservative upper bound on `q.y` (in cell units above `base`) at which any
/// heap reachable from cell `(x, y)` after horizontal bending can lift `depth`
/// above `-OUT`.
fn ceiling_field(all: &[Heap], side: usize) -> Vec<f32> {
    let mut out = vec![-1.0f32; side * side];
    for j in 0..side {
        for i in 0..side {
            let mut ceil = -1.0f32;
            for y in j.saturating_sub(2)..=(j + 2).min(side - 1) {
                for x in i.saturating_sub(2)..=(i + 2).min(side - 1) {
                    let [_, _, r, slim] = all[y * side + x].0;
                    if r > 0.0 {
                        // Even with nine equal heaps in the smooth join,
                        // `depth > -OUT` requires `far < r + 0.56`.
                        ceil = ceil.max((1.25 * r + 0.58) / slim);
                    }
                }
            }
            out[j * side + i] = ceil;
        }
    }
    out
}

/// Upper bound on the positive addition of `layers` of bubbles to `depth`.
#[inline(always)]
fn bubbles_most(layers: u32) -> f32 {
    if layers == 0 {
        return 0.0;
    }
    // 0.32 * 0.36 * 1.15 * (1 - 0.6^layers) / (1 - 0.6)
    0.3312 * (1.0 - em_base::power(0.6, layers as i32))
}

/// A heap that stands at `x` and `z`, with radius `r`, all in units of the
/// distance between heaps. Where none stands `r` is 0.
#[derive(Copy, Clone)]
#[repr(align(16))]
struct Heap([f32; 4]);

/// Sun-independent heap layout and distance field for one cloud layer, shared
/// across frames of a shot as the sun moves.
pub struct HeapsBase {
    base: f32,
    size: f32,
    tall: f32,
    side: usize,
    uncut: Vec<Heap>,
    gap: Arc<Vec<f32>>,
    ceiling: Arc<Vec<f32>>,
}

impl HeapsBase {
    pub fn new(base: f32, size: f32, tall: f32, cover: f32, far: f32) -> Arc<HeapsBase> {
        let half = (far / size).ceil() as i32 + 1;
        let side = 2 * half as usize + 1;
        let row = |j: usize| {
            let heap = |i: usize| {
                let (i, j) = (i as i32 - half, j as i32 - half);
                let mut r = Rng::new(hash::combine(hash::combine(LAYOUT, i as u32), j as u32));
                let (x, z) = (i as f32 + r.f(), j as f32 + r.f());
                // Heaps gather in streets and leave wide gaps elsewhere, where
                // they are smaller.
                let crowd = gradient3::<false>(V3x8::splat(v3(x * 0.21, 25.3, z * 0.21))).0.lane(0);
                let share = ((crowd * 0.8 + cover - r.f()) * 5.0).clamp(0.0, 1.0);
                // Many small ones, few large.
                let u = r.f();
                let wide = LARGE * (0.25 + 0.75 * u * u) * (0.75 + 0.5 * cover) * share;
                let wide = if wide > 0.07 { wide } else { 0.0 };
                Heap([x, z, wide, 1.0 / ((0.7 * u + 0.65) * tall)])
            };
            (0..side).map(heap).collect::<Vec<_>>()
        };
        let uncut = par::map(side, row).concat();
        let gap = Arc::new(surface_gap(&uncut, side));
        let ceiling = Arc::new(ceiling_field(&uncut, side));
        Arc::new(HeapsBase { base, size, tall, side, uncut, gap, ceiling })
    }
}

/// A sheet of heaped clouds. Lengths are in kilometres.
pub struct Heaps {
    /// Height of the level they grow from.
    base: f32,
    /// Distance between neighbours.
    size: f32,
    /// Height of a heap relative to its radius.
    tall: f32,
    /// One for every cell of a square lattice around the eye, `side` cells wide.
    all: Vec<Heap>,
    /// Conservative minimum distance, in cell units, from each cell square to
    /// the surface of the nearest uncut heap. Sharing the uncut distance field
    /// keeps empty-space steps bit-identical outside the sun-clearing cone.
    gap: Arc<Vec<f32>>,
    /// Conservative maximum height `q.y` in cell units reachable by any uncut
    /// heap within two cells of each lattice square.
    ceiling: Arc<Vec<f32>>,
    /// Horizontal exclusion circles `(x_km, z_km, rad_km)` around heaps clipped
    /// for `to_sun`; rays clear of all of them match the uncut layout exactly.
    cut: Vec<(f32, f32, f32)>,
    to_sun: V3,
    side: usize,
}

impl Heaps {
    /// Heaps as far as `far` km that grow from the height `base`. They take
    /// `cover` of the places there are, but leave the disc of the sun free.
    #[cfg(test)]
    pub fn new(base: f32, size: f32, tall: f32, cover: f32, to_sun: V3, far: f32) -> Heaps {
        Heaps::from_base(&HeapsBase::new(base, size, tall, cover, far), to_sun)
    }

    /// Derive a sun-cleared heap sheet from a shared sun-independent layout.
    pub fn from_base(layout: &Arc<HeapsBase>, to_sun: V3) -> Heaps {
        let mut all = layout.uncut.clone();
        let mut cut = Vec::new();
        let base_cells = layout.base / layout.size;
        for h in &mut all {
            let wide = h.0[2];
            if wide <= 0.0 {
                continue;
            }
            let (x, z) = (h.0[0], h.0[1]);
            // Those that would hide the sun stay smaller, or away if little
            // would be left of them.
            let at = v3(x, base_cells, z);
            let along = at.dot(to_sun).max(0.0);
            let room = (at.len2() - along * along).max(0.0).sqrt() - along * CLEAR.0 - CLEAR.1;
            let kept = if room > 0.6 * wide { wide.min(room) } else { 0.0 };
            if kept != wide {
                h.0[2] = kept;
                // Cover smooth-join radius (wide + 1), max bend (0.72), ambient
                // probe reach (0.87) and cell margin so neither `march` nor
                // `±side` probes can touch a modified heap.
                cut.push((x * layout.size, z * layout.size, (wide + 2.8) * layout.size));
            }
        }
        Heaps {
            base: layout.base,
            size: layout.size,
            tall: layout.tall,
            all,
            gap: layout.gap.clone(),
            ceiling: layout.ceiling.clone(),
            cut,
            to_sun,
            side: layout.side,
        }
    }

    /// How deep `q` (in units of `size`, above `base`) lies below the smooth
    /// outline of the heaps, in units of `size`; negative outside. Every lane is
    /// independent of its neighbours in the packet.
    fn depth(&self, q: V3x8) -> Fx8 {
        let most = self.side as f32 - 2.0;
        let half = (self.side / 2) as f32;
        let cell = |x: Fx8| (x.floor() + half).clamp(1.0, most).to_int();
        let (gx, gz) = (cell(q.x).to_array(), cell(q.z).to_array());
        let idx: [usize; 8] = std::array::from_fn(|l| gz[l] as usize * self.side + gx[l] as usize);
        let ceil = Fx8::from_array(idx.map(|i| self.ceiling[i]));
        let above = q.y.gt(ceil);
        let clear = Fx8::from_array(idx.map(|i| self.gap[i])).gt(splat(CLEAR_MARGIN)) | above;
        let clear_depth = (splat(-OUT) - (q.y - ceil).max(Fx8::zero()) * (1.0 / (1.35 * self.tall))).max(splat(-1.0));
        if clear.all() {
            return clear_depth;
        }
        let (bx0, bz0) = gradient_xz(q * 0.8 + V3x8::splat(v3(3.7, 0.0, 9.1)));
        let (bx1, bz1) = gradient_xz(q * 2.3 + V3x8::splat(v3(-1.9, 6.3, 2.2)));
        let (x, z) = (q.x + bx0 * 0.16 + bx1 * 0.04, q.z + bz0 * 0.16 + bz1 * 0.04);
        let first = (cell(z) * Ix8::splat(self.side as i32) + cell(x)).to_array();
        let mut sum = Fx8::zero();
        for k in 0..9 {
            let next = (k / 3) * self.side as i32 + k % 3 - self.side as i32 - 1;
            let [mx, mz, r, slim] = columns4(first.map(|i| &self.all[(i + next) as usize].0));
            let has = r.gt(Fx8::zero());
            if !has.any() {
                continue;
            }
            let (dx, dz) = (x - mx, z - mz);
            // Widest somewhat above the level they stand on.
            let dy = q.y * slim - r * 0.25;
            let far2 = dx * dx + dz * dz + dy * dy;
            let lim = r + 1.0;
            if !(has & far2.lt(lim * lim)).any() {
                continue;
            }
            let far = far2.sqrt();
            let mut near = has.select((lim - far).max(Fx8::zero()), Fx8::zero());
            for _ in 0..JOIN {
                near = near * near;
            }
            sum += near;
        }
        if !sum.gt(Fx8::zero()).any() {
            return clear.select(clear_depth, splat(-1.0));
        }
        for _ in 0..JOIN {
            sum = sum.sqrt();
        }
        clear.select(clear_depth, sum - 1.0)
    }

    /// What is too small to be told from its neighbours: rags where a cloud
    /// dissolves, and still finer bubbles where it is `hard`. Stops early once
    /// every active lane is guaranteed to saturate both `rise` and `floor` to 1.
    fn rags(
        &self,
        q: V3x8,
        width: Fx8,
        hard: Fx8,
        active_mask: Mx8,
        base_out: Fx8,
        base_level: Fx8,
        soft_rise: Fx8,
        soft_floor: Fx8,
        positive_rho: Mx8,
    ) -> Fx8 {
        let mut keeps = [Fx8::zero(); RAGS as usize];
        let mut rem_lo = [Fx8::zero(); RAGS as usize + 1];
        let mut w = width * 4.3;
        let mut active = 0usize;
        for k in 0..RAGS as usize {
            let keep = (splat(1.5) - w * 2.0).saturate();
            if !keep.gt(Fx8::zero()).any() {
                break;
            }
            keeps[k] = keep;
            active = k + 1;
            w = w * 2.07;
        }
        if active == 0 {
            return Fx8::zero();
        }
        let mut torn = 0.24 * em_base::power(0.7, active as i32);
        let mut round = 0.17 * em_base::power(0.66, active as i32);
        let mut tail = Fx8::zero();
        for k in (0..active).rev() {
            torn /= 0.7;
            round /= 0.66;
            tail += keeps[k] * hard.mix(splat(-NOISE_MOST * torn), splat(-0.22 * round));
            rem_lo[k] = tail;
        }
        let mut q = q * 4.3 + 3.7;
        let (mut torn, mut round, mut sum) = (0.24f32, 0.17f32, Fx8::zero());
        for k in 0..active {
            let sat = positive_rho
                & (base_out + sum + rem_lo[k]).ge(soft_rise)
                & (base_level + (sum + rem_lo[k]) * 0.22).ge(soft_floor);
            if (!active_mask | sat).all() {
                break;
            }
            let n = gradient3::<false>(q).0;
            sum += keeps[k] * hard.mix(n * torn, (n.abs() - 0.22) * round);
            q = V3x8::new(q.x * 1.63 - q.z * 1.27, q.y * 2.07 + 5.3, q.x * 1.27 + q.z * 1.63);
            torn *= 0.7;
            round *= 0.66;
        }
        sum
    }

    /// Rounded bubbles on bubbles, with creases between them.
    fn bubbles(&self, q: V3x8, width: Fx8, layers: u32, depth: Fx8, weight: Fx8, cut: Option<f32>) -> Fx8 {
        let mut q = q * 1.9;
        let mut width = width * 1.9;
        let (mut amp, mut sum) = (0.36, Fx8::zero());
        for k in 0..layers {
            let keep = (splat(1.6) - width * 2.0).saturate();
            if !keep.gt(Fx8::zero()).any() {
                break;
            }
            sum += (splat(0.32) - cells_near_sq(q)) * keep * amp;
            // If even the maximum positive contribution of remaining layers
            // cannot lift any lane above the cutoff, stop early.
            if let Some(cut) = cut {
                let rem = bubbles_most(layers - 1 - k) * em_base::power(0.6, (k + 1) as i32);
                if !(depth + sum * weight + rem).gt(splat(cut)).any() {
                    break;
                }
            }
            q = q * 2.17 + V3x8::splat(v3(11.3, 4.7, -8.9));
            width = width * 2.17;
            amp *= 0.6;
        }
        sum
    }
}

impl Droplets for Heaps {
    fn span(&self) -> [f32; 2] {
        [self.base - HANG * self.size, self.base + self.size * (1.25 * LARGE * self.tall * 1.35 + OUT)]
    }

    fn size(&self) -> f32 {
        self.size
    }

    fn fine(&self, _: Fx8) -> Fx8 {
        splat(FINE * self.size)
    }

    fn clear(&self, p: V3x8) -> Fx8 {
        let inv = 1.0 / self.size;
        let half = (self.side / 2) as f32;
        let (fx, fz) = (p.x * inv + half, p.z * inv + half);
        let hi = self.side as f32 - 2.0;
        let inside = fx.ge(Fx8::one()) & fx.lt(splat(hi)) & fz.ge(Fx8::one()) & fz.lt(splat(hi));
        let (ix, iz) = (fx.floor().clamp(0.0, hi).to_int().to_array(), fz.floor().clamp(0.0, hi).to_int().to_array());
        let d = Fx8::from_array(std::array::from_fn(|l| self.gap[iz[l] as usize * self.side + ix[l] as usize]));
        inside.select((d - CLEAR_MARGIN).max(Fx8::zero()) * self.size, Fx8::zero())
    }

    fn matches_uncut(&self, d: V3) -> bool {
        if d.y <= 0.0 || d.dot(self.to_sun) > BESIDE {
            return false;
        }
        if self.cut.is_empty() {
            return true;
        }
        let [low, high] = self.span();
        let lo = reach(Fx8::splat(d.y), low).lane(0);
        let hi_raw = reach(Fx8::splat(d.y), high).lane(0).min(FAR);
        // Include conservative overshoot for the final step in `march`.
        let hi = hi_raw + 0.12 * (hi_raw - lo) + 0.5 * self.size;
        let (ax, az) = (d.x * lo, d.z * lo);
        let (vx, vz) = (d.x * (hi - lo), d.z * (hi - lo));
        let len2 = vx * vx + vz * vz;
        for &(cx, cz, rad) in &self.cut {
            let t = if len2 > 1e-12 {
                (((cx - ax) * vx + (cz - az) * vz) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (px, pz) = (ax + vx * t - cx, az + vz * t - cz);
            if px * px + pz * pz <= rad * rad {
                return false;
            }
        }
        true
    }

    fn droplets(&self, p: V3x8, width: Fx8, look: Detail) -> (Fx8, Fx8) {
        let scale = 1.0 / self.size;
        let q = V3x8::new(p.x, p.y - self.base, p.z) * scale;
        let bmax = bubbles_most(look.bubbles);
        // Lighting probes that leave the layer above or below have zero density
        // everywhere, so skip the heap query and all noise.
        if !look.rags {
            let low_y = -(0.5 * look.over[1] + 0.095 + 0.22 * bmax);
            let high_y = 2.37 * self.tall;
            if !(q.y.gt(splat(low_y)) & q.y.lt(splat(high_y))).any() {
                return (Fx8::zero(), splat(-1.0));
            }
        }
        let depth = self.depth(q);
        let min_depth = if look.rags { -OUT } else { (-OUT).max(-(bmax + 0.5 * look.over[0])) };
        let keep = depth.gt(splat(min_depth));
        if !keep.any() {
            return (Fx8::zero(), depth);
        }
        let width = width * scale;
        let high = q.y * (1.0 / self.tall);
        // Deep inside a smooth probe where both rise and floor saturate to 1,
        // no turbulence noise can change the droplet share.
        if !look.rags && look.bubbles == 0
            && (depth.ge(splat(0.15 + 0.5 * look.over[0])) & q.y.ge(splat(0.17 + 0.5 * look.over[1]))).all()
        {
            return ((high * 1.6 + 0.4).min(Fx8::one()), depth);
        }
        // Tops grow, flanks and whole heaps that are past it dissolve.
        let (swirl_p, growth_p) = (q * 3.1 + V3x8::splat(v3(-2.3, 5.9, 0.7)), q * 1.1 + V3x8::splat(v3(1.7, 8.1, -4.4)));
        let (swirl, growth) = if look.bubbles > 0 {
            (gradient3::<true>(swirl_p), gradient3::<true>(growth_p))
        } else {
            (gradient3::<false>(swirl_p), gradient3::<false>(growth_p))
        };
        let hard = (growth.0 * 1.5 + swirl.0 * 1.3 + high * 0.7 + 0.55).saturate();
        let soft_floor = hard.mix(splat(1.0 / 14.0), splat(1.0 / 45.0));
        let soft_rise = hard.mix(splat(0.15), splat(0.018));
        let mut out = depth;
        if look.bubbles > 0 {
            // Eddies pull the bubbles about.
            let weight = hard.mix(splat(0.75), splat(1.15));
            let cut = (!look.rags).then_some(-0.5 * look.over[0]);
            out += self.bubbles(q + growth.1 * 0.04 + swirl.1 * 0.025, width, look.bubbles, depth, weight, cut) * weight;
        }
        if look.rags {
            let level_base = q.y + swirl.0 * 0.02 + growth.0 * 0.03 + (out - depth) * 0.22;
            let need_rise = soft_rise + 0.5 * look.over[0];
            let need_floor = soft_floor + 0.5 * look.over[1];
            out += self.rags(q, width, hard, keep, out, level_base, need_rise, need_floor, high.gt(splat(-0.24)));
        }
        // The level where droplets form is even, but not cut with a knife: rags
        // hang from it, and in places it is hazy.
        let level = q.y + swirl.0 * 0.02 + growth.0 * 0.03 + (out - depth) * 0.22;
        // Of a stretch as much counts as lies within: if all of it did or nothing,
        // the light would fall off in steps, with a line around each.
        let within = |deep: Fx8, soft: Fx8, over: f32| (deep + 0.5 * over) / (soft + over);
        let floor = within(level, soft_floor, look.over[1]);
        let rise = within(out, soft_rise, look.over[0]);
        let share = rise.min(floor).saturate();
        // Rising air gives off more and more of its water; keep skipped lanes
        // independent of sibling lanes that enter a heap.
        let rho = share * (share * 0.75 + 0.25) * (high * 1.6 + 0.4).min(Fx8::one());
        (keep.select(rho, Fx8::zero()), keep.select(out, depth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Droplets at a point and `by` km beside it.
    fn pair(h: &Heaps, p: V3, by: f32) -> [f32; 2] {
        let look = Detail::FULL;
        [p, p + v3(by, 0.0, 0.0)].map(|p| h.droplets(V3x8::splat(p), splat(0.001), look).0.lane(0))
    }

    #[test]
    fn edges_are_rough_at_every_scale() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.5, V3::Y, 30.0);
        let mut r = Rng::new(3);
        let places: Vec<V3> = (0..60_000).map(|_| v3(r.f() * 24.0 - 12.0, 1.15 + r.f() * 1.3, r.f() * 24.0 - 12.0)).collect();
        // Of an edge that is smooth, half the distance shows half the change.
        let change = |by: f32| places.iter().map(|&p| pair(&h, p, by)).map(|[a, b]| (a - b).abs()).sum::<f32>();
        let (far, near) = (change(0.08), change(0.01));
        assert!(near > 0.22 * far, "{near} of {far}");
    }

    #[test]
    fn they_stand_on_one_level() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.5, V3::Y, 30.0);
        let mut r = Rng::new(4);
        let mut share = |high: f32| {
            let there = |_: usize| pair(&h, v3(r.f() * 24.0 - 12.0, 1.1 + high, r.f() * 24.0 - 12.0), 0.0)[0];
            (0..4000).map(there).filter(|&d| d > 0.0).count()
        };
        let (under, over) = (share(-0.12), share(0.12));
        assert!(over > 200 && under * 20 < over, "{under} below and {over} above");
    }

    /// Light goes through a cloud in a few long stretches, and one place speaks for all of
    /// each. Beside a cloud it counts for more and more as one comes nearer: if it did at
    /// once, there would be a line around the shade that falls on the next.
    #[test]
    fn a_stretch_counts_for_as_much_as_lies_within() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.5, V3::Y, 30.0);
        let most = |over: [f32; 2]| {
            let look = Detail { bubbles: 1, rags: false, over };
            let at = |line: usize, k: usize| v3(k as f32 * 0.02 - 10.0, 1.6, line as f32 - 10.0);
            let rho = |line: usize, k: usize| h.droplets(V3x8::splat(at(line, k)), splat(0.3), look).0.lane(0);
            (0..20 * 1000).map(|i| (rho(i / 1000, i % 1000) - rho(i / 1000, i % 1000 + 1)).abs()).fold(0.0, f32::max)
        };
        let (point, stretch) = (most([0.0; 2]), most([1.0, 0.5]));
        assert!(point > 0.5 && stretch < 0.1, "{point} by points, {stretch} by stretches");
    }

    /// What hangs from that level is not cut off below: hardly anything reaches as
    /// far down as they are looked for.
    #[test]
    fn nothing_cuts_their_lower_side() {
        let h = Heaps::new(1.1, 1.2, 1.0, 0.5, V3::Y, 30.0);
        let share = |y: f32| {
            let look = Detail::FULL;
            let at = |k: usize| V3x8::from_lanes(|l| v3((k % 60) as f32 * 0.7 - 21.0 + 0.09 * l as f32, y, (k / 60) as f32 * 0.7 - 21.0));
            (0..3600).map(|k| h.droplets(at(k), Fx8::zero(), look).0.gt(Fx8::zero()).select(Fx8::one(), Fx8::zero()).sum()).sum::<f32>() / 28800.0
        };
        let [low, _] = h.span();
        let (cut, level) = (share(low + 1e-4), share(h.base + 0.1 * h.size));
        assert!(cut < 0.02 * level, "{cut} of the sky is cut, {level} covered just above");
    }

    #[test]
    fn distance_field_matches_brute_force() {
        let side = 23;
        let mut r = Rng::new(7);
        for density in [0.0f32, 0.05, 0.25] {
            let busy: Vec<bool> = (0..side * side).map(|_| r.f() < density).collect();
            let got = distance_field(&busy, side);
            for y in 0..side {
                for x in 0..side {
                    let mut best = (side * side) as f32;
                    let mut any = false;
                    for j in 0..side {
                        for i in 0..side {
                            if busy[j * side + i] {
                                any = true;
                                let d = (x as f32 - i as f32).hypot(y as f32 - j as f32);
                                best = best.min(d);
                            }
                        }
                    }
                    let want = if any { best } else { side as f32 };
                    assert!((got[y * side + x] - want).abs() < 1e-4, "{x},{y}: {} vs {want}", got[y * side + x]);
                }
            }
        }
    }

    #[test]
    fn clear_space_holds_no_droplets() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.2, v3(0.0, 0.1, -1.0).norm(), 60.0);
        // Disable the gap and ceiling shortcuts on a copy to verify against direct evaluation.
        let direct = Heaps {
            base: h.base,
            size: h.size,
            tall: h.tall,
            all: h.all.clone(),
            gap: Arc::new(vec![0.0; h.gap.len()]),
            ceiling: Arc::new(vec![f32::INFINITY; h.ceiling.len()]),
            cut: h.cut.clone(),
            to_sun: h.to_sun,
            side: h.side,
        };
        let mut r = Rng::new(19);
        let mut cleared = 0usize;
        let mut above_hits = 0usize;
        for _ in 0..4000 {
            let pts: [V3; 8] = std::array::from_fn(|_| v3(r.range(-50.0, 50.0), r.range(1.0, 3.0), r.range(-50.0, 50.0)));
            let p = V3x8::from_lanes(|l| pts[l]);
            let q = V3x8::new(p.x, p.y - h.base, p.z) * (1.0 / h.size);
            let d_fast = h.depth(q).to_array();
            let d_direct = direct.depth(q).to_array();
            for l in 0..8 {
                if d_direct[l] > -OUT {
                    assert!((d_fast[l] - d_direct[l]).abs() < 1e-6, "fast {} vs direct {}", d_fast[l], d_direct[l]);
                } else {
                    assert!(d_fast[l] <= -OUT + 1e-6 && d_fast[l] >= d_direct[l] - 1e-4, "non-conservative {} vs {}", d_fast[l], d_direct[l]);
                    if d_fast[l] > d_direct[l] + 1e-4 {
                        above_hits += 1;
                    }
                }
            }
            let skip = h.clear(p).to_array();
            let rho = direct.droplets(p, Fx8::zero(), Detail::FULL).0;
            for l in 0..8 {
                if skip[l] > 0.0 {
                    cleared += 1;
                    assert_eq!(rho.lane(l), 0.0);
                    let d = v3(r.range(-1.0, 1.0), r.range(-0.05, 0.05), r.range(-1.0, 1.0)).norm();
                    let end = pts[l] + d * skip[l];
                    assert_eq!(direct.droplets(V3x8::splat(end), Fx8::zero(), Detail::FULL).0.lane(0), 0.0);
                }
            }
        }
        assert!(cleared > 4000 && above_hits > 1000, "cleared {cleared}, above_hits {above_hits}");
    }

    /// Interior saturation early-out in `rags` produces the exact same droplet
    /// density as evaluating all eight octaves.
    #[test]
    fn rags_early_out_matches_full_octaves() {
        let h = Heaps::new(1.1, 1.7, 0.75, 0.6, V3::Y, 30.0);
        let mut r = Rng::new(43);
        let mut tested = 0usize;
        for _ in 0..600 {
            let pts: [V3; 8] = std::array::from_fn(|_| v3(r.range(-18.0, 18.0), r.range(1.1, 2.3), r.range(-18.0, 18.0)));
            let p = V3x8::from_lanes(|l| pts[l]);
            let w = splat(r.range(0.0, 0.08));
            let (got, _) = h.droplets(p, w, Detail::FULL);
            // Reference without the rags early-out.
            let scale = 1.0 / h.size;
            let q = V3x8::new(p.x, p.y - h.base, p.z) * scale;
            let depth = h.depth(q);
            let keep = depth.gt(splat(-OUT));
            if !keep.any() {
                continue;
            }
            tested += 1;
            let width = w * scale;
            let high = q.y * (1.0 / h.tall);
            let swirl = gradient3::<true>(q * 3.1 + V3x8::splat(v3(-2.3, 5.9, 0.7)));
            let growth = gradient3::<true>(q * 1.1 + V3x8::splat(v3(1.7, 8.1, -4.4)));
            let hard = (growth.0 * 1.5 + swirl.0 * 1.3 + high * 0.7 + 0.55).saturate();
            let weight = hard.mix(splat(0.75), splat(1.15));
            let mut out = depth + h.bubbles(q + growth.1 * 0.04 + swirl.1 * 0.025, width, 5, depth, weight, None) * weight;
            let (mut rq, mut rw, mut torn, mut round, mut rag) = (q * 4.3 + 3.7, width * 4.3, 0.24f32, 0.17f32, Fx8::zero());
            for _ in 0..RAGS {
                let k = (splat(1.5) - rw * 2.0).saturate();
                if !k.gt(Fx8::zero()).any() {
                    break;
                }
                let n = gradient3::<false>(rq).0;
                rag += k * hard.mix(n * torn, (n.abs() - 0.22) * round);
                rq = V3x8::new(rq.x * 1.63 - rq.z * 1.27, rq.y * 2.07 + 5.3, rq.x * 1.27 + rq.z * 1.63);
                rw = rw * 2.07;
                torn *= 0.7;
                round *= 0.66;
            }
            out += rag;
            let level = q.y + swirl.0 * 0.02 + growth.0 * 0.03 + (out - depth) * 0.22;
            let floor = level / hard.mix(splat(1.0 / 14.0), splat(1.0 / 45.0));
            let rise = out / hard.mix(splat(0.15), splat(0.018));
            let share = rise.min(floor).saturate();
            let want = keep.select(share * (share * 0.75 + 0.25) * (high * 1.6 + 0.4).min(Fx8::one()), Fx8::zero());
            assert_eq!(got.to_array().map(f32::to_bits), want.to_array().map(f32::to_bits));
        }
        assert!(tested > 100);
    }
}
