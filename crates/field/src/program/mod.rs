//! The register machine that runs compiled fields.

use crate::graph::{Bin, Input, Pattern, Tex, Un};
use em_base::{Fx8, V3};
use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};


mod bounds;
mod exec;
use exec::exec;
pub(crate) use exec::{arc, noise_at, soft, OUTPUTS, SAME};
/// Points per run: `CHUNK` groups of eight lanes. Large enough that decoding
/// an instruction costs nothing, small enough that registers stay in L1.
pub const CHUNK: usize = 8;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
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

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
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

thread_local! {
    static SCRATCH: RefCell<Machine> = RefCell::new(Machine::default());
}

fn with_machine<R>(f: impl FnOnce(&mut Machine) -> R) -> R {
    SCRATCH.with(|cell| match cell.try_borrow_mut() {
        Ok(mut m) => f(&mut m),
        Err(_) => f(&mut Machine::default()),
    })
}

/// Deterministic 64-bit FNV-1a hasher for structural program keys.
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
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
        let mut h = KeyHasher(0xcbf2_9ce4_8422_2325);
        self.code.hash(&mut h);
        self.consts.len().hash(&mut h);
        for &(r, v) in &self.consts {
            r.hash(&mut h);
            v.to_bits().hash(&mut h);
        }
        self.inputs.hash(&mut h);
        self.outputs.hash(&mut h);
        self.regs.hash(&mut h);
        h.finish()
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

    #[inline(always)]
    fn ensure_regs(&self, m: &mut Machine) {
        if m.regs.len() < self.regs {
            m.regs.resize_with(self.regs, || std::array::from_fn(|_| Cell::new(Fx8::zero())));
        }
    }

    /// Load constant registers across all `CHUNK` slots once before a batched run.
    fn load_consts(&self, r: &[Reg]) {
        for &(d, v) in &self.consts {
            let splat = Fx8::splat(v);
            r[d as usize].iter().for_each(|c| c.set(splat));
        }
    }

    #[inline(always)]
    fn store_outputs(&self, r: &[Reg], groups: usize, first: usize, n: usize, out: &mut [Vec<f32>]) {
        for (k, &o) in self.outputs.iter().enumerate() {
            let dst = &mut out[k];
            let reg = &r[o as usize];
            for g in 0..groups {
                let at = first + g * 8;
                let v = reg[g].get();
                if at + 8 <= n {
                    v.store(&mut dst[at..at + 8]);
                } else {
                    let tail = &mut dst[at..n];
                    tail.copy_from_slice(&v.to_array()[..tail.len()]);
                }
            }
        }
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
        self.ensure_regs(m);
        let r = &m.regs[..];
        for &(d, v) in &self.consts {
            let splat = Fx8::splat(v);
            for g in 0..groups {
                r[d as usize][g].set(splat);
            }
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
        self.eval_dyn(n, &input)
    }

    #[inline(never)]
    fn eval_dyn(&self, n: usize, input: &dyn Fn(Input, usize) -> f32) -> Vec<Vec<f32>> {
        if n == 0 {
            return vec![vec![]; self.outputs.len()];
        }
        with_machine(|m| {
            self.ensure_regs(m);
            let r = &m.regs[..];
            self.load_consts(r);
            let mut out = vec![vec![0.0; n]; self.outputs.len()];
            for first in (0..n).step_by(CHUNK * 8) {
                let count = (n - first).min(CHUNK * 8);
                let groups = count.div_ceil(8);
                for &(x, d) in &self.inputs {
                    for g in 0..groups {
                        let base = first + g * 8;
                        let v = if base + 8 <= n {
                            Fx8::from_array(std::array::from_fn(|l| input(x, base + l)))
                        } else {
                            Fx8::from_array(std::array::from_fn(|l| input(x, (base + l).min(n - 1))))
                        };
                        r[d as usize][g].set(v);
                    }
                }
                for i in &self.code {
                    exec(i, r, groups);
                }
                self.store_outputs(r, groups, first, n, &mut out);
            }
            out
        })
    }

    /// Evaluate every output at bare points in space, with optional per-point
    /// (or uniform 1-element) footprint `foot`.
    fn eval_at_points(&self, pts: &[V3], foot: Option<&[f32]>, time: f32) -> Vec<Vec<f32>> {
        let n = pts.len();
        if n == 0 {
            return vec![vec![]; self.outputs.len()];
        }
        let uniform_foot = foot.and_then(|f| (f.len() == 1).then_some(f[0]));
        let foot_slice = foot.filter(|f| f.len() > 1);
        debug_assert!(foot_slice.is_none_or(|f| f.len() == n));
        with_machine(|m| {
            self.ensure_regs(m);
            let r = &m.regs[..];
            self.load_consts(r);
            let mut varying: Vec<(u8, u16)> = Vec::with_capacity(self.inputs.len());
            for &(x, d) in &self.inputs {
                match x {
                    Input::X | Input::Wx => varying.push((0, d)),
                    Input::Y | Input::Wy => varying.push((1, d)),
                    Input::Z | Input::Wz => varying.push((2, d)),
                    Input::Foot if foot_slice.is_some() => varying.push((3, d)),
                    Input::Foot if uniform_foot.is_some() => {
                        let splat = Fx8::splat(uniform_foot.unwrap());
                        r[d as usize].iter().for_each(|c| c.set(splat));
                    }
                    _ => {
                        let splat = Fx8::splat(at_point(x, V3::ZERO, time));
                        r[d as usize].iter().for_each(|c| c.set(splat));
                    }
                }
            }
            let mut out = vec![vec![0.0; n]; self.outputs.len()];
            let fs = foot_slice.unwrap_or(&[]);
            for first in (0..n).step_by(CHUNK * 8) {
                let groups = (n - first).min(CHUNK * 8).div_ceil(8);
                for &(axis, d) in &varying {
                    let reg = &r[d as usize];
                    for g in 0..groups {
                        let base = first + g * 8;
                        let arr = if base + 8 <= n {
                            if axis == 3 {
                                fs[base..base + 8].try_into().unwrap()
                            } else {
                                let s = &pts[base..base + 8];
                                match axis {
                                    0 => [s[0].x, s[1].x, s[2].x, s[3].x, s[4].x, s[5].x, s[6].x, s[7].x],
                                    1 => [s[0].y, s[1].y, s[2].y, s[3].y, s[4].y, s[5].y, s[6].y, s[7].y],
                                    _ => [s[0].z, s[1].z, s[2].z, s[3].z, s[4].z, s[5].z, s[6].z, s[7].z],
                                }
                            }
                        } else {
                            let last = n - 1;
                            match axis {
                                0 => std::array::from_fn(|l| pts[(base + l).min(last)].x),
                                1 => std::array::from_fn(|l| pts[(base + l).min(last)].y),
                                2 => std::array::from_fn(|l| pts[(base + l).min(last)].z),
                                _ => std::array::from_fn(|l| fs[(base + l).min(last)]),
                            }
                        };
                        reg[g].set(Fx8::from_array(arr));
                    }
                }
                for i in &self.code {
                    exec(i, r, groups);
                }
                self.store_outputs(r, groups, first, n, &mut out);
            }
            out
        })
    }

    /// Every output at bare points in space, away from any surface.
    pub fn eval_points_all(&self, pts: &[V3], time: f32) -> Vec<Vec<f32>> {
        self.eval_at_points(pts, None, time)
    }

    /// The first output at points in space, away from any surface.
    pub fn eval_points(&self, pts: &[V3], time: f32) -> Vec<f32> {
        self.eval_at_points(pts, None, time).swap_remove(0)
    }

    /// The first output at bare points in space with per-point footprint
    /// `foot` (or a single uniform footprint if `foot.len() == 1`) at time 0.
    pub fn eval_points_foot(&self, pts: &[V3], foot: &[f32]) -> Vec<f32> {
        self.eval_at_points(pts, Some(foot), 0.0).swap_remove(0)
    }
}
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

    #[test]
    fn fast_eval_paths_match_general_eval() {
        let mut g = Graph::new();
        let [x, y, z, f] = [Input::X, Input::Y, Input::Z, Input::Foot].map(|i| g.input(i));
        let xy = g.mul(x, y);
        let a = g.sum(xy, z);
        let b = g.sum(x, f);
        let p = g.compile(&[a, b]);
        let pts = points(73);
        let feet: Vec<f32> = (0..pts.len()).map(|i| 0.1 + i as f32 * 0.02).collect();
        assert_eq!(p.eval_points_all(&pts, 1.25), p.eval(pts.len(), |i, k| at_point(i, pts[k], 1.25)));
        let pf = g.compile(&[b]);
        assert_eq!(pf.eval_points_foot(&pts, &feet), pf.eval(pts.len(), |i, k| if i == Input::Foot { feet[k] } else { at_point(i, pts[k], 0.0) }).swap_remove(0));
        assert_eq!(pf.eval_points_foot(&pts, &[0.5]), pf.eval(pts.len(), |i, k| if i == Input::Foot { 0.5 } else { at_point(i, pts[k], 0.0) }).swap_remove(0));
        assert_eq!(p.key(), p.clone().key());
        assert_ne!(p.key(), p.turned([1, 2, 0]).key());
    }
}
