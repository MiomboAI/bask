//! Between what a program stays anywhere in a box, for eight boxes side by side
//! and up to `CHUNK` such groups at a time.
//!
//! What the program works out for a point of the box never leaves the bounds,
//! not by its last digit either: sums, products and roots are rounded here as
//! they are there, and rounding keeps numbers in their order. Functions that
//! are only nearly right are given a hair more room.

use crate::graph::{Bin, Input, Pattern, Tex, Un};
use crate::program::{arc, noise_at, soft, Inst, Op, Program, CHUNK, OUTPUTS};
use em_base::{Fx8, Ix8, Mx8, V3x8};
use std::array::from_fn;
use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The least and the most of eight values.
#[derive(Copy, Clone, Debug)]
pub struct Bounds {
    pub lo: Fx8,
    pub hi: Fx8,
}

/// Stands for all that is larger, so that nothing times it is still nothing.
const ENDLESS: f32 = 1e30;
/// Error of functions that are only nearly right, as a share of the result or
/// of 1.
const NEAR: f32 = 3e-6;

impl Bounds {
    pub fn new(lo: Fx8, hi: Fx8) -> Bounds {
        Bounds { lo, hi }
    }
    fn of(v: f32) -> Bounds {
        Bounds::new(Fx8::splat(v), Fx8::splat(v))
    }
    fn from(lo: f32, hi: f32) -> Bounds {
        Bounds::new(Fx8::splat(lo), Fx8::splat(hi))
    }
    /// Around all of these.
    fn around<const K: usize>(all: [Fx8; K]) -> Bounds {
        let (mut lo, mut hi) = (all[0], all[0]);
        for v in &all[1..] {
            (lo, hi) = (lo.min(*v), hi.max(*v));
        }
        Bounds::new(lo, hi)
    }
    fn union(self, o: Bounds) -> Bounds {
        Bounds::new(self.lo.min(o.lo), self.hi.max(o.hi))
    }
    /// What is in both, where it is known that something is.
    fn both(self, o: Bounds) -> Bounds {
        Bounds::new(self.lo.max(o.lo), self.hi.min(o.hi))
    }
    /// Without what is no number, which comes from what is endless.
    fn sound(self) -> Bounds {
        Bounds::new(self.lo.max(Fx8::splat(-ENDLESS)), self.hi.min(Fx8::splat(ENDLESS)))
    }
    fn wider(self, share: f32) -> Bounds {
        let room = |v: Fx8| (v.abs() + 1.0) * share;
        Bounds::new(self.lo - room(self.lo), self.hi + room(self.hi))
    }
    fn holds(self, v: f32) -> Mx8 {
        self.lo.le(Fx8::splat(v)) & self.hi.ge(Fx8::splat(v))
    }
    fn select(m: Mx8, a: Bounds, b: Bounds) -> Bounds {
        Bounds::new(m.select(a.lo, b.lo), m.select(a.hi, b.hi))
    }
    /// The ends of `f`, which goes only up.
    fn rising(self, f: impl Fn(Fx8) -> Fx8) -> Bounds {
        Bounds::new(f(self.lo), f(self.hi))
    }
    fn abs(self) -> Bounds {
        Bounds::new(self.lo.max(-self.hi).max(Fx8::zero()), self.hi.max(-self.lo))
    }
    /// `self * o + c`. A number times itself is never below nothing.
    fn mul_add(self, o: Bounds, c: Bounds, square: bool) -> Bounds {
        if square {
            let a = self.abs();
            return Bounds::new(a.lo.mul_add(a.lo, c.lo), a.hi.mul_add(a.hi, c.hi)).sound();
        }
        let ends = |c: Fx8| [(self.lo, o.lo), (self.lo, o.hi), (self.hi, o.lo), (self.hi, o.hi)].map(|(a, b)| a.mul_add(b, c));
        Bounds::new(Bounds::around(ends(c.lo)).lo, Bounds::around(ends(c.hi)).hi).sound()
    }
    fn mul(self, o: Bounds, square: bool) -> Bounds {
        if square {
            let a = self.abs();
            return Bounds::new(a.lo * a.lo, a.hi * a.hi).sound();
        }
        Bounds::around([self.lo * o.lo, self.lo * o.hi, self.hi * o.lo, self.hi * o.hi]).sound()
    }
    fn div(self, o: Bounds) -> Bounds {
        let ends = Bounds::around([self.lo / o.lo, self.lo / o.hi, self.hi / o.lo, self.hi / o.hi]).sound();
        Bounds::select(o.holds(0.0), Bounds::from(-ENDLESS, ENDLESS), ends)
    }
    fn sin(self) -> Bounds {
        // How many crests, or troughs, lie to the left of either end.
        let past = |v: Fx8, at: f32, room: f32| ((v + (v.abs() + 1.0) * (room * NEAR) - at) * (1.0 / TAU)).floor();
        let within = |at: f32| past(self.hi, at, 1.0).gt(past(self.lo, at, -1.0));
        let (ends, one) = (Bounds::around([self.lo.sin(), self.hi.sin()]).wider(NEAR), Fx8::splat(1.0 + NEAR));
        Bounds::new(within(-FRAC_PI_2).select(-one, ends.lo.max(-one)), within(FRAC_PI_2).select(one, ends.hi.min(one)))
    }
    fn pow(self, p: Bounds) -> Bounds {
        // The logarithm of the result is highest and lowest at two corners.
        let some = self.rising(|v| v.max(Fx8::splat(f32::MIN_POSITIVE)));
        let all = Bounds::around([some.lo.powf(p.lo), some.lo.powf(p.hi), some.hi.powf(p.lo), some.hi.powf(p.hi)]);
        // An error of a logarithm, which is below 90, grows with the power.
        let room = (p.abs().hi + 1.0) * (90.0 * NEAR);
        let all = Bounds::new(all.lo * room.inv().max(Fx8::zero()), all.hi * (room + 1.0)).sound();
        Bounds::select(self.lo.gt(Fx8::zero()), all, all.union(Bounds::of(0.0)))
    }
    fn less(self, o: Bounds) -> Bounds {
        let flag = |m: Mx8| m.select(Fx8::one(), Fx8::zero());
        Bounds::new(flag(self.hi.lt(o.lo)), flag(self.lo.lt(o.hi)))
    }
    /// `self > 0 ? a : b`
    fn pick(self, a: Bounds, b: Bounds) -> Bounds {
        Bounds::select(self.lo.gt(Fx8::zero()), a, Bounds::select(self.hi.le(Fx8::zero()), b, a.union(b)))
    }
}

