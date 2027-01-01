//! Mountain country as water and gravity leave it.
//!
//! Some places are lifted faster than others. Water runs down from
//! everywhere, gathers and cuts in the deeper the more of it there is (the
//! stream power law, solved downstream first: Braun and Willett 2013), and
//! what gets steeper than rock can stand comes down. That leaves plane faces
//! between sharp ridges, gullies that join on their way, and scree at the
//! foot. The piece is a square that goes on on its other side, so land made of
//! it has no end. Lengths count in mountains, heights in the highest of them.

use em_base::{hash, par, Fx8, Ix8};
use std::f32::consts::TAU;


mod drain;
use drain::WearScratch;
/// Mountains along each side of the piece.
pub const SIDE: f32 = 4.0;
/// Points along each side of the first net, on which valleys find their way.
/// From one net to the next each mesh is divided in four.
const FIRST: usize = 128;
/// Steps of time taken on each net, and how long they are.
const STEPS: [usize; 5] = [70, 36, 20, 8, 4];
const STEP: f32 = 0.03;
/// How fast water cuts, against how fast the land rises.
const CUT: f32 = 8.0;
/// Slopes, as height over length: 1 is 21 degrees where mountains are 0.4
/// times as high as wide. Loose stones lie at the first, rock stands at up to
/// something between the other two.
const LOOSE: f32 = 1.6;
const ROCK: [f32; 2] = [2.2, 4.6];
/// Up to this height the foot of a wall may lie under what fell from it.
const APRON: [f32; 2] = [0.10, 0.42];
/// How far lines are bent at the end.
const BEND: f32 = 0.05;
/// How much stronger or weaker rock is from one point to the next.
const UNEVEN: f32 = 0.4;
/// Waves in each swell.
const WAVES: usize = 28;

/// A sum of waves that repeats with the piece: smooth, about 0, mostly within
/// 1. `per` is how many of them pass in the width of a mountain.
struct Swell([[f32; 4]; WAVES]);

impl Swell {
    fn new(seed: u32, per: [f32; 2]) -> Swell {
        let mut r = hash::Rng::new(seed);
        let mut waves = [[0.0f32; 4]; WAVES];
        let mut count = 0;
        while count < WAVES {
            let f = per[0] * (per[1] / per[0]).powf(r.f());
            let (s, c) = (r.f() * TAU).sin_cos();
            let (kx, kz) = ((f * c * SIDE).round(), (f * s * SIDE).round());
            if kx != 0.0 || kz != 0.0 {
                waves[count] = [kx * TAU / SIDE, kz * TAU / SIDE, r.f() * TAU, per[0] / f];
                count += 1;
            }
        }
        let all = waves.iter().map(|w| w[3] * w[3] * 0.5).sum::<f32>().sqrt() * 1.6;
        waves.iter_mut().for_each(|w| w[3] /= all);
        Swell(waves)
    }

    fn at(&self, x: f32, z: f32) -> f32 {
        self.0.iter().map(|w| w[3] * (x * w[0] + z * w[1] + w[2]).cos()).sum()
    }
    /// row, laid out per 8-column block so evaluating a whole grid needs only
    /// one-dimensional trigonometry.
    fn x_trig(&self, n: usize, cell: f32) -> Vec<[Fx8; 2]> {
        let blocks = n / 8;
        let mut table = vec![[Fx8::zero(); 2]; blocks * WAVES];
        for b in 0..blocks {
            let base = b * 8;
            for (w, wave) in self.0.iter().enumerate() {
                let mut cs = [0.0f32; 8];
                let mut sn = [0.0f32; 8];
                for lane in 0..8 {
                    let (s, c) = ((base + lane) as f32 * cell * wave[0]).sin_cos();
                    cs[lane] = c;
                    sn[lane] = s;
                }
                table[b * WAVES + w] = [Fx8::from_array(cs), Fx8::from_array(sn)];
            }
        }
        table
    }

