//! The expression graph: construction, simplification, differentiation.

use crate::noise;
use crate::program::{Inst, Op, Program};
use std::collections::HashMap;

/// What a program may read about the point it is evaluated at.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Input {
    /// Position in object space.
    X,
    Y,
    Z,
    /// Unit normal in object space.
    Nx,
    Ny,
    Nz,
    /// Surface coordinates.
    U,
    V,
    /// Object-space gradients of the surface coordinates.
    Ux,
    Uy,
    Uz,
    Vx,
    Vy,
    Vz,
    /// Position in world space.
    Wx,
    Wy,
    Wz,
    /// Random value in [0, 1) fixed per object instance.
    Id,
    /// Radius of the sample footprint in object space.
    Foot,
    /// Seconds since the shot began.
    Time,
    /// Cosine between the normal and the direction to the viewer.
    Facing,
    /// Height component of the world-space normal: 1 where dust settles.
    Up,
    /// Strongest curvature of the shape, 1/cm; positive on outward edges.
    Curve,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Un {
    Neg,
    Abs,
    Floor,
    Sqrt,
    Exp,
    Ln,
    Sin,
    Cos,
    Asin,
    Acos,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Pow,
    Atan2,
    /// 1 where a < b, else 0.
    Less,
}

/// Patterns with one value: noise of several octaves, each `gain`/256 as
/// strong as the one before.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pattern {
    Fbm,
    Spots,
    Scratch,
}

/// Noise functions; each yields several outputs read through `Graph::out`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tex {
    /// Outputs: value, lost variance, lost slope variance, gradient (3).
    Layers { pattern: Pattern, octaves: u8, gain: u16 },
    /// Outputs: near, gap, id, share of variance lost, gradient of near (3)
    /// and of gap (3).
    Cells,
    /// Random number per integer cell. Outputs: value, lost variance.
    PerCell,
    /// Fractional and whole part of x. Outputs: fraction, its lost variance,
    /// whole, slope of the fraction, slope of the whole.
    Saw,
}

impl Tex {
    /// First output of the gradient belonging to output `i`.
    fn gradient(self, i: u8) -> Option<u8> {
        match (self, i) {
            (Tex::Layers { .. }, 0) => Some(3),
            (Tex::Cells, 0) => Some(4),
            (Tex::Cells, 1) => Some(7),
            (Tex::Saw, 0) => Some(3),
            (Tex::Saw, 2) => Some(4),
            _ => None,
        }
    }

    /// Variance filtered out of output `i`: another output and a factor.
    fn lost(self, i: u8) -> Option<(u8, f32)> {
        match (self, i) {
            (Tex::Layers { .. } | Tex::PerCell | Tex::Saw, 0) => Some((1, 1.0)),
            (Tex::Cells, 0..=2) => Some((3, noise::CELLS_VARIANCE[i as usize])),
            _ => None,
        }
    }

    /// Variance filtered out of the slope of output `i` along one axis.
    fn lost_slope(self, i: u8) -> Option<(u8, f32)> {
        match (self, i) {
            (Tex::Layers { .. }, 0) => Some((2, 1.0)),
            (Tex::Cells, 0 | 1) => Some((3, noise::CELLS_SLOPE_VARIANCE[i as usize])),
            // A ramp of slope one between its jumps, of variance 1/12.
            (Tex::Saw, 0) => Some((1, 12.0)),
            _ => None,
        }
    }
}

/// What a derivative is taken with respect to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum Wrt {
    /// Object-space x, y or z.
    Axis(u8),
    /// Any other quantity in the graph.
    Node(N),
}

/// Handle to a node.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct N(u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum Node {
    K(u32),
    In(Input),
    Un(Un, N),
    Bin(Bin, N, N),
    /// c > 0 ? a : b
    Sel(N, N, N),
    /// x, y, z, width
    Tex(Tex, [N; 4]),
    Out(N, u8),
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    nodes: Vec<Node>,
    index: HashMap<Node, N>,
    derivs: HashMap<(N, Wrt), N>,
}

