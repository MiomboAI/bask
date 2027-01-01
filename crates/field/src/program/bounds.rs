//! Conservative interval bounds for compiled fields, used to prune empty
//! regions before sampling points.

use super::{at_point, noise_at, Op, Program};
use crate::graph::{Bin, Input, Pattern, Tex, Un};
use crate::range;
use em_base::{Fx8, V3, V3x8};

const ANY: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];

fn finite(a: [f32; 2]) -> bool {
    a[0].is_finite() && a[1].is_finite()
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    if !finite(a) || !finite(b) { return ANY; }
    let out = [a[0] + b[0], a[1] + b[1]];
    if a[0] == a[1] && b[0] == b[1] { out } else { [out[0].next_down(), out[1].next_up()] }
}

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    if !finite(a) || !finite(b) { return ANY; }
    let out = [a[0] - b[1], a[1] - b[0]];
    if a[0] == a[1] && b[0] == b[1] { out } else { [out[0].next_down(), out[1].next_up()] }
}

fn mul(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    if !finite(a) || !finite(b) { return ANY; }
    if (a[0] == 0.0 && a[1] == 0.0) || (b[0] == 0.0 && b[1] == 0.0) { return [0.0, 0.0]; }
    let p = [a[0] * b[0], a[0] * b[1], a[1] * b[0], a[1] * b[1]];
    let out = [p[0].min(p[1]).min(p[2]).min(p[3]), p[0].max(p[1]).max(p[2]).max(p[3])];
    if a[0] == a[1] && b[0] == b[1] { out } else { [out[0].next_down(), out[1].next_up()] }
}

fn sqr(a: [f32; 2]) -> [f32; 2] {
    if !finite(a) { return [0.0, f32::INFINITY]; }
    let (s0, s1) = (a[0] * a[0], a[1] * a[1]);
    let lo = if a[0] <= 0.0 && a[1] >= 0.0 { 0.0 } else { s0.min(s1).next_down().max(0.0) };
    let hi = s0.max(s1);
    [lo, if a[0] == a[1] { hi } else { hi.next_up() }]
}

impl Program {
    /// Conservative `[min, max]` bounds for output 0 over a bare-point box
    /// `x × y × z` with footprint in `foot` at time 0. Any unmodelled op widens
    /// safely to `[-inf, +inf]`.
    pub fn eval_bounds(&self, x: [f32; 2], y: [f32; 2], z: [f32; 2], foot: [f32; 2]) -> [f32; 2] {
        if self.outputs.is_empty() {
            return [0.0, 0.0];
        }
        let mut stack = [[0.0f32; 2]; 64];
        let mut heap = Vec::new();
        let r: &mut [[f32; 2]] = if self.regs <= stack.len() {
            &mut stack[..self.regs]
        } else {
            heap.resize(self.regs, [0.0, 0.0]);
            &mut heap
        };
        for &(d, v) in &self.consts {
            r[d as usize] = [v, v];
        }
        for &(inp, d) in &self.inputs {
            r[d as usize] = match inp {
                Input::X | Input::Wx => x,
                Input::Y | Input::Wy => y,
                Input::Z | Input::Wz => z,
                Input::Foot => foot,
                other => {
                    let v = at_point(other, V3::ZERO, 0.0);
                    [v, v]
                }
            };
        }
        for inst in &self.code {
            let d = inst.dst as usize;
            match inst.op {
                Op::Un(u) => {
                    let a = r[inst.args[0] as usize];
                    r[d] = match u {
                        Un::Neg => [-a[1], -a[0]],
                        Un::Abs => {
                            if a[0] >= 0.0 { a } else if a[1] <= 0.0 { [-a[1], -a[0]] } else { [0.0, (-a[0]).max(a[1])] }
                        }
                        Un::Floor => if finite(a) { [a[0].floor(), a[1].floor()] } else { ANY },
                        Un::Sqrt => {
                            let lo = a[0].max(0.0).sqrt();
                            let hi = if a[1].is_finite() { a[1].max(0.0).sqrt() } else { f32::INFINITY };
                            [lo.next_down().max(0.0), if hi.is_finite() { hi.next_up() } else { hi }]
                        }
                        Un::Ease => {
                            let ease = |v: f32| {
                                let t = v.clamp(0.0, 1.0);
                                t * t * (3.0 - 2.0 * t)
                            };
                            let lo = if a[0] <= 0.0 { 0.0 } else if a[0] >= 1.0 { 1.0 } else { ease(a[0]).next_down().max(0.0) };
                            let hi = if a[1] <= 0.0 { 0.0 } else if a[1] >= 1.0 { 1.0 } else { ease(a[1]).next_up().min(1.0) };
                            [lo, hi]
                        }
                        Un::Slow => a,
                        Un::Sin | Un::Cos => [-1.001, 1.001],
                        _ => ANY,
                    };
                }
                Op::Bin(b) => {
                    let (a, bv) = (r[inst.args[0] as usize], r[inst.args[1] as usize]);
                    r[d] = match b {
                        Bin::Add => add(a, bv),
                        Bin::Sub => sub(a, bv),
                        Bin::Mul => if inst.args[0] == inst.args[1] { sqr(a) } else { mul(a, bv) },
                        Bin::Div => {
                            if finite(a) && finite(bv) && (bv[0] > 0.0 || bv[1] < 0.0) {
                                let q = [a[0] / bv[0], a[0] / bv[1], a[1] / bv[0], a[1] / bv[1]];
                                [q[0].min(q[1]).min(q[2]).min(q[3]).next_down(), q[0].max(q[1]).max(q[2]).max(q[3]).next_up()]
                            } else {
                                ANY
                            }
                        }
                        Bin::Min => [a[0].min(bv[0]), a[1].min(bv[1])],
                        Bin::Max => [a[0].max(bv[0]), a[1].max(bv[1])],
                        Bin::Less => if a[1] < bv[0] { [1.0, 1.0] } else if a[0] >= bv[1] { [0.0, 0.0] } else { [0.0, 1.0] },
                        _ => ANY,
                    };
                }
                Op::Mad => {
                    let (a, b, c) = (r[inst.args[0] as usize], r[inst.args[1] as usize], r[inst.args[2] as usize]);
                    let prod = if inst.args[0] == inst.args[1] { sqr(a) } else { mul(a, b) };
                    r[d] = add(prod, c);
                }
                Op::Sel => {
                    let (c, a, b) = (r[inst.args[0] as usize], r[inst.args[1] as usize], r[inst.args[2] as usize]);
                    r[d] = if c[0] > 0.0 { a } else if c[1] <= 0.0 { b } else { [a[0].min(b[0]), a[1].max(b[1])] };
                }
                Op::Soft | Op::Arc => r[d] = ANY,
                Op::Tex(t, outs) => {
                    let outs = outs as usize;
                    for k in 0..outs {
                        r[d + k] = ANY;
                    }
                    let [ax, ay, az, aw] = inst.args.map(|k| r[k as usize]);
                    if finite(ax) && finite(ay) && finite(az) && finite(aw) && ax[0] == ax[1] && ay[0] == ay[1] && az[0] == az[1] && aw[0] == aw[1] {
                        let out = noise_at(t, outs, V3x8::new(Fx8::splat(ax[0]), Fx8::splat(ay[0]), Fx8::splat(az[0])), Fx8::splat(aw[0]));
                        for k in 0..outs {
                            let v = out[k].lane(0);
                            r[d + k] = [v, v];
                        }
                        continue;
                    }
                    match t {
                        Tex::Layers { pattern, octaves, gain } => {
                            let (g, w0) = (gain as f32 / 256.0, if aw[0].is_finite() { aw[0].max(0.0) } else { 0.0 });
                            let (mut sum_amp, mut sum_k_amp, mut amp, mut freq) = (0.0f32, 0.0f32, 1.0f32, 1.0f32);
                            for _ in 0..octaves {
                                sum_amp += amp;
                                sum_k_amp += (1.5 - w0 * (freq * 2.0)).clamp(0.0, 1.0) * amp;
                                amp *= g;
                                freq *= 2.0;
                            }
                            if outs > 0 {
                                r[d] = match pattern {
                                    Pattern::Fbm => [-1.88 * sum_k_amp, 1.88 * sum_k_amp],
                                    Pattern::Spots | Pattern::Scratch => [0.0, sum_amp * 1.001],
                                    Pattern::Eroded => range::bounds(),
                                    Pattern::Waves => [-0.83 * sum_k_amp, 0.83 * sum_k_amp],
                                };
                            }
                        }
                        Tex::Cells => {
                            if outs > 0 { r[d] = [0.0, 2.0]; }
                            if outs > 1 { r[d + 1] = [0.0, 3.5]; }
                            if outs > 2 { r[d + 2] = [0.0, 1.0]; }
                        }
                        Tex::Lot | Tex::Saw => {
                            if outs > 0 { r[d] = [0.0, 1.0]; }
                        }
                    }
                }
            }
        }
        r[self.outputs[0] as usize]
    }
}