    /// Row coefficients `[amp * cos(z * kz + ph), -amp * sin(z * kz + ph)]`
    /// so `cos(x * kx + z * kz + ph)` reduces to two fused multiply-adds.
    fn row_weights(&self, z: f32) -> ([f32; WAVES], [f32; WAVES]) {
        let (mut ca, mut sb) = ([0.0f32; WAVES], [0.0f32; WAVES]);
        for (w, wave) in self.0.iter().enumerate() {
            let (s, c) = (z * wave[1] + wave[2]).sin_cos();
            ca[w] = wave[3] * c;
            sb[w] = -wave[3] * s;
        }
        (ca, sb)
    }
}

#[inline(never)]
fn eval_block(trig: &[[Fx8; 2]], ca: &[f32; WAVES], sb: &[f32; WAVES]) -> Fx8 {
    let mut acc = Fx8::zero();
    for w in 0..WAVES {
        acc = Fx8::splat(ca[w]).mul_add(trig[w][0], acc);
        acc = Fx8::splat(sb[w]).mul_add(trig[w][1], acc);
    }
    acc
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn bend_rows(
    h: &[f32],
    n: usize,
    cell: f32,
    over: &Swell,
    down: &Swell,
    over_x: &[[Fx8; 2]],
    down_x: &[[Fx8; 2]],
    j0: usize,
    slice: &mut [f32],
) {
    let blocks = n / 8;
    let bend_cells = Fx8::splat(BEND / cell);
    let lanes = Fx8::from_array([0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
    let mask = Ix8::splat((n - 1) as i32);
    let one = Ix8::splat(1);
    let stride = Ix8::splat(n as i32);
    let count = slice.len() / n;
    for dj in 0..count {
        let j = j0 + dj;
        let z = j as f32 * cell;
        let (over_ca, over_sb) = over.row_weights(z);
        let (down_ca, down_sb) = down.row_weights(z);
        let z_base = Fx8::splat(j as f32);
        let dst = &mut slice[dj * n..(dj + 1) * n];
        for b in 0..blocks {
            let off = b * WAVES;
            let dx = eval_block(&over_x[off..off + WAVES], &over_ca, &over_sb);
            let dz = eval_block(&down_x[off..off + WAVES], &down_ca, &down_sb);
            let xg = Fx8::splat((b * 8) as f32) + lanes + dx * bend_cells;
            let zg = z_base + dz * bend_cells;
            let xf = xg.floor();
            let zf = zg.floor();
            let fx = xg - xf;
            let fz = zg - zf;
            let cx0 = xf.to_int() & mask;
            let cx1 = (cx0 + one) & mask;
            let cz0 = (zf.to_int() & mask) * stride;
            let cz1 = ((zf.to_int() + one) & mask) * stride;
            let h00 = Fx8::gather(h, cz0 + cx0);
            let h10 = Fx8::gather(h, cz0 + cx1);
            let h01 = Fx8::gather(h, cz1 + cx0);
            let h11 = Fx8::gather(h, cz1 + cx1);
            let top = fx.mix(h00, h10);
            let bot = fx.mix(h01, h11);
            fz.mix(top, bot).store(&mut dst[b * 8..b * 8 + 8]);
        }
    }
}

#[inline(always)]
pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// The land on one net while it is being worn.
pub(super) struct Land {
    pub(super) n: usize,
    pub(super) h: Vec<f32>,
    /// How fast it rises. Where it does not, it stays: there the valleys end.
    pub(super) lift: Vec<f32>,
    /// Slope at which rock comes down, and how high the scree reaches.
    pub(super) stands: Vec<f32>,
    pub(super) apron: Vec<f32>,
}

/// Values on a net twice as fine as that of `v`, `n` along each side.
fn halved(v: &[f32], n: usize) -> Vec<f32> {
    let m = 2 * n;
    let mut out = vec![0.0f32; m * m];
    let rows = (m / 32).max(2);
    par::chunks_mut(&mut out, rows * m, |chunk, slice| {
        let z0 = chunk * rows;
        let count = slice.len() / m;
        for dz in 0..count {
            let z = z0 + dz;
            let a = z / 2;
            let b = z.div_ceil(2) % n;
            let dst = &mut slice[dz * m..(dz + 1) * m];
            let ra = &v[a * n..(a + 1) * n];
            if a == b {
                for c in 0..n - 1 {
                    dst[2 * c] = ra[c];
                    dst[2 * c + 1] = 0.5 * (ra[c] + ra[c + 1]);
                }
                dst[m - 2] = ra[n - 1];
                dst[m - 1] = 0.5 * (ra[n - 1] + ra[0]);
            } else {
                let rb = &v[b * n..(b + 1) * n];
                for c in 0..n - 1 {
                    let s0 = ra[c] + rb[c];
                    let s1 = ra[c + 1] + rb[c + 1];
                    dst[2 * c] = 0.5 * s0;
                    dst[2 * c + 1] = 0.25 * (s0 + s1);
                }
                let s0 = ra[n - 1] + rb[n - 1];
                let s1 = ra[0] + rb[0];
                dst[m - 2] = 0.5 * s0;
                dst[m - 1] = 0.25 * (s0 + s1);
            }
        }
    });
    out
}

impl Land {
    fn new(n: usize) -> Land {
        let (mass, detail) = (Swell::new(11, [0.35, 0.8]), Swell::new(5, [0.8, 3.5]));
        let (hard, foot) = (Swell::new(23, [0.8, 5.0]), Swell::new(31, [1.0, 6.0]));
        let over = |f: &dyn Fn(f32, f32) -> f32| -> Vec<f32> {
            let at = |i: usize| i as f32 * SIDE / n as f32;
            (0..n * n).map(|i| f(at(i % n), at(i / n))).collect()
        };
        let between = |r: [f32; 2], k: f32| r[0] + (r[1] - r[0]) * smooth(-0.8, 0.8, k);
        let lift = over(&|x, z| {
            let m = mass.at(x, z) + 0.35 * detail.at(x, z);
            0.07 * smooth(-1.0, -0.8, m) + 1.3 * smooth(-0.35, 1.0, m)
        });
        Land {
            n,
            // Uneven from the start, or all water would run in straight lines.
            h: lift.iter().enumerate().map(|(i, l)| if *l > 0.0 { 0.03 * hash::unit(hash::mix32(i as u32)) } else { 0.0 }).collect(),
            lift,
            stands: over(&|x, z| between(ROCK, hard.at(x, z))),
            apron: over(&|x, z| between(APRON, foot.at(x, z))),
        }
    }

    /// The same land on a net twice as fine. Rock is of uneven strength on
    /// every scale, which leaves ribs, ledges and gullies in the faces.
    fn finer(self) -> Land {
        let n = self.n;
        let h = halved(&self.h, n);
        drop(self.h);
        let lift = halved(&self.lift, n);
        drop(self.lift);
        let mut stands = halved(&self.stands, n);
        drop(self.stands);
        let m = 2 * n;
        let rows = (m / 32).max(2);
        par::chunks_mut(&mut stands, rows * m, |chunk, slice| {
            let base = chunk * rows * m;
            for (k, s) in slice.iter_mut().enumerate() {
                *s *= 1.0 + UNEVEN * (2.0 * hash::unit(hash::combine((base + k) as u32, n as u32)) - 1.0);
            }
        });
        let apron = halved(&self.apron, n);
        drop(self.apron);
        Land { n: m, h, lift, stands, apron }
    }

    /// Its heights with all lines a little bent: on a square net valleys come
    /// to run in eight directions.
    #[inline(never)]
    fn bent(&self) -> Vec<f32> {
        let (n, cell) = (self.n, self.cell());
        let [over, down] = [41, 43].map(|seed| Swell::new(seed, [0.9, 2.2]));
        let over_x = over.x_trig(n, cell);
        let down_x = down.x_trig(n, cell);
        let mut out = vec![0.0f32; n * n];
        let rows = (n / 32).max(2);
        par::chunks_mut(&mut out, rows * n, |chunk, slice| {
            bend_rows(&self.h, n, cell, &over, &down, &over_x, &down_x, chunk * rows, slice);
        });
        out
    }

    /// Does the land stay where it is there?
    #[inline(always)]
    pub(super) fn rests(&self, i: usize) -> bool {
        self.lift[i] <= 0.0
    }

    #[inline(always)]
    pub(super) fn cell(&self) -> f32 {
        SIDE / self.n as f32
    }
}

/// The finished land: how many points are along its sides, and their heights.
#[inline(never)]
pub fn worn() -> (usize, Vec<f32>) {
    let mut land = Land::new(FIRST);
    let mut time = 0;
    let mut scratch = WearScratch::default();
    let mut to = vec![];
    for (k, steps) in STEPS.into_iter().enumerate() {
        if k > 0 {
            land = land.finer();
        }
        land.flood(&mut to);
        for s in 0..steps {
            land.wear(&to, STEP, &mut scratch);
            time += 1;
            if s + 1 < steps {
                land.drain(time, &mut to);
            }
        }
    }
    drop(to);
    drop(scratch);
    land.lift = vec![];
    land.stands = vec![];
    land.apron = vec![];
    (land.n, land.bent())
}

#[cfg(test)]
mod tests {
    use super::*;
    use drain::{target, SELF};
    /// Eight points at a time find the way down that each of them finds by itself, also
    /// across the sides of the piece.
    #[test]
    fn water_runs_down_the_steepest_way() {
        let mut land = Land::new(16);
        // A terrace, where nothing is steeper than anything else.
        land.h[70..75].fill(0.5);
        land.h[86..91].fill(0.5);
        let (last, shift) = (land.n - 1, land.n.trailing_zeros());
        let mut to = vec![];
        let mut kinds = [0; 3];
        for time in 1..4 {
            land.drain(time, &mut to);
            for (i, &d) in to.iter().enumerate() {
                let got = if d == SELF { i } else { target(i, d, last, shift) };
                let mut best = (0.0, i);
                for k in 0..8 {
                    let j = target(i, k as u8, last, shift);
                    let r = hash::unit(hash::combine(i as u32 * 8 + k as u32, time));
                    let way = (r * 0.6 + 0.7) * (land.cell() * if k % 2 == 0 { 1.0 } else { 1.414 });
                    let fall = (land.h[i] - land.h[j]) / way;
                    if fall > 0.0 && fall >= best.0 {
                        best = (fall, j);
                    }
                }
                let want = if land.rests(i) { i } else { best.1 };
                assert_eq!(got, want, "from {i}");
                kinds[if land.rests(i) { 0 } else { 1 + (want != i) as usize }] += 1;
            }
        }
        assert!(kinds.iter().all(|k| *k > 5), "{kinds:?}");
    }

    #[test]
    fn swell_table_matches_direct_sum() {
        let swell = Swell::new(41, [0.9, 2.2]);
        let (n, cell) = (64, SIDE / 64.0);
        let trig = swell.x_trig(n, cell);
        let mut worst = 0.0f32;
        for j in 0..n {
            let z = j as f32 * cell;
            let (ca, sb) = swell.row_weights(z);
            for b in 0..n / 8 {
                let got = eval_block(&trig[b * WAVES..(b + 1) * WAVES], &ca, &sb).to_array();
                for lane in 0..8 {
                    let x = (b * 8 + lane) as f32 * cell;
                    let want: f32 = swell.0.iter().map(|w| w[3] * (x * w[0] + z * w[1] + w[2]).cos()).sum();
                    worst = worst.max((got[lane] - want).abs());
                }
            }
        }
        assert!(worst < 1e-5, "max error {worst}");
    }
}
