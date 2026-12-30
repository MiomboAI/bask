//! The register machine that runs compiled fields.

use crate::graph::{Bin, Input, Pattern, Tex, Un};
use crate::{noise, range};
use em_base::{Fx8, Mx8, V3x8};
use std::cell::Cell;

/// Points per run: `CHUNK` groups of eight lanes. Large enough that decoding
/// an instruction costs nothing, small enough that registers stay in L1.
pub const CHUNK: usize = 8;

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Op {
    Un(Un),
    Bin(Bin),
    Mad,
    Sel,
    /// A noise and how many of its outputs are read.
    Tex(Tex, u8),
}

impl Op {
    /// About how long it takes for a group of eight points, nanoseconds.
    fn cost(self) -> f32 {
        match self {
            Op::Un(Un::Exp | Un::Ln | Un::Sin | Un::Cos | Un::Asin | Un::Acos) | Op::Bin(Bin::Pow | Bin::Atan2) => 8.0,
            Op::Un(_) | Op::Bin(_) | Op::Mad | Op::Sel => 1.5,
            Op::Tex(Tex::Layers { pattern, octaves, .. }, outs) => {
                let (least, each, slopes) = match pattern {
                    Pattern::Fbm => (90.0, 65.0, 1.2),
                    Pattern::Spots => (90.0, 20.0, 1.1),
                    Pattern::Scratch => (80.0, 32.0, 1.1),
                    Pattern::Eroded => (160.0, 0.0, 1.0),
                    Pattern::Waves => (65.0, 75.0, 1.2),
                };
                (least + each * octaves as f32) * if outs > 3 { slopes } else { 1.0 }
            }
            Op::Tex(Tex::Cells, _) => 400.0,
            Op::Tex(Tex::Lot | Tex::Saw, _) => 40.0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Inst {
    pub op: Op,
    pub dst: u16,
    pub args: [u16; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub(crate) code: Vec<Inst>,
    pub(crate) consts: Vec<(u16, f32)>,
    pub(crate) inputs: Vec<(Input, u16)>,
    pub(crate) outputs: Vec<u16>,
    pub(crate) regs: usize,
}

type Reg = [Cell<Fx8>; CHUNK];

/// Reusable register file; keep one per thread.
#[derive(Default)]
pub struct Machine {
    regs: Vec<Reg>,
}

impl Program {
    /// Number of instructions, for diagnostics and tests.
    pub fn len(&self) -> usize {
        self.code.len()
    }
    pub fn is_empty(&self) -> bool {
        self.code.is_empty()
    }
    /// About how long it takes to run for one point, nanoseconds.
    pub fn cost(&self) -> f32 {
        self.code.iter().map(|i| i.op.cost()).sum::<f32>() / 8.0
    }
    /// Content hash: equal programs compute equal fields.
    pub fn key(&self) -> u64 {
        em_base::hash::bytes64(format!("{self:?}").as_bytes())
    }
    pub fn outputs(&self) -> usize {
        self.outputs.len()
    }
    pub fn reads(&self, i: Input) -> bool {
        self.inputs.iter().any(|(x, _)| *x == i)
    }

    /// The same pattern in a space where axis `k` is called `to[k]`.
    pub fn turned(&self, to: [usize; 3]) -> Program {
        Program { inputs: self.inputs.iter().map(|&(i, r)| (i.turned(to), r)).collect(), ..self.clone() }
    }

    /// Evaluate `groups` (at most `CHUNK`) groups of eight points. `input`
    /// supplies group `g` of an input; `output` receives `(index, g, value)`.
    pub fn run(
        &self,
        m: &mut Machine,
        groups: usize,
        input: impl Fn(Input, usize) -> Fx8,
        mut output: impl FnMut(usize, usize, Fx8),
    ) {
        assert!(groups <= CHUNK);
        if m.regs.len() < self.regs {
            m.regs.resize_with(self.regs, || std::array::from_fn(|_| Cell::new(Fx8::zero())));
        }
        let r = &m.regs[..];
        for &(d, v) in &self.consts {
            r[d as usize].iter().for_each(|c| c.set(Fx8::splat(v)));
        }
        for &(x, d) in &self.inputs {
            for g in 0..groups {
                r[d as usize][g].set(input(x, g));
            }
        }
        for i in &self.code {
            exec(i, r, groups);
        }
        for (k, &o) in self.outputs.iter().enumerate() {
            for g in 0..groups {
                output(k, g, r[o as usize][g].get());
            }
        }
    }

    /// Convenience for set-up code: every output at any number of points, one
    /// list per output. `input` gives an input at a point.
    pub fn eval(&self, n: usize, input: impl Fn(Input, usize) -> f32) -> Vec<Vec<f32>> {
        let mut m = Machine::default();
        let mut out = vec![vec![0.0; n]; self.outputs.len()];
        for first in (0..n).step_by(CHUNK * 8) {
            let count = (n - first).min(CHUNK * 8);
            let lane = |i: Input, g: usize| {
                Fx8::from_array(std::array::from_fn(|l| input(i, first + (g * 8 + l).min(count - 1))))
            };
            self.run(&mut m, count.div_ceil(8), lane, |k, g, v| {
                let to = &mut out[k][first + g * 8..(first + g * 8 + 8).min(n)];
                to.copy_from_slice(&v.to_array()[..to.len()]);
            });
        }
        out
    }

    /// The first output at points in space, away from any surface.
    pub fn eval_points(&self, pts: &[em_base::V3], time: f32) -> Vec<f32> {
        self.eval(pts.len(), |i, k| at_point(i, pts[k], time)).swap_remove(0)
    }
}

/// Inputs at a bare point: it faces up, and object and world space coincide.
pub fn at_point(i: Input, p: em_base::V3, time: f32) -> f32 {
    match i {
        Input::X | Input::Wx => p.x,
        Input::Y | Input::Wy => p.y,
        Input::Z | Input::Wz => p.z,
        Input::Time => time,
        Input::Ny | Input::Up | Input::Facing => 1.0,
        _ => 0.0,
    }
}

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

fn exec(i: &Inst, r: &[Reg], n: usize) {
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
        Op::Tex(t, outs) => tex(t, outs as usize, i, r, n),
    }
}

/// Run a noise. Outputs beyond the `outs` first ones are not wanted and may
/// have no registers.
fn tex(t: Tex, outs: usize, i: &Inst, r: &[Reg], n: usize) {
    let [x, y, z, w] = i.args.map(|k| &r[k as usize]);
    for g in 0..n {
        let p = V3x8::new(x[g].get(), y[g].get(), z[g].get());
        let w = w[g].get();
        let put = |k: usize, v: Fx8| {
            if k < outs {
                r[i.dst as usize + k][g].set(v);
            }
        };
        let put3 = |k: usize, v: V3x8| {
            put(k, v.x);
            put(k + 1, v.y);
            put(k + 2, v.z);
        };
        match t {
            Tex::Layers { pattern, octaves, gain } => {
                let (o, k) = (octaves as u32, gain as f32 / 256.0);
                let v = match (pattern, outs > 3) {
                    (Pattern::Fbm, false) => noise::fbm::<false>(p, w, o, k),
                    (Pattern::Fbm, true) => noise::fbm::<true>(p, w, o, k),
                    (Pattern::Spots, false) => noise::spots::<false>(p, w, o, k),
                    (Pattern::Spots, true) => noise::spots::<true>(p, w, o, k),
                    (Pattern::Scratch, false) => noise::scratch::<false>(p, w, o, k),
                    (Pattern::Scratch, true) => noise::scratch::<true>(p, w, o, k),
                    (Pattern::Eroded, false) => range::eroded::<false>(p, w, o),
                    (Pattern::Eroded, true) => range::eroded::<true>(p, w, o),
                    (Pattern::Waves, false) => noise::waves::<false>(p, w, o, k),
                    (Pattern::Waves, true) => noise::waves::<true>(p, w, o, k),
                };
                put(0, v.v);
                put(1, v.lost);
                put(2, v.lost_slope);
                put3(3, v.g);
            }
            Tex::Cells => {
                let c = if outs > 4 { noise::cells::<true>(p, w) } else { noise::cells::<false>(p, w) };
                put(0, c.near);
                put(1, c.gap);
                put(2, c.id);
                put(3, c.lost);
                put3(4, c.g_near);
                put3(7, c.g_gap);
            }
            Tex::Lot => {
                let (v, lost) = noise::lot(p, w);
                put(0, v);
                put(1, lost);
            }
            Tex::Saw => {
                let s = noise::saw(p.x, w);
                put(0, s.part);
                put(1, s.lost);
                put(2, s.whole);
                put(3, s.slope);
                put(4, s.slope.inv());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::*;
    use em_base::{hash::Rng, v3, V3};

    fn points(n: usize) -> Vec<V3> {
        let mut r = Rng::new(3);
        (0..n).map(|_| v3(r.range(-3.0, 3.0), r.range(-3.0, 3.0), r.range(-3.0, 3.0))).collect()
    }

    #[test]
    fn folds_constants_and_shares_subexpressions() {
        let mut g = Graph::new();
        let (x, two, three) = (g.input(Input::X), g.k(2.0), g.k(3.0));
        let six = g.mul(two, three);
        assert_eq!(g.constant(six), Some(6.0));
        let (a, b) = (g.mul(x, two), g.mul(two, x));
        assert_eq!(a, b);
        let zero = g.sub(a, b);
        assert_eq!(g.constant(zero), Some(0.0));
        // x*2 + 3 lowers to a single fused instruction.
        let y = g.sum(a, three);
        assert_eq!(g.compile(&[y]).len(), 1);
    }

    #[test]
    fn symbolic_gradient_matches_differences() {
        let mut g = Graph::new();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        let k = g.k(0.7);
        let p = [g.mul(x, k), g.mul(y, k), g.mul(z, k)];
        let t = g.tex(Tex::Layers { pattern: Pattern::Fbm, octaves: 2, gain: 128 }, p);
        let f = g.out(t, 0);
        let c = g.tex(Tex::Cells, p);
        let c = g.out(c, 0);
        let s = g.un(Un::Sin, x);
        let e = g.mul(s, f);
        let e = g.sum(e, c);
        let q = g.mul(y, z);
        let e = g.bin(Bin::Max, e, q);
        let grads: Vec<N> = (0..3).map(|a| g.deriv(e, a)).collect();
        let value = g.compile(&[e]);
        let pts = points(400);
        let h = 2e-3;
        for axis in 0..3 {
            let d = g.compile(&[grads[axis]]).eval_points(&pts, 0.0);
            let mut step = V3::ZERO;
            step[axis] = h;
            let hi = value.eval_points(&pts.iter().map(|&p| p + step).collect::<Vec<_>>(), 0.0);
            let lo = value.eval_points(&pts.iter().map(|&p| p - step).collect::<Vec<_>>(), 0.0);
            let bad = (0..pts.len()).filter(|&i| ((hi[i] - lo[i]) / (2.0 * h) - d[i]).abs() > 0.05).count();
            assert!(bad < 12, "axis {axis}: {bad} of 400 differ"); // kinks at cell borders and max()
        }
    }

    #[test]
    fn slopes_are_finite_on_the_axis() {
        // Lathed and petalled shapes have their pole where angles are undefined.
        let mut g = Graph::new();
        let (x, z, half) = (g.input(Input::X), g.input(Input::Z), g.k(0.5));
        let angle = g.bin(Bin::Atan2, z, x);
        let (xx, zz) = (g.mul(x, x), g.mul(z, z));
        let r2 = g.sum(xx, zz);
        let (root, power) = (g.un(Un::Sqrt, r2), g.bin(Bin::Pow, r2, half));
        for e in [angle, root, power] {
            let d = [0, 2].map(|a| g.deriv(e, a));
            assert!(g.compile(&d).eval(1, |_, _| 0.0).iter().all(|v| v[0].is_finite()));
        }
    }

    #[test]
    fn registers_are_reused() {
        let mut g = Graph::new();
        let x = g.input(Input::X);
        let mut e = x;
        for _ in 0..50 {
            let s = g.un(Un::Sin, e);
            e = g.un(Un::Exp, s);
        }
        let p = g.compile(&[e]);
        assert!(p.regs <= 4, "{} registers", p.regs);
        let v = p.eval_points(&[v3(0.3, 0.0, 0.0)], 0.0)[0];
        let want = (0..50).fold(0.3f32, |a, _| a.sin().exp());
        assert!((v - want).abs() < 1e-3);
    }
}