/// Working memory; keep one per thread.
#[derive(Default)]
pub struct Bounder {
    regs: Vec<Reg>,
}

type Reg = [Cell<Bounds>; CHUNK];

/// Jumps that are followed on both sides, if a box has several.
const JUMPS: i32 = 3;

/// One pass through the program.
struct Pass<'a> {
    r: &'a [Reg],
    n: usize,
    /// Which side of the first, second and third jump, a bit for each.
    sides: i32,
    /// Jumps met so far in each box.
    met: [Cell<Ix8>; CHUNK],
}

impl Program {
    /// Bounds of every output in `groups` (at most `CHUNK`) groups of eight
    /// boxes. `input` supplies those of an input in group `g`; `output` receives
    /// `(index, g, bounds)`.
    ///
    /// Where a jump of the program runs through a box, as where one hole of a row
    /// ends and the next begins, it has to be looked at once for either side: what
    /// lies far from both holes is then seen to do so. `case` says for which, and
    /// how many cases there are comes back. All together hold what is in the box.
    pub fn bounds(&self, m: &mut Bounder, groups: usize, case: usize, input: impl Fn(Input, usize) -> Bounds, mut output: impl FnMut(usize, usize, Bounds)) -> usize {
        assert!(groups <= CHUNK);
        if m.regs.len() < self.regs {
            m.regs.resize_with(self.regs, || from_fn(|_| Cell::new(Bounds::of(0.0))));
        }
        let r = &m.regs[..];
        for &(d, v) in &self.consts {
            r[d as usize].iter().for_each(|c| c.set(Bounds::of(v)));
        }
        for &(x, d) in &self.inputs {
            for g in 0..groups {
                r[d as usize][g].set(input(x, g));
            }
        }
        let pass = Pass { r, n: groups, sides: case as i32, met: from_fn(|_| Cell::new(Ix8::splat(0))) };
        self.code.iter().for_each(|i| pass.exec(i));
        for (k, &o) in self.outputs.iter().enumerate() {
            (0..groups).for_each(|g| output(k, g, r[o as usize][g].get()));
        }
        let most = (0..groups).map(|g| pass.met[g].get().to_float().most() as i32).max().unwrap_or(0);
        1 << most.min(JUMPS)
    }
}

