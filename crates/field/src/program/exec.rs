//! Instruction execution and SIMD noise dispatch for compiled fields.

use super::{Inst, Op, Reg};
use crate::graph::{Bin, Pattern, Tex, Un};
use crate::{noise, range};
use em_base::{Fx8, Mx8, V3x8};

#[inline(always)]
fn map1(r: &[Reg], i: &Inst, n: usize, f: impl Fn(Fx8) -> Fx8) {
    let (d, a) = (&r[i.dst as usize], &r[i.args[0] as usize]);
    for g in 0..n {
        d[g].set(f(a[g].get()));
    }
}

#[inline(always)]
fn map2(r: &[Reg], i: &Inst, n: usize, f: impl Fn(Fx8, Fx8) -> Fx8) {
    let (d, a, b) = (&r[i.dst as usize], &r[i.args[0] as usize], &r[i.args[1] as usize]);
    for g in 0..n {
        d[g].set(f(a[g].get(), b[g].get()));
    }
}

#[inline(always)]
fn map3(r: &[Reg], i: &Inst, n: usize, f: impl Fn(Fx8, Fx8, Fx8) -> Fx8) {
    let [a, b, c, _] = i.args.map(|k| &r[k as usize]);
    let d = &r[i.dst as usize];
    for g in 0..n {
        d[g].set(f(a[g].get(), b[g].get(), c[g].get()));
    }
}

/// The smaller of `a` and `b`, but for a parabola where they differ by less than
/// `k`.
pub(crate) fn soft(a: Fx8, b: Fx8, k: Fx8) -> Fx8 {
    let near = (k - (a - b).abs()).max(Fx8::zero());
    a.min(b) - near * near * (k * 4.0).max(Fx8::splat(1e-30)).recip()
}

/// How far a place is from the middle of an arc between two surfaces. By the ways that
/// these face, `c` being the cosine between them, it is `a` and `b` higher than that. Past
/// where the arc touches one of them it is as far as it is over that one. This never falls
/// where `a` or `b` rises, and never rises where `c` does.
pub(crate) fn arc(a: Fx8, b: Fx8, c: Fx8) -> Fx8 {
    let (side, both, apart) = (a.max(b), a + b, a - b);
    // The two ways between those that the surfaces face are at right angles.
    let (along, across) = (both / (c + 1.0), apart / c.inv().max(Fx8::splat(SAME)));
    let far = ((both * along + apart * across) * 0.5).sqrt();
    along.gt(across.abs()).select(far.max(side), side)
}

/// Surfaces are taken for as far from parallel as this, by 1 less the cosine between them.
pub(crate) const SAME: f32 = 1e-6;

pub(super) fn exec(i: &Inst, r: &[Reg], n: usize) {
    let flag = |m: Mx8| m.select(Fx8::one(), Fx8::zero());
    match i.op {
        Op::Un(u) => match u {
            Un::Neg => map1(r, i, n, |a| -a),
            Un::Abs => map1(r, i, n, |a| a.abs()),
            Un::Floor => map1(r, i, n, |a| a.floor()),
            Un::Sqrt => map1(r, i, n, |a| a.max(Fx8::zero()).sqrt()),
            Un::Exp => map1(r, i, n, |a| a.exp()),
            Un::Slow => map1(r, i, n, |a| a),
            Un::Ln => map1(r, i, n, |a| a.ln()),
            Un::Sin => map1(r, i, n, |a| a.sin()),
            Un::Cos => map1(r, i, n, |a| a.cos()),
            Un::Asin => map1(r, i, n, |a| a.asin()),
            Un::Acos => map1(r, i, n, |a| a.acos()),
            Un::Ease => map1(r, i, n, |a| {
                let k = a.saturate();
                k * k * (Fx8::splat(3.0) - k * 2.0)
            }),
            Un::EaseSlope => map1(r, i, n, |a| {
                let k = a.saturate();
                k * k.inv() * 6.0
            }),
            Un::EaseBend => map1(r, i, n, |a| {
                let inside = a.gt(Fx8::zero()) & a.lt(Fx8::one());
                inside.select(Fx8::splat(6.0) - a * 12.0, Fx8::zero())
            }),
        },
        Op::Bin(b) => match b {
            Bin::Add => map2(r, i, n, |a, b| a + b),
            Bin::Sub => map2(r, i, n, |a, b| a - b),
            Bin::Mul => map2(r, i, n, |a, b| a * b),
            Bin::Div => map2(r, i, n, |a, b| a / b),
            Bin::Min => map2(r, i, n, |a, b| a.min(b)),
            Bin::Max => map2(r, i, n, |a, b| a.max(b)),
            Bin::Pow => map2(r, i, n, |a, b| a.powf(b)),
            Bin::Atan2 => map2(r, i, n, |a, b| a.atan2(b)),
            Bin::Less => map2(r, i, n, |a, b| flag(a.lt(b))),
        },
        Op::Mad => map3(r, i, n, |a, b, c| a.mul_add(b, c)),
        Op::Sel => map3(r, i, n, |c, a, b| c.gt(Fx8::zero()).select(a, b)),
        Op::Soft => map3(r, i, n, soft),
        Op::Arc => map3(r, i, n, arc),
        Op::Tex(t, outs) => tex(t, outs as usize, i, r, n),
    }
}