fn fold1(op: Un, a: f32) -> f32 {
    match op {
        Un::Neg => -a,
        Un::Abs => a.abs(),
        Un::Floor => a.floor(),
        Un::Sqrt => a.max(0.0).sqrt(),
        Un::Exp => a.exp(),
        Un::Ln => a.max(f32::MIN_POSITIVE).ln(),
        Un::Sin => a.sin(),
        Un::Cos => a.cos(),
        Un::Asin => a.clamp(-1.0, 1.0).asin(),
        Un::Acos => a.clamp(-1.0, 1.0).acos(),
    }
}

fn fold2(op: Bin, a: f32, b: f32) -> f32 {
    match op {
        Bin::Add => a + b,
        Bin::Sub => a - b,
        Bin::Mul => a * b,
        Bin::Div => a / b,
        Bin::Min => a.min(b),
        Bin::Max => a.max(b),
        Bin::Pow => a.max(0.0).powf(b),
        Bin::Atan2 => a.atan2(b),
        Bin::Less => (a < b) as u8 as f32,
    }
}

impl Graph {
    pub fn new() -> Graph {
        Graph::default()
    }

    fn add(&mut self, n: Node) -> N {
        if let Some(&i) = self.index.get(&n) {
            return i;
        }
        let i = N(self.nodes.len() as u32);
        self.nodes.push(n);
        self.index.insert(n, i);
        i
    }

    pub fn k(&mut self, v: f32) -> N {
        self.add(Node::K((v + 0.0).to_bits()))
    }

    pub fn input(&mut self, i: Input) -> N {
        self.add(Node::In(i))
    }

    /// The value of a node that folded to a constant.
    pub fn constant(&self, n: N) -> Option<f32> {
        match self.nodes[n.0 as usize] {
            Node::K(b) => Some(f32::from_bits(b)),
            _ => None,
        }
    }

    pub fn un(&mut self, op: Un, a: N) -> N {
        if let Some(v) = self.constant(a) {
            return self.k(fold1(op, v));
        }
        match (op, self.nodes[a.0 as usize]) {
            (Un::Neg, Node::Un(Un::Neg, b)) => b,
            (Un::Abs, Node::Un(Un::Abs, _)) => a,
            _ => self.add(Node::Un(op, a)),
        }
    }

    pub fn bin(&mut self, op: Bin, a: N, b: N) -> N {
        let (ka, kb) = (self.constant(a), self.constant(b));
        if let (Some(x), Some(y)) = (ka, kb) {
            return self.k(fold2(op, x, y));
        }
        match (op, ka, kb) {
            (Bin::Add, Some(0.0), _) => return b,
            (Bin::Add | Bin::Sub, _, Some(0.0)) => return a,
            (Bin::Sub, Some(0.0), _) => return self.un(Un::Neg, b),
            (Bin::Mul, Some(0.0), _) | (Bin::Mul | Bin::Div, _, Some(0.0)) if op == Bin::Mul => return self.k(0.0),
            (Bin::Mul, Some(1.0), _) => return b,
            (Bin::Mul | Bin::Div | Bin::Pow, _, Some(1.0)) => return a,
            (Bin::Div, Some(0.0), _) => return self.k(0.0),
            (Bin::Div, _, Some(y)) if y != 0.0 => {
                let r = self.k(1.0 / y);
                return self.bin(Bin::Mul, a, r);
            }
            (Bin::Pow, _, Some(2.0)) => return self.bin(Bin::Mul, a, a),
            (Bin::Sub | Bin::Less, ..) if a == b => return self.k(0.0),
            (Bin::Min | Bin::Max, ..) if a == b => return a,
            _ => {}
        }
        let commutes = matches!(op, Bin::Add | Bin::Mul | Bin::Min | Bin::Max);
        let (a, b) = if commutes && b < a { (b, a) } else { (a, b) };
        self.add(Node::Bin(op, a, b))
    }