impl Pass<'_> {
    fn exec(&self, i: &Inst) {
        let [a, b, c, _] = i.args.map(|k| &self.r[k as usize]);
        let d = &self.r[i.dst as usize];
        let same = i.args[0] == i.args[1];
        macro_rules! each {
            ($g:ident => $f:expr) => {
                for $g in 0..self.n {
                    d[$g].set($f);
                }
            };
        }
        match i.op {
            Op::Un(u) => match u {
                Un::Slow => each!(g => a[g].get()),
                Un::Neg => each!(g => Bounds::new(-a[g].get().hi, -a[g].get().lo)),
                Un::Abs => each!(g => a[g].get().abs()),
                Un::Floor => each!(g => self.floor(a[g].get(), g)),
                Un::Sqrt => each!(g => a[g].get().rising(|v| v.max(Fx8::zero()).sqrt())),
                Un::Exp => each!(g => {
                    let v = a[g].get().rising(Fx8::exp);
                    Bounds::new(v.lo * (1.0 - NEAR), v.hi * (1.0 + NEAR)).sound()
                }),
                Un::Ln => each!(g => a[g].get().rising(Fx8::ln).wider(NEAR)),
                Un::Sin => each!(g => a[g].get().sin()),
                Un::Cos => each!(g => a[g].get().rising(|v| v + FRAC_PI_2).wider(NEAR).sin()),
                Un::Asin => each!(g => a[g].get().rising(Fx8::asin).wider(NEAR)),
                Un::Acos => each!(g => Bounds::new(a[g].get().hi.acos(), a[g].get().lo.acos()).wider(NEAR)),
                Un::Ease => each!(g => {
                    let ease = |k: Fx8| k * k * (Fx8::splat(3.0) - k * 2.0);
                    a[g].get().rising(|v| ease(v.saturate())).wider(NEAR)
                }),
                Un::EaseSlope => each!(g => {
                    let ends = [a[g].get().lo, a[g].get().hi].map(|v| v.saturate()).map(|k| k * k.inv() * 6.0);
                    let v = Bounds::around(ends);
                    Bounds::new(v.lo, a[g].get().holds(0.5).select(Fx8::splat(1.5), v.hi)).wider(NEAR)
                }),
                Un::EaseBend => each!(g => {
                    let v = a[g].get();
                    let at = |v: Fx8| Fx8::splat(6.0) - v.saturate() * 12.0;
                    let within = Bounds::new(at(v.hi), at(v.lo));
                    let some = v.hi.gt(Fx8::zero()) & v.lo.lt(Fx8::one());
                    let all = v.lo.gt(Fx8::zero()) & v.hi.lt(Fx8::one());
                    Bounds::select(all, within, Bounds::select(some, within.union(Bounds::of(0.0)), Bounds::of(0.0)))
                }),
            },
            Op::Bin(f) => match f {
                Bin::Add => each!(g => Bounds::new(a[g].get().lo + b[g].get().lo, a[g].get().hi + b[g].get().hi)),
                Bin::Sub => each!(g => Bounds::new(a[g].get().lo - b[g].get().hi, a[g].get().hi - b[g].get().lo)),
                Bin::Mul => each!(g => a[g].get().mul(b[g].get(), same)),
                Bin::Div => each!(g => a[g].get().div(b[g].get())),
                Bin::Min => each!(g => Bounds::new(a[g].get().lo.min(b[g].get().lo), a[g].get().hi.min(b[g].get().hi))),
                Bin::Max => each!(g => Bounds::new(a[g].get().lo.max(b[g].get().lo), a[g].get().hi.max(b[g].get().hi))),
                Bin::Pow => each!(g => a[g].get().pow(b[g].get())),
                Bin::Atan2 => each!(g => self.atan2(a[g].get(), b[g].get(), g)),
                Bin::Less => each!(g => a[g].get().less(b[g].get())),
            },
            Op::Mad => each!(g => a[g].get().mul_add(b[g].get(), c[g].get(), same)),
            Op::Sel => each!(g => a[g].get().pick(b[g].get(), c[g].get())),
            // It goes up with either and down with how round it is.
            Op::Soft => each!(g => {
                let (a, b, k) = (a[g].get(), b[g].get(), c[g].get());
                Bounds::new(soft(a.lo, b.lo, k.hi), soft(a.hi, b.hi, k.lo)).wider(NEAR)
            }),
            // It goes up with either and down with how much the two face the same way.
            Op::Arc => each!(g => {
                let (a, b, k) = (a[g].get(), b[g].get(), c[g].get());
                Bounds::new(arc(a.lo, b.lo, k.hi), arc(a.hi, b.hi, k.lo)).wider(NEAR)
            }),
            Op::Tex(t, outs) => {
                for g in 0..self.n {
                    let v = tex(t, outs as usize, i.args.map(|k| self.r[k as usize][g].get()));
                    v.iter().take(outs as usize).enumerate().for_each(|(k, &v)| self.r[i.dst as usize + k][g].set(v));
                }
            }
        }
    }

    /// Boxes with a jump in them, and which of these are to be taken as if they
    /// lay beyond it.
    fn side(&self, jump: Mx8, g: usize) -> (Mx8, Mx8) {
        let met = self.met[g].get();
        let known = Ix8::splat(JUMPS).gt(met) & jump;
        if !jump.any() {
            return (known, known);
        }
        let beyond = (0..JUMPS).filter(|k| self.sides >> k & 1 == 1).fold(Mx8::splat(false), |m, k| m | met.eq(Ix8::splat(k)));
        self.met[g].set(met + jump.select_int(Ix8::splat(1), Ix8::splat(0)));
        (known, known & beyond)
    }

    fn floor(&self, v: Bounds, g: usize) -> Bounds {
        let all = v.rising(Fx8::floor);
        let (jumps, beyond) = self.side(all.hi.eq(all.lo + 1.0), g);
        let one = beyond.select(all.hi, all.lo);
        Bounds::select(jumps, Bounds::new(one, one), all)
    }

    /// The angle of all points between these heights and these widths.
    fn atan2(&self, y: Bounds, x: Bounds, g: usize) -> Bounds {
        let angle = |y: Bounds| Bounds::around([y.lo.atan2(x.lo), y.lo.atan2(x.hi), y.hi.atan2(x.lo), y.hi.atan2(x.hi)]);
        // Half a turn one way is half a turn the other way, and nothing at all
        // has a sign that says which.
        let (zero, minus) = (Fx8::zero(), Fx8::splat(-0.0));
        let y = Bounds::new(y.lo.eq(zero).select(zero, y.lo), y.hi.eq(zero).select(minus, y.hi));
        let across = y.holds(0.0) & x.lo.lt(zero);
        let (jumps, beyond) = self.side(across & x.hi.lt(zero), g);
        let half = Bounds::select(beyond, angle(Bounds::new(zero, y.hi.max(zero))), angle(Bounds::new(y.lo.min(minus), minus)));
        let whole = Bounds::select(across | (x.holds(0.0) & y.holds(0.0)), Bounds::from(-PI, PI), angle(y));
        Bounds::select(jumps, half, whole).wider(NEAR)
    }
}