#[cfg(test)]
mod tests {
    use crate::*;
    use em_base::{hash::Rng, v3, V3};

    #[test]
    fn eval_bounds_contains_all_sampled_values() {
        let mut g = Graph::new();
        let [x, y, z] = [Input::X, Input::Y, Input::Z].map(|i| g.input(i));
        let k = g.k(0.01);
        let p = [g.mul(x, k), g.mul(y, k), g.mul(z, k)];
        let fbm_t = g.tex(Tex::Layers { pattern: Pattern::Fbm, octaves: 4, gain: 128 }, p);
        let fbm = g.out(fbm_t, 0);
        let c1500 = g.k(-1500.0);
        let c_inv = g.k(1.0 / 1000.0);
        let shifted = g.sum(y, c1500);
        let ramp = g.mul(shifted, c_inv);
        let mask = g.un(Un::Ease, ramp);
        let c1 = g.k(1.0);
        let lifted = g.sum(fbm, c1);
        let out = g.mul(mask, lifted);
        let prog = g.compile(&[out]);
        let mut rng = Rng::new(71);
        for yr in [[-100.0, 500.0], [1200.0, 2800.0]] {
            let [lo, hi] = prog.eval_bounds([-500.0, 500.0], yr, [-500.0, 500.0], [0.5, 0.5]);
            let pts: Vec<V3> = (0..200).map(|_| v3(rng.range(-500.0, 500.0), rng.range(yr[0], yr[1]), rng.range(-500.0, 500.0))).collect();
            for &v in &prog.eval_points_foot(&pts, &[0.5]) {
                assert!(v >= lo && v <= hi, "{v} outside [{lo}, {hi}]");
            }
            if yr[1] < 1000.0 {
                assert_eq!([lo, hi], [0.0, 0.0]);
            }
        }
        let mut g2 = Graph::new();
        let (gx, gz) = (g2.input(Input::X), g2.input(Input::Z));
        let xx = g2.mul(gx, gx);
        let zz = g2.mul(gz, gz);
        let r2 = g2.sum(xx, zz);
        let len = g2.un(Un::Sqrt, r2);
        let [lo, hi] = g2.compile(&[len]).eval_bounds([-50.0, 50.0], [0.0, 0.0], [100.0, 200.0], [0.0, 0.0]);
        assert!(lo >= 99.9 && lo <= 100.0 && hi >= 206.1 && hi <= 207.0, "[{lo}, {hi}]");
    }
}