    /// `c > 0 ? a : b`
    pub fn select(&mut self, c: N, a: N, b: N) -> N {
        match self.constant(c) {
            Some(v) => [b, a][(v > 0.0) as usize],
            None if a == b => a,
            None => self.add(Node::Sel(c, a, b)),
        }
    }

    /// Evaluate a noise at `p`, filtered to the sample footprint. The filter
    /// width follows from how fast `p` changes with object position.
    pub fn tex(&mut self, t: Tex, p: [N; 3]) -> N {
        let mut rate = self.k(0.0);
        for c in p {
            for axis in 0..3 {
                let d = self.deriv(c, axis);
                let d = self.un(Un::Abs, d);
                rate = self.bin(Bin::Max, rate, d);
            }
        }
        let foot = self.input(Input::Foot);
        let width = self.bin(Bin::Mul, rate, foot);
        self.add(Node::Tex(t, [p[0], p[1], p[2], width]))
    }

    /// Output `i` of a noise node.
    pub fn out(&mut self, t: N, i: u8) -> N {
        self.add(Node::Out(t, i))
    }

    // Shorthands used by the differentiation rules and by callers.
    pub fn sum(&mut self, a: N, b: N) -> N {
        self.bin(Bin::Add, a, b)
    }
    pub fn sub(&mut self, a: N, b: N) -> N {
        self.bin(Bin::Sub, a, b)
    }
    pub fn mul(&mut self, a: N, b: N) -> N {
        self.bin(Bin::Mul, a, b)
    }
    pub fn div(&mut self, a: N, b: N) -> N {
        self.bin(Bin::Div, a, b)
    }

    /// Partial derivative with respect to object-space x, y or z (`axis` 0-2).
    /// Normals and footprints count as constants.
    pub fn deriv(&mut self, n: N, axis: u8) -> N {
        self.derive(n, Wrt::Axis(axis))
    }

    fn derive(&mut self, n: N, x: Wrt) -> N {
        if x == Wrt::Node(n) {
            return self.k(1.0);
        }
        if let Some(&d) = self.derivs.get(&(n, x)) {
            return d;
        }
        let d = match (self.nodes[n.0 as usize], x) {
            (Node::In(Input::X), Wrt::Axis(0)) => self.k(1.0),
            (Node::In(Input::Y), Wrt::Axis(1)) => self.k(1.0),
            (Node::In(Input::Z), Wrt::Axis(2)) => self.k(1.0),
            (Node::In(Input::U), Wrt::Axis(a)) => self.input([Input::Ux, Input::Uy, Input::Uz][a as usize]),
            (Node::In(Input::V), Wrt::Axis(a)) => self.input([Input::Vx, Input::Vy, Input::Vz][a as usize]),
            (Node::K(_) | Node::In(_) | Node::Tex(..), _) => self.k(0.0),
            (Node::Un(op, a), _) => {
                let da = self.derive(a, x);
                if self.constant(da) == Some(0.0) {
                    da
                } else {
                    let slope = self.slope(op, a, n);
                    self.mul(slope, da)
                }
            }
            (Node::Bin(op, a, b), _) => self.derive_bin(op, a, b, n, x),
            (Node::Sel(c, a, b), _) => {
                let (da, db) = (self.derive(a, x), self.derive(b, x));
                self.select(c, da, db)
            }
            // Moving a pattern about leaves it as strong as it was, so what
            // its coordinates lost is no loss of its own. Whole numbers are
            // the exception: they grow with their coordinate.
            (Node::Out(t, i), Wrt::Node(_)) => match self.texture(t) {
                (Tex::Saw, [c, ..]) if i == 2 => self.derive(c, x),
                _ => self.k(0.0),
            },
            (Node::Out(t, i), Wrt::Axis(_)) => {
                let (kind, p) = self.texture(t);
                let mut sum = self.k(0.0);
                if let Some(first) = kind.gradient(i) {
                    for (k, c) in p.iter().enumerate() {
                        let dc = self.derive(*c, x);
                        if self.constant(dc) != Some(0.0) {
                            let g = self.out(t, first + k as u8);
                            let term = self.mul(g, dc);
                            sum = self.sum(sum, term);
                        }
                    }
                }
                sum
            }
        };
        self.derivs.insert((n, x), d);
        d
    }