/// What one layer of a pattern stays within wherever one is: the least and the
/// most of it, the most of its slope, and how fast that changes at most.
fn reach(p: Pattern) -> [f32; 4] {
    match p {
        Pattern::Fbm => [-1.875, 1.875, 5.8, 24.0],
        Pattern::Spots => [0.0, 1.0, 16.0, ENDLESS],
        Pattern::Scratch => [0.0, 1.0, 180.0, ENDLESS],
        Pattern::Waves => [-0.83, 0.83, 5.5, 38.0],
        Pattern::Eroded => [0.0, 1.0, ENDLESS, ENDLESS],
    }
}

/// Bounds of a noise: what it is in the middle of a box, and how far it can
/// change from there to a corner. Blurring only makes it change less.
fn tex(t: Tex, outs: usize, [x, y, z, w]: [Bounds; 4]) -> [Bounds; OUTPUTS] {
    let mid = |b: Bounds| (b.lo + b.hi) * 0.5;
    let half = |b: Bounds| (b.hi - b.lo) * 0.5;
    let far = V3x8::new(half(x), half(y), half(z)).len() * (1.0 + NEAR) + (x.abs().hi + y.abs().hi + z.abs().hi) * NEAR;
    // Whether two cells meet somewhere in the box tells how much changes in it.
    let v = noise_at(t, outs.max(2), V3x8::new(mid(x), mid(y), mid(z)), w.hi);
    let near = |k: usize, change: Fx8, least: f32, most: f32| {
        Bounds::new(v[k] - change, v[k] + change).wider(NEAR).both(Bounds::from(least, most))
    };
    match t {
        Tex::Layers { pattern, octaves, gain } => {
            let gain = gain as f32 / 256.0;
            let layers = if pattern == Pattern::Eroded { 1 } else { octaves as i32 };
            let sum = |of: f32| (0..layers).map(|i| em_base::power::power(gain * of, i)).sum::<f32>();
            let [least, most, steep, bend] = reach(pattern);
            let (steep, bend) = (steep * sum(2.0), bend * sum(4.0));
            from_fn(|k| match k {
                0 => near(0, far * steep, least * sum(1.0) - NEAR, most * sum(1.0) + NEAR),
                1 | 2 => Bounds::from(0.0, ENDLESS),
                _ => near(k, far * bend, -steep, steep),
            })
        }
        Tex::Cells => {
            // The nearest point is the same one all over the box.
            let one = v[1].gt(far * 2.0 + 4.0 * NEAR);
            let turns = one.select(far / (v[0] - far).max(Fx8::splat(1e-6)), Fx8::splat(2.0));
            from_fn(|k| match k {
                0 => near(0, far, 0.0, 2.0),
                1 => near(1, far * 2.0, 0.0, 2.0),
                2 => Bounds::select(one, Bounds::new(v[2], v[2]), Bounds::from(0.0, 1.0)),
                3 => Bounds::from(0.0, 1.0),
                4..=6 => near(k, turns, -1.0 - NEAR, 1.0 + NEAR),
                _ => Bounds::from(-2.0, 2.0),
            })
        }
        Tex::Lot => [Bounds::from(0.0, 1.0); OUTPUTS],
        Tex::Saw => {
            let whole = x.rising(Fx8::floor);
            let part = Bounds::new(x.lo - whole.lo, x.hi - whole.lo);
            let part = Bounds::select(whole.lo.eq(whole.hi), part, Bounds::from(0.0, 1.0));
            // Where it is blurred it lies nearer to the middle.
            let part = Bounds::select(w.hi.gt(Fx8::zero()), part.union(Bounds::of(0.5)), part);
            from_fn(|k| match k {
                0 => part.wider(NEAR),
                2 => Bounds::new(x.lo - part.hi, x.hi - part.lo).union(whole).wider(NEAR),
                _ => Bounds::from(0.0, 1.0),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    use em_base::{hash::Rng, v3, Aabb, V3};

    /// Bounds of all outputs in one box, all cases together.
    fn within(p: &Program, b: Aabb) -> Vec<(f32, f32)> {
        let side = |i: Input, v: V3| Fx8::splat(at_point(i, v, 0.0));
        let mut out = vec![(f32::INFINITY, f32::NEG_INFINITY); p.outputs()];
        let (mut case, mut cases) = (0, 1);
        while case < cases {
            let input = |i: Input, _| Bounds::new(side(i, b.lo), side(i, b.hi));
            let more = p.bounds(&mut Bounder::default(), 1, case, input, |k, _, v| out[k] = (out[k].0.min(v.lo.lane(3)), out[k].1.max(v.hi.lane(3))));
            (case, cases) = (case + 1, cases.max(more));
        }
        out
    }

    /// A formula drawn by lot, with all that there is in it but what is endless.
    fn formula(g: &mut Graph, r: &mut Rng, deep: u32) -> N {
        if deep == 0 || r.f() < 0.1 {
            return match r.u32() % 4 {
                3 => g.k(r.range(-2.0, 2.0)),
                i => g.input([Input::X, Input::Y, Input::Z][i as usize]),
            };
        }
        const ONE: [Un; 13] =
            [Un::Neg, Un::Abs, Un::Floor, Un::Sqrt, Un::Exp, Un::Ln, Un::Sin, Un::Cos, Un::Asin, Un::Acos, Un::Ease, Un::EaseSlope, Un::EaseBend];
        const TWO: [Bin; 9] = [Bin::Add, Bin::Sub, Bin::Mul, Bin::Div, Bin::Min, Bin::Max, Bin::Pow, Bin::Atan2, Bin::Less];
        let kinds = [Pattern::Fbm, Pattern::Spots, Pattern::Scratch, Pattern::Waves];
        let between = |g: &mut Graph, n: N, lo: f32, hi: f32| {
            let (lo, hi) = (g.k(lo), g.k(hi));
            let n = g.bin(Bin::Max, n, lo);
            g.bin(Bin::Min, n, hi)
        };
        let a = formula(g, r, deep - 1);
        let a = between(g, a, -50.0, 50.0);
        match r.u32() % 14 {
            0..=3 => g.un(ONE[r.u32() as usize % ONE.len()], a),
            12 => {
                let b = formula(g, r, deep - 1);
                let (b, k) = (between(g, b, -50.0, 50.0), g.k(r.range(0.0, 2.0)));
                g.soft(a, b, k)
            }
            13 => {
                let (b, c) = (formula(g, r, deep - 1), formula(g, r, deep - 1));
                let (b, c) = (between(g, b, -50.0, 50.0), between(g, c, -0.99, 1.0));
                g.arc(a, b, c)
            }
            4 => g.mul(a, a),
            5 => {
                let (b, c) = (formula(g, r, deep - 1), formula(g, r, deep - 1));
                g.select(a, b, c)
            }
            6 => {
                let (b, c) = (formula(g, r, deep - 1), formula(g, r, deep - 1));
                let (t, outs) = match r.u32() % 3 {
                    0 => (Tex::Cells, 10),
                    1 => (Tex::Saw, 5),
                    _ => (Tex::Layers { pattern: kinds[r.u32() as usize % 4], octaves: 2, gain: 128 }, 6),
                };
                let t = g.tex(t, [a, b, c]);
                g.out(t, (r.u32() % outs) as u8)
            }
            _ => {
                let b = formula(g, r, deep - 1);
                let op = TWO[r.u32() as usize % TWO.len()];
                let b = match op {
                    Bin::Pow => between(g, b, 0.0, 3.0),
                    Bin::Div => between(g, b, 0.1, 9.0),
                    _ => b,
                };
                g.bin(op, a, b)
            }
        }
    }

    #[test]
    fn nothing_leaves_its_bounds() {
        let mut r = Rng::new(7);
        let mut close = 0;
        for k in 0..4000 {
            // Patterns are blurred by slopes, and where these are endless there is no
            // telling: so what is blurred here is simple.
            let (mut g, deep) = if k % 4 > 0 { (Graph::sharp(), 5) } else { (Graph::new(), 3) };
            let n = formula(&mut g, &mut r, deep);
            let slopes = [0, 1, 2].map(|a| g.deriv(n, a));
            let p = g.compile(&[&[n], &slopes[..]].concat());
            let size = 10f32.powf(r.range(-3.0, 0.7));
            let lo = v3(r.range(-3.0, 3.0), r.range(-3.0, 3.0), r.range(-3.0, 3.0)).map(|v| if k % 5 == 0 { v.round() } else { v });
            let b = Aabb::new(lo, lo + v3(size, size * r.f(), size * r.f()));
            let bounds = within(&p, b);
            let some = (0..56).map(|_| b.lo + (b.hi - b.lo) * v3(r.f(), r.f(), r.f())).map(|q| q.min(b.hi)).chain(b.corners()).collect::<Vec<_>>();
            let values = p.eval(some.len(), |i, q| at_point(i, some[q], 0.0));
            for (what, (&(least, most), all)) in bounds.iter().zip(&values).enumerate() {
                for (q, v) in some.iter().zip(all) {
                    assert!((least..=most).contains(v) || v.abs() > ENDLESS || v.is_nan() && what > 0, "{k}, output {what}: {v} at {q:?} is not in {least}..{most} of {b:?}: {p:?}");
                }
            }
            close += (bounds[0].1 - bounds[0].0 < 1.0) as u32;
        }
        assert!(close > 1500, "{close} of 4000 bounds tell something");
    }

    /// A row of round holes, a unit apart, and its slopes.
    fn holes() -> Program {
        let mut g = Graph::sharp();
        let (x, z, half, r) = (g.input(Input::X), g.input(Input::Z), g.k(0.5), g.k(0.3));
        let t = g.tex(Tex::Saw, [x, half, half]);
        let part = g.out(t, 0);
        let u = g.sub(part, half);
        let (uu, zz) = (g.mul(u, u), g.mul(z, z));
        let sum = g.sum(uu, zz);
        let far = g.un(Un::Sqrt, sum);
        let n = g.sub(r, far);
        let slopes = [0, 1, 2].map(|a| g.deriv(n, a));
        g.compile(&[&[n], &slopes[..]].concat())
    }

    #[test]
    fn a_border_between_two_holes_is_far_from_both() {
        // The last part of a hole and the first of the next one are half a unit
        // from the middles; a box around them that were taken for any part of
        // a hole could never be told from one.
        let b = Aabb::new(v3(1.98, 0.0, -0.02), v3(2.02, 9.0, 0.02));
        let v = within(&holes(), b);
        assert!(v[0].1 < -0.17 && v[0].0 > -0.23, "{v:?}");
        // Along the holes nothing changes.
        assert_eq!(v[2], (0.0, 0.0));
    }
}
