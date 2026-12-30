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
    Soft,
    Arc,
    /// A noise and how many of its outputs are read.
    Tex(Tex, u8),
}

impl Op {
    /// How many registers it reads, and how many it writes from the first one on.
    fn takes(self) -> (usize, usize) {
        match self {
            Op::Un(_) => (1, 1),
            Op::Bin(_) => (2, 1),
            Op::Mad | Op::Sel | Op::Soft | Op::Arc => (3, 1),
            Op::Tex(_, outs) => (4, outs as usize),
        }
    }

    /// About how long it takes for a group of eight points, nanoseconds.
    fn cost(self) -> f32 {
        match self {
            Op::Un(Un::Exp | Un::Ln | Un::Sin | Un::Cos | Un::Asin | Un::Acos) | Op::Bin(Bin::Pow | Bin::Atan2) => 8.0,
            Op::Un(_) | Op::Bin(_) | Op::Mad | Op::Sel => 1.5,
            Op::Soft => 5.0,
            Op::Arc => 8.0,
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

    /// The same for these outputs alone, without the steps that only others need.
    pub fn only(&self, outputs: &[usize]) -> Program {
        let outputs: Vec<u16> = outputs.iter().map(|&k| self.outputs[k]).collect();
        // Registers that are read further on before anything else is written there.
        let mut read = vec![false; self.regs];
        outputs.iter().for_each(|&o| read[o as usize] = true);
        let needed = |i: &&Inst| {
            let (from, (takes, gives)) = (i.dst as usize, i.op.takes());
            let needed = read[from..from + gives].contains(&true);
            if needed {
                read[from..from + gives].fill(false);
                i.args[..takes].iter().for_each(|&a| read[a as usize] = true);
            }
            needed
        };
        let mut code: Vec<Inst> = self.code.iter().rev().filter(needed).copied().collect();
        code.reverse();
        Program { code, consts: self.consts.clone(), inputs: self.inputs.clone(), outputs, regs: self.regs }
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
        Op::Soft => map3(r, i, n, soft),
        Op::Arc => map3(r, i, n, arc),
        Op::Tex(t, outs) => tex(t, outs as usize, i, r, n),
    }
}

/// Run a noise. Outputs beyond the `outs` first ones are not wanted and may
/// have no registers.
fn tex(t: Tex, outs: usize, i: &Inst, r: &[Reg], n: usize) {
    let [x, y, z, w] = i.args.map(|k| &r[k as usize]);
    for g in 0..n {
        let v = noise_at(t, outs, V3x8::new(x[g].get(), y[g].get(), z[g].get()), w[g].get());
        v.iter().take(outs).enumerate().for_each(|(k, &v)| r[i.dst as usize + k][g].set(v));
    }
}

/// Most outputs that a noise has.
pub(crate) const OUTPUTS: usize = 10;

/// What a noise yields at `p`, blurred over `w`. Slopes are only worked out if
/// they are among the `outs` first outputs.
pub(crate) fn noise_at(t: Tex, outs: usize, p: V3x8, w: Fx8) -> [Fx8; OUTPUTS] {
    let mut out = [Fx8::zero(); OUTPUTS];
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
            out[..6].copy_from_slice(&[v.v, v.lost, v.lost_slope, v.g.x, v.g.y, v.g.z]);
        }
        Tex::Cells => {
            let c = if outs > 4 { noise::cells::<true>(p, w) } else { noise::cells::<false>(p, w) };
            out = [c.near, c.gap, c.id, c.lost, c.g_near.x, c.g_near.y, c.g_near.z, c.g_gap.x, c.g_gap.y, c.g_gap.z];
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
    fn a_graph_tells_when_it_holds_more_than_a_program_can() {
        // Three values each: a number, x times that, and the sum so far.
        let sum = |n: usize| {
            let mut g = Graph::new();
            let x = g.input(Input::X);
            let all = (0..n).fold(x, |all, k| {
                let k = g.k(k as f32 + 0.5);
                let part = g.mul(x, k);
                g.sum(all, part)
            });
            (g, all)
        };
        let (g, all) = sum(21_000);
        assert!(!g.is_full() && g.compile(&[all]).len() == 21_000);
        assert!(sum(22_000).0.is_full());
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
        // Kinks at the borders of cells and of the larger of two.
        assert!(off(&mut g, e) < 36, "{} of 1200 differ", off(&mut g, e));
    }

    /// How many slopes of `e` are not what its values say, of 400 places.
    fn off(g: &mut Graph, e: N) -> usize {
        let (value, pts, h) = (g.compile(&[e]), points(400), 2e-3);
        let beside = |step: V3| value.eval_points(&pts.iter().map(|&p| p + step).collect::<Vec<_>>(), 0.0);
        let along = |(axis, step): (u8, V3)| {
            let slope = g.deriv(e, axis);
            let d = g.compile(&[slope]).eval_points(&pts, 0.0);
            let (hi, lo) = (beside(step * h), beside(step * -h));
            (0..pts.len()).filter(|&i| ((hi[i] - lo[i]) / (2.0 * h) - d[i]).abs() > 0.05).count()
        };
        [(0, V3::X), (1, V3::Y), (2, V3::Z)].map(along).iter().sum()
    }

    #[test]
    fn a_few_outputs_come_without_the_steps_of_the_others() {
        let mut g = Graph::sharp();
        let p = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        let [x, y, z] = p;
        // They share some of their steps, and one step gives several values at once.
        let cells = g.tex(Tex::Cells, p);
        let (far, own) = (g.out(cells, 0), g.out(cells, 1));
        let wave = g.un(Un::Sin, x);
        let a = g.mul(wave, far);
        let b = g.select(a, y, own);
        let c = g.mul(y, z);
        let c = g.sum(c, x);
        let some = g.k(0.3);
        let d = g.soft(b, c, some);
        let (all, pts) = (g.compile(&[a, b, c, d]), points(64));
        let values = |p: &Program| p.eval(pts.len(), |i, q| at_point(i, pts[q], 0.0));
        let whole = values(&all);
        for few in [&[0][..], &[1], &[2], &[3], &[2, 0], &[3, 2, 1, 0]] {
            let some = values(&all.only(few));
            assert!(few.iter().zip(&some).all(|(&of, v)| *v == whole[of]), "{few:?}");
        }
        assert!(all.only(&[2]).len() == 1 && all.only(&[0, 1, 2, 3]).len() == all.len());
    }

    #[test]
    fn an_arc_has_the_slope_that_its_values_say() {
        let mut g = Graph::sharp();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        // The cosine goes from -.85 to .95, and the two are on either side of each other.
        let k = [0.05, 0.3, 0.6].map(|k| g.k(k));
        let turn = g.mul(z, k[1]);
        let turn = g.sum(turn, k[0]);
        let (a, b) = (g.mul(x, k[2]), g.sum(y, z));
        let arc = g.arc(a, b, turn);
        assert!(off(&mut g, arc) < 12, "{} of 1200 differ", off(&mut g, arc));
    }

    #[test]
    fn the_softer_of_two_lies_below_both_and_has_no_kink() {
        let mut g = Graph::sharp();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        let (half, some) = (g.k(0.5), g.k(0.1));
        let (a, b) = (g.mul(x, half), g.sum(y, z));
        // It goes over within .4 to 1, more slowly the higher up.
        let k = g.mul(y, some);
        let wide = g.k(0.7);
        let k = g.sum(k, wide);
        let e = g.soft(a, b, k);
        assert_eq!(off(&mut g, e), 0);
        let pts = points(400);
        let v = g.compile(&[a, b, k, e]).eval(pts.len(), |i, q| at_point(i, pts[q], 0.0));
        for q in 0..pts.len() {
            let (a, b, k, e) = (v[0][q], v[1][q], v[2][q], v[3][q]);
            let below = a.min(b) - e;
            assert!((-1e-6..k * 0.25 + 1e-6).contains(&below) && (below < 1e-6 || (a - b).abs() < k), "{a} {b} {k}: {e}");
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