    /// Kind and coordinates of a noise node.
    fn texture(&self, t: N) -> (Tex, [N; 3]) {
        match self.nodes[t.0 as usize] {
            Node::Tex(kind, [x, y, z, _]) => (kind, [x, y, z]),
            _ => unreachable!("not a texture"),
        }
    }

    /// Variance that footprint filters removed from `n`.
    pub fn lost(&mut self, n: N) -> N {
        self.lost_to_order(n, 2)
    }

    /// Sum over the noises `n` reads of what each lost, as `n` passes it on.
    fn lost_to_order(&mut self, n: N, order: u8) -> N {
        let mut sum = self.k(0.0);
        for (o, t, i) in self.noises(n) {
            let (kind, _) = self.texture(t);
            let Some((from, scale)) = kind.lost(i) else { continue };
            let s = self.derive(n, Wrt::Node(o));
            // Two noises that act on each other are both counted for it.
            let gain = if order == 1 { self.mul(s, s) } else { self.mean_square(s, 0.5) };
            let part = self.scaled(gain, t, from, scale);
            sum = self.sum(sum, part);
        }
        sum
    }

    /// Variance that footprint filters removed from the slope of `n` along
    /// each object axis.
    pub fn lost_slope(&mut self, n: N) -> [N; 3] {
        let mut sum = [self.k(0.0); 3];
        for (o, t, i) in self.noises(n) {
            let (kind, p) = self.texture(t);
            let Some((from, scale)) = kind.lost_slope(i) else { continue };
            let s = self.derive(n, Wrt::Node(o));
            let gain = self.mean_square(s, 1.0);
            let part = self.scaled(gain, t, from, scale);
            for (axis, sum) in sum.iter_mut().enumerate() {
                for c in p {
                    let rate = self.deriv(c, axis as u8);
                    let rate2 = self.mul(rate, rate);
                    let part = self.mul(part, rate2);
                    *sum = self.sum(*sum, part);
                }
            }
        }
        sum
    }

    /// Mean square of a sensitivity `s`, which may itself hang on patterns
    /// that were filtered out: a row of domes x^2 has no slope at its mean.
    fn mean_square(&mut self, s: N, share: f32) -> N {
        let square = self.mul(s, s);
        if self.constant(s).is_some() {
            return square;
        }
        let (spread, share) = (self.lost_to_order(s, 1), self.k(share));
        let spread = self.mul(spread, share);
        self.sum(square, spread)
    }

    /// Output `from` of noise `t` times `scale` and `gain`.
    fn scaled(&mut self, gain: N, t: N, from: u8, scale: f32) -> N {
        if self.constant(gain) == Some(0.0) {
            return gain;
        }
        let (v, k) = (self.out(t, from), self.k(scale));
        let v = self.mul(v, k);
        self.mul(gain, v)
    }

    /// Noise outputs `n` depends on: the output, its noise and its number.
    fn noises(&self, n: N) -> Vec<(N, N, u8)> {
        let mut seen = vec![false; n.0 as usize + 1];
        seen[n.0 as usize] = true;
        let mut found = vec![];
        for i in (0..seen.len()).rev() {
            if !seen[i] {
                continue;
            }
            for a in self.operands(i) {
                seen[a.0 as usize] = true;
            }
            if let Node::Out(t, k) = self.nodes[i] {
                found.push((N(i as u32), t, k));
            }
        }
        found
    }

