//! Water drainage routing, pit filling and stream-power wear on a height grid.

use super::{smooth, Land, CUT, LOOSE};
use em_base::{hash, par, Fx8};
use std::f32::consts::{FRAC_1_SQRT_2, SQRT_2};

/// Direction code in `to` for a cell that drains to itself, and sentinel for
/// an unvisited cell during `flood`.
pub(super) const SELF: u8 = 8;
const UNSEEN: u8 = u8::MAX;

/// Offsets of the eight neighbours matching `beside` / `nh` / `a`.
const DX: [isize; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
const DZ: [isize; 8] = [0, 1, 1, 1, 0, -1, -1, -1];

#[inline(always)]
pub(super) fn target(i: usize, d: u8, last: usize, shift: u32) -> usize {
    let x = ((i & last).wrapping_add_signed(DX[d as usize])) & last;
    let z = ((i >> shift).wrapping_add_signed(DZ[d as usize])) & last;
    (z << shift) | x
}

#[inline(always)]
fn min_f(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline(always)]
fn max_f(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}


/// Reusable scratch buffers for `Land::wear`, avoiding per-step allocations.
#[derive(Default)]
pub(super) struct WearScratch {
    /// Eight-bit incoming-child mask per cell in ascending interior-index order.
    in_mask: Vec<u8>,
    wait: Vec<u32>,
    order: Vec<u32>,
    water: Vec<f32>,
}


impl Land {
    #[inline(never)]
    pub(super) fn flood(&mut self, to: &mut Vec<u8>) {
        const LEVELS: usize = 4096;
        let n = self.n;
        let shift = n.trailing_zeros();
        let last = n - 1;
        let top = self.h.iter().fold(1e-6f32, |m, h| m.max(*h));
        let scale = LEVELS as f32 / top;
        let level = |h: f32| ((h * scale) as usize).min(LEVELS - 1);
        to.clear();
        to.resize(self.h.len(), UNSEEN);
        let mut wait: Vec<Vec<u32>> = vec![vec![]; LEVELS];
        for i in 0..self.h.len() {
            if self.rests(i) {
                to[i] = SELF;
                wait[0].push(i as u32);
            }
        }
        for l in 0..LEVELS {
            let mut k = 0;
            while k < wait[l].len() {
                let i = wait[l][k] as usize;
                k += 1;
                let hi = self.h[i];
                let x = i & last;
                let z = i >> shift;
                let xm = x.wrapping_sub(1) & last;
                let xp = (x + 1) & last;
                let zm = (z.wrapping_sub(1) & last) << shift;
                let z0 = z << shift;
                let zp = ((z + 1) & last) << shift;
                let beside = [z0 | xp, zp | xp, zp | x, zp | xm, z0 | xm, zm | xm, zm | x, zm | xp];
                for (dir, j) in beside.into_iter().enumerate() {
                    if to[j] == UNSEEN {
                        // Opposite direction on the 8-neighbour ring points back to `i`.
                        to[j] = (dir ^ 4) as u8;
                        let hj = self.h[j].max(hi);
                        self.h[j] = hj;
                        wait[level(hj).max(l)].push(j as u32);
                    }
                }
            }
            wait[l] = vec![];
        }
    }

    /// The steepest way down from every point.
    #[inline(never)]
    pub(super) fn drain(&self, time: u32, to: &mut Vec<u8>) {
        let n = self.n;
        let last = n - 1;
        let cell = self.cell();
        let step_s = cell;
        let step_d = cell * 1.414;
        to.resize(n * n, SELF);
        let rows = (n / 32).max(2);
        par::chunks_mut(to, rows * n, |chunk, slice| {
            let z0 = chunk * rows;
            let count = slice.len() / n;
            for dz in 0..count {
                let z = z0 + dz;
                let zm = z.wrapping_sub(1) & last;
                let zp = (z + 1) & last;
                let row_m = &self.h[zm * n..(zm + 1) * n];
                let row_0 = &self.h[z * n..(z + 1) * n];
                let row_p = &self.h[zp * n..(zp + 1) * n];
                let lift_row = &self.lift[z * n..(z + 1) * n];
                let out = &mut slice[dz * n..(dz + 1) * n];
                let base_0 = z * n;
                let drain_one = |x: usize| -> u8 {
                    if lift_row[x] <= 0.0 {
                        return SELF;
                    }
                    let hi = row_0[x];
                    let xm = x.wrapping_sub(1) & last;
                    let xp = (x + 1) & last;
                    let dh = [
                        hi - row_0[xp],
                        hi - row_p[xp],
                        hi - row_p[x],
                        hi - row_p[xm],
                        hi - row_0[xm],
                        hi - row_m[xm],
                        hi - row_m[x],
                        hi - row_m[xp],
                    ];
                    let max_s = max_f(max_f(dh[0], dh[2]), max_f(dh[4], dh[6]));
                    let max_d = max_f(max_f(dh[1], dh[3]), max_f(dh[5], dh[7]));
                    if max_s <= 0.0 && max_d <= 0.0 {
                        return SELF;
                    }
                    let floor_fall = max_f(max_s * (1.0 / (step_s * 1.3)), max_d * (1.0 / (step_d * 1.3))) * 0.999_999;
                    let i8 = (base_0 + x) as u32 * 8;
                    let mut best_fall = 0.0f32;
                    let mut best_to = SELF;
                    for k in 0..8 {
                        let d = dh[k];
                        let diag = (k & 1) != 0;
                        let step = if diag { step_d } else { step_s };
                        let least = step * (0.7 * 0.999_999);
                        if d > max_f(best_fall, floor_fall) * least {
                            let r = hash::unit(hash::combine(i8 + k as u32, time));
                            let way = (r * 0.6 + 0.7) * step;
                            if d > best_fall * (way * 0.999_999) {
                                let fall = d / way;
                                if fall > 0.0 && fall >= best_fall {
                                    best_fall = fall;
                                    best_to = k as u8;
                                }
                            }
                        }
                    }
                    best_to
                };
                out[0] = drain_one(0);
                let zero = Fx8::zero();
                let inv_s = Fx8::splat(1.0 / (step_s * 1.3));
                let inv_d = Fx8::splat(1.0 / (step_d * 1.3));
                let eps = Fx8::splat(0.999_999);
                let least_s = Fx8::splat(step_s * 0.7 * 0.999_999);
                let least_d = Fx8::splat(step_d * 0.7 * 0.999_999);
                let mut x = 1usize;
                while x + 8 < n {
                    let active = Fx8::load(&lift_row[x..x + 8]).gt(zero);
                    if !active.any() {
                        out[x..x + 8].fill(SELF);
                        x += 8;
                        continue;
                    }
                    let hi = Fx8::load(&row_0[x..x + 8]);
                    let dh = [
                        hi - Fx8::load(&row_0[x + 1..x + 9]),
                        hi - Fx8::load(&row_p[x + 1..x + 9]),
                        hi - Fx8::load(&row_p[x..x + 8]),
                        hi - Fx8::load(&row_p[x - 1..x + 7]),
                        hi - Fx8::load(&row_0[x - 1..x + 7]),
                        hi - Fx8::load(&row_m[x - 1..x + 7]),
                        hi - Fx8::load(&row_m[x..x + 8]),
                        hi - Fx8::load(&row_m[x + 1..x + 9]),
                    ];
                    let max_s = dh[0].max(dh[2]).max(dh[4].max(dh[6]));
                    let max_d = dh[1].max(dh[3]).max(dh[5].max(dh[7]));
                    let active = active & (max_s.gt(zero) | max_d.gt(zero));
                    if !active.any() {
                        out[x..x + 8].fill(SELF);
                        x += 8;
                        continue;
                    }
                    let floor_fall = (max_s * inv_s).max(max_d * inv_d) * eps;
                    let mut best_fall = zero;
                    let mut bf = [0.0f32; 8];
                    let mut best_to = [SELF; 8];
                    for k in 0..8 {
                        let diag = (k & 1) != 0;
                        let step = if diag { step_d } else { step_s };
                        let least = if diag { least_d } else { least_s };
                        let mut bits = (dh[k].gt(best_fall.max(floor_fall) * least) & active).bits();
                        if bits != 0 {
                            let d_arr = dh[k].to_array();
                            let mut changed = false;
                            while bits != 0 {
                                let l = bits.trailing_zeros() as usize;
                                bits &= bits - 1;
                                let d = d_arr[l];
                                let i8 = (base_0 + x + l) as u32 * 8;
                                let r = hash::unit(hash::combine(i8 + k as u32, time));
                                let way = (r * 0.6 + 0.7) * step;
                                if d > bf[l] * (way * 0.999_999) {
                                    let fall = d / way;
                                    if fall > 0.0 && fall >= bf[l] {
                                        bf[l] = fall;
                                        best_to[l] = k as u8;
                                        changed = true;
                                    }
                                }
                            }
                            if changed {
                                best_fall = Fx8::from_array(bf);
                            }
                        }
                    }
                    out[x..x + 8].copy_from_slice(&best_to);
                    x += 8;
                }
                while x < n {
                    out[x] = drain_one(x);
                    x += 1;
                }
            }
        });
    }

    /// How high point `i` may be if the land is to fall by no more than `fall`
    /// from one point to the next, in whichever direction it falls.
    #[inline(always)]
    fn steepest_from(a: [f32; 8], fall: f32) -> f32 {
        // Planes through the point, one straight beside it and one at the
        // corner next to that.
        let beside = Fx8::from_array([a[0], a[0], a[2], a[2], a[4], a[4], a[6], a[6]]);
        let corner = Fx8::from_array([a[1], a[7], a[3], a[1], a[5], a[3], a[7], a[5]]);
        let along = (beside - corner).clamp(0.0, fall * FRAC_1_SQRT_2);
        (beside.min(corner + along) + (Fx8::splat(fall * fall) - along * along).sqrt()).least()
    }

    /// Let water run along `to` for a while.
    #[inline(never)]
    pub(super) fn wear(&mut self, to: &[u8], dt: f32, s: &mut WearScratch) {
        let len = to.len();
        let n = self.n;
        let shift = n.trailing_zeros();
        let last = n - 1;
        // Pack incoming drainage edges as an 8-bit mask per cell in one sequential
        // row pass, avoiding scattered CSR writes across the full grid.
        s.in_mask.resize(len, 0);
        let rows = (n / 32).max(2);
        par::chunks_mut(&mut s.in_mask, rows * n, |chunk, slice| {
            let z0 = chunk * rows;
            let count = slice.len() / n;
            for dz in 0..count {
                let z = z0 + dz;
                let zm = z.wrapping_sub(1) & last;
                let zp = (z + 1) & last;
                let rm = &to[zm * n..(zm + 1) * n];
                let r0 = &to[z * n..(z + 1) * n];
                let rp = &to[zp * n..(zp + 1) * n];
                let out = &mut slice[dz * n..(dz + 1) * n];
                let mask_at = |xm: usize, x: usize, xp: usize| -> u8 {
                    ((rm[xm] == 1) as u8)
                        | (((rm[x] == 2) as u8) << 1)
                        | (((rm[xp] == 3) as u8) << 2)
                        | (((r0[xm] == 0) as u8) << 3)
                        | (((r0[xp] == 4) as u8) << 4)
                        | (((rp[xm] == 7) as u8) << 5)
                        | (((rp[x] == 6) as u8) << 6)
                        | (((rp[xp] == 5) as u8) << 7)
                };
                out[0] = mask_at(last, 0, 1);
                for x in 1..last {
                    out[x] = mask_at(x - 1, x, x + 1);
                }
                out[last] = mask_at(last - 1, last, 0);
            }
        });
        s.wait.clear();
        for i in 0..len {
            if to[i] == SELF && (s.in_mask[i] != 0 || !self.rests(i)) {
                s.wait.push(i as u32);
            }
        }
        // One valley after the other: what is near in the land is near in
        // memory too. Resting roots without work are left out of `order`.
        s.order.clear();
        while let Some(i) = s.wait.pop() {
            let iu = i as usize;
            if to[iu] != SELF || !self.rests(iu) {
                s.order.push(i);
            }
            let mut m = s.in_mask[iu];
            if m == 0 {
                continue;
            }
            let x = iu & last;
            let z = iu >> shift;
            if x > 0 && x < last && z > 0 && z < last {
                let (xm, xp) = (x - 1, x + 1);
                let (zm, z0, zp) = ((z - 1) << shift, z << shift, (z + 1) << shift);
                let kids = [zm | xm, zm | x, zm | xp, z0 | xm, z0 | xp, zp | xm, zp | x, zp | xp];
                while m != 0 {
                    let b = m.trailing_zeros() as usize;
                    m &= m - 1;
                    s.wait.push(kids[b] as u32);
                }
            } else {
                let (xm, xp) = (x.wrapping_sub(1) & last, (x + 1) & last);
                let (zm, z0, zp) = ((z.wrapping_sub(1) & last) << shift, z << shift, ((z + 1) & last) << shift);
                let kids = [zm | xm, zm | x, zm | xp, z0 | xm, z0 | xp, zp | xm, zp | x, zp | xp];
                let mut buf = [0u32; 8];
                let mut cnt = 0usize;
                while m != 0 {
                    let b = m.trailing_zeros() as usize;
                    m &= m - 1;
                    buf[cnt] = kids[b] as u32;
                    cnt += 1;
                }
                buf[..cnt].sort_unstable();
                s.wait.extend_from_slice(&buf[..cnt]);
            }
        }
        let cell = self.cell();
        s.water.clear();
        s.water.resize(len, cell * cell);
        for &i in s.order.iter().rev() {
            let iu = i as usize;
            let d = to[iu];
            if d != SELF {
                s.water[target(iu, d, last, shift)] += s.water[iu];
            }
        }
        let cut_dt = CUT * dt;
        let inv_cell = 1.0 / cell;
        let inv_diag = 1.0 / (cell * 1.414);
        let step_min = 0.01 * cell;
        for &i in &s.order {
            let iu = i as usize;
            let d = to[iu];
            let x = iu & last;
            let z = iu >> shift;
            let xm = x.wrapping_sub(1) & last;
            let xp = (x + 1) & last;
            let zm = (z.wrapping_sub(1) & last) << shift;
            let z0 = z << shift;
            let zp = ((z + 1) & last) << shift;
            let a = [
                self.h[z0 | xp],
                self.h[zp | xp],
                self.h[zp | x],
                self.h[zp | xm],
                self.h[z0 | xm],
                self.h[zm | xm],
                self.h[zm | x],
                self.h[zm | xp],
            ];
            if d == SELF {
                if !self.rests(iu) {
                    // A hole fills up until water runs over its rim.
                    let rim = a.into_iter().fold(f32::INFINITY, f32::min);
                    self.h[iu] = self.h[iu].max(rim) + step_min;
                }
                continue;
            }
            let inv_way = if (d & 1) == 0 { inv_cell } else { inv_diag };
            let f = cut_dt * s.water[iu].sqrt() * inv_way;
            let low = a[d as usize];
            let h = (self.h[iu] + dt * self.lift[iu] + f * low) / (1.0 + f);
            let most = LOOSE + (self.stands[iu] - LOOSE) * smooth(-0.05, 0.05, low - self.apron[iu]);
            let fall = most * cell;
            // Every plane in `steepest_from` lies at least `fall / sqrt(2)` above the
            // lowest straight neighbour and `fall * sqrt(2)` above the lowest corner.
            let s_min = min_f(min_f(a[0], a[2]), min_f(a[4], a[6]));
            let c_min = min_f(min_f(a[1], a[3]), min_f(a[5], a[7]));
            let bound = min_f(s_min + fall * (FRAC_1_SQRT_2 * 0.9999), c_min + fall * (SQRT_2 * 0.9999));
            let cap = if h <= bound { h } else { min_f(h, Self::steepest_from(a, fall)) };
            // Never below what it drains to.
            self.h[iu] = max_f(cap, low + step_min);
        }
    }
}