/// Run a noise. Outputs beyond the `outs` first ones are not wanted and may
/// have no registers.
#[inline(never)]
fn tex(t: Tex, outs: usize, i: &Inst, r: &[Reg], n: usize) {
    let [x, y, z, w] = i.args.map(|k| &r[k as usize]);
    for g in 0..n {
        let v = noise_at(t, outs, V3x8::new(x[g].get(), y[g].get(), z[g].get()), w[g].get());
        v.iter().take(outs).enumerate().for_each(|(k, &v)| r[i.dst as usize + k][g].set(v));
    }
}

/// Most outputs that a noise has.
pub(crate) const OUTPUTS: usize = 10;

/// What a noise yields at `p`, blurred over `w`. Slopes and lost variance are
/// only worked out if they are among the `outs` first outputs.
pub(crate) fn noise_at(t: Tex, outs: usize, p: V3x8, w: Fx8) -> [Fx8; OUTPUTS] {
    let mut out = [Fx8::zero(); OUTPUTS];
    match t {
        Tex::Layers { pattern, octaves, gain } => {
            let (o, k) = (octaves as u32, gain as f32 / 256.0);
            let v = match (pattern, outs > 3, outs > 1) {
                (Pattern::Fbm, false, false) => noise::fbm_of::<false, false>(p, w, o, k),
                (Pattern::Fbm, false, true) => noise::fbm_of::<false, true>(p, w, o, k),
                (Pattern::Fbm, true, _) => noise::fbm_of::<true, true>(p, w, o, k),
                (Pattern::Spots, false, _) => noise::spots::<false>(p, w, o, k),
                (Pattern::Spots, true, _) => noise::spots::<true>(p, w, o, k),
                (Pattern::Scratch, false, _) => noise::scratch::<false>(p, w, o, k),
                (Pattern::Scratch, true, _) => noise::scratch::<true>(p, w, o, k),
                (Pattern::Eroded, false, _) => range::eroded::<false>(p, w, o),
                (Pattern::Eroded, true, _) => range::eroded::<true>(p, w, o),
                (Pattern::Waves, false, _) => noise::waves::<false>(p, w, o, k),
                (Pattern::Waves, true, _) => noise::waves::<true>(p, w, o, k),
            };
            out[..6].copy_from_slice(&[v.v, v.lost, v.lost_slope, v.g.x, v.g.y, v.g.z]);
        }
        Tex::Cells => {
            if outs == 1 {
                out[0] = noise::cells_near(p, w);
            } else {
                let c = if outs > 4 { noise::cells::<true>(p, w) } else { noise::cells::<false>(p, w) };
                out = [c.near, c.gap, c.id, c.lost, c.g_near.x, c.g_near.y, c.g_near.z, c.g_gap.x, c.g_gap.y, c.g_gap.z];
            }
        }
        Tex::Lot => {
            let (v, lost) = noise::lot(p, w);
            out[..2].copy_from_slice(&[v, lost]);
        }
        Tex::Saw => {
            let s = noise::saw(p.x, w);
            out[..5].copy_from_slice(&[s.part, s.lost, s.whole, s.slope, s.slope.inv()]);
        }
    }
    out
}