    /// Nodes that node `i` reads. They always come before it.
    fn operands(&self, i: usize) -> Vec<N> {
        match self.nodes[i] {
            Node::K(_) | Node::In(_) => vec![],
            Node::Un(_, a) => vec![a],
            Node::Bin(_, a, b) => vec![a, b],
            Node::Sel(c, a, b) => vec![c, a, b],
            Node::Tex(_, p) => p.to_vec(),
            Node::Out(t, _) => vec![t],
        }
    }

    fn slope(&mut self, op: Un, a: N, value: N) -> N {
        match op {
            Un::Neg => self.k(-1.0),
            Un::Abs => {
                let (one, minus) = (self.k(1.0), self.k(-1.0));
                self.select(a, one, minus)
            }
            Un::Floor => self.k(0.0),
            Un::Sqrt => {
                let (half, tiny) = (self.k(0.5), self.k(1e-6));
                let v = self.bin(Bin::Max, value, tiny);
                self.div(half, v)
            }
            Un::Exp => value,
            Un::Ln => {
                let one = self.k(1.0);
                self.div(one, a)
            }
            Un::Sin => self.un(Un::Cos, a),
            Un::Cos => {
                let s = self.un(Un::Sin, a);
                self.un(Un::Neg, s)
            }
            Un::Asin | Un::Acos => {
                let (one, tiny) = (self.k(if op == Un::Asin { 1.0 } else { -1.0 }), self.k(1e-6));
                let k1 = self.k(1.0);
                let a2 = self.mul(a, a);
                let r = self.sub(k1, a2);
                let r = self.bin(Bin::Max, r, tiny);
                let r = self.un(Un::Sqrt, r);
                self.div(one, r)
            }
        }
    }

    fn derive_bin(&mut self, op: Bin, a: N, b: N, value: N, x: Wrt) -> N {
        let (da, db) = (self.derive(a, x), self.derive(b, x));
        match op {
            Bin::Add => self.sum(da, db),
            Bin::Sub => self.sub(da, db),
            Bin::Mul => {
                let (l, r) = (self.mul(da, b), self.mul(a, db));
                self.sum(l, r)
            }
            Bin::Div => {
                // (da - value * db) / b
                let t = self.mul(value, db);
                let t = self.sub(da, t);
                self.div(t, b)
            }
            Bin::Min | Bin::Max => {
                let less = self.bin(Bin::Less, a, b);
                if op == Bin::Min {
                    self.select(less, da, db)
                } else {
                    self.select(less, db, da)
                }
            }
            Bin::Pow => {
                // Exponent treated as locally constant.
                let one = self.k(1.0);
                let e = self.sub(b, one);
                let p = self.bin(Bin::Pow, a, e);
                let s = self.mul(b, p);
                self.mul(s, da)
            }
            Bin::Atan2 => {
                let (aa, bb) = (self.mul(a, a), self.mul(b, b));
                let den = self.sum(aa, bb);
                let (l, r) = (self.mul(b, da), self.mul(a, db));
                let num = self.sub(l, r);
                self.div(num, den)
            }
            Bin::Less => self.k(0.0),
        }
    }

    /// Lower to a program computing `outputs`, in order.
    pub fn compile(&self, outputs: &[N]) -> Program {
        let n = self.nodes.len();
        // Nodes are created after their operands, so one backward sweep finds
        // everything reachable and one forward sweep can emit it.
        let mut uses = vec![0u32; n];
        for o in outputs {
            uses[o.0 as usize] += 1;
        }
        for i in (0..n).rev() {
            if uses[i] > 0 {
                for a in self.operands(i) {
                    uses[a.0 as usize] += 1;
                }
            }
        }
        let live: Vec<usize> = (0..n).filter(|&i| uses[i] > 0).collect();

        // Fuse a multiply into the one add that consumes it.
        let mut fused = vec![false; n];
        let mut mad: HashMap<usize, (N, N, N)> = HashMap::new();
        for &i in &live {
            if let Node::Bin(Bin::Add, a, b) = self.nodes[i] {
                for (m, c) in [(a, b), (b, a)] {
                    if let Node::Bin(Bin::Mul, x, y) = self.nodes[m.0 as usize] {
                        if uses[m.0 as usize] == 1 {
                            fused[m.0 as usize] = true;
                            mad.insert(i, (x, y, c));
                            break;
                        }
                    }
                }
            }
        }

        // How many outputs of each noise are read; gradients come last, so
        // noises used for colour alone skip them.
        let mut width = vec![1u16; n];
        for &i in &live {
            if let Node::Out(t, k) = self.nodes[i] {
                let w = &mut width[t.0 as usize];
                *w = (*w).max(k as u16 + 1);
            }
        }

        let mut last = vec![0usize; n];
        for &i in &live {
            let ops = match mad.get(&i) {
                Some(&(x, y, c)) => vec![x, y, c],
                None if fused[i] => vec![],
                None => self.operands(i),
            };
            for a in ops {
                last[a.0 as usize] = i;
                // Reading an output keeps the whole noise result alive.
                if let Node::Out(t, _) = self.nodes[a.0 as usize] {
                    last[t.0 as usize] = last[t.0 as usize].max(i);
                }
            }
        }
        for o in outputs {
            last[o.0 as usize] = usize::MAX;
            if let Node::Out(t, _) = self.nodes[o.0 as usize] {
                last[t.0 as usize] = usize::MAX;
            }
        }

        let mut p = Program::default();
        let mut reg = vec![u16::MAX; n];
        // Free runs of registers, by length.
        let mut free: HashMap<u16, Vec<u16>> = HashMap::new();
        let mut count = 0u16;
        // Constants and inputs hold their registers for the whole program.
        for &i in &live {
            match self.nodes[i] {
                Node::K(b) => {
                    reg[i] = count;
                    p.consts.push((count, f32::from_bits(b)));
                    count += 1;
                }
                Node::In(x) => {
                    reg[i] = count;
                    p.inputs.push((x, count));
                    count += 1;
                }
                _ => {}
            }
        }
        let mut expiring: HashMap<usize, Vec<(u16, u16)>> = HashMap::new();
        for &i in &live {
            if fused[i] || matches!(self.nodes[i], Node::K(_) | Node::In(_)) {
                continue;
            }
            if let Node::Out(t, k) = self.nodes[i] {
                reg[i] = reg[t.0 as usize] + k as u16;
                continue;
            }
            let r = |a: N| reg[a.0 as usize];
            let (op, args) = if let Some(&(x, y, c)) = mad.get(&i) {
                (Op::Mad, [r(x), r(y), r(c), 0])
            } else {
                match self.nodes[i] {
                    Node::Un(u, a) => (Op::Un(u), [r(a), 0, 0, 0]),
                    Node::Bin(b, x, y) => (Op::Bin(b), [r(x), r(y), 0, 0]),
                    Node::Sel(c, a, b) => (Op::Sel, [r(c), r(a), r(b), 0]),
                    Node::Tex(t, q) => (Op::Tex(t, width[i] as u8), q.map(r)),
                    _ => unreachable!(),
                }
            };
            for (first, w) in expiring.remove(&i).unwrap_or_default() {
                free.entry(w).or_default().push(first);
            }
            // A noise writes its outputs while still reading its operands,
            // but group by group, so both may share registers.
            let w = width[i];
            let dst = free.entry(w).or_default().pop().unwrap_or_else(|| {
                count += w;
                count - w
            });
            reg[i] = dst;
            p.code.push(Inst { op, dst, args });
            if last[i] != usize::MAX {
                expiring.entry(last[i]).or_default().push((dst, w));
            }
        }
        p.regs = count as usize;
        p.outputs = outputs.iter().map(|o| reg[o.0 as usize]).collect();
        p
    }
}
