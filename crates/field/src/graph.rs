//! The expression graph: construction, simplification, differentiation.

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
}
pub const INPUTS: usize = 21;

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

/// Noise functions; each yields several outputs read through `Graph::tex`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tex {
    /// Outputs: value, d/dx, d/dy, d/dz. `gain` is in 1/256ths.
    Fbm { octaves: u8, gain: u8 },
    /// Outputs: f1, f2, id, grad f1 (3), grad f2 (3).
    Cells,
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
    derivs: HashMap<(N, u8), N>,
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
        if let Some(&d) = self.derivs.get(&(n, axis)) {
            return d;
        }
        let d = match self.nodes[n.0 as usize] {
            Node::In(Input::X) if axis == 0 => self.k(1.0),
            Node::In(Input::Y) if axis == 1 => self.k(1.0),
            Node::In(Input::Z) if axis == 2 => self.k(1.0),
            Node::In(Input::U) => self.input([Input::Ux, Input::Uy, Input::Uz][axis as usize]),
            Node::In(Input::V) => self.input([Input::Vx, Input::Vy, Input::Vz][axis as usize]),
            Node::K(_) | Node::In(_) | Node::Tex(..) => self.k(0.0),
            Node::Un(op, a) => {
                let da = self.deriv(a, axis);
                if self.constant(da) == Some(0.0) {
                    da
                } else {
                    let slope = self.slope(op, a, n);
                    self.mul(slope, da)
                }
            }
            Node::Bin(op, a, b) => self.deriv_bin(op, a, b, n, axis),
            Node::Sel(c, a, b) => {
                let (da, db) = (self.deriv(a, axis), self.deriv(b, axis));
                self.select(c, da, db)
            }
            Node::Out(t, i) => {
                let Node::Tex(kind, p) = self.nodes[t.0 as usize] else { unreachable!("Out of a non-texture") };
                let grad = match (kind, i) {
                    (Tex::Fbm { .. }, 0) => Some(1),
                    (Tex::Cells, 0) => Some(3),
                    (Tex::Cells, 1) => Some(6),
                    _ => None,
                };
                let mut sum = self.k(0.0);
                if let Some(first) = grad {
                    for (k, c) in p[..3].iter().enumerate() {
                        let dc = self.deriv(*c, axis);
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
        self.derivs.insert((n, axis), d);
        d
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

    fn deriv_bin(&mut self, op: Bin, a: N, b: N, value: N, axis: u8) -> N {
        let (da, db) = (self.deriv(a, axis), self.deriv(b, axis));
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
        let operands = |i: usize| -> Vec<N> {
            match self.nodes[i] {
                Node::K(_) | Node::In(_) => vec![],
                Node::Un(_, a) => vec![a],
                Node::Bin(_, a, b) => vec![a, b],
                Node::Sel(c, a, b) => vec![c, a, b],
                Node::Tex(_, p) => p.to_vec(),
                Node::Out(t, _) => vec![t],
            }
        };
        for i in (0..n).rev() {
            if uses[i] > 0 {
                for a in operands(i) {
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

        let mut last = vec![0usize; n];
        for &i in &live {
            let ops = match mad.get(&i) {
                Some(&(x, y, c)) => vec![x, y, c],
                None if fused[i] => vec![],
                None => operands(i),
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
        let mut free: Vec<u16> = vec![];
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
            let (op, args, width) = if let Some(&(x, y, c)) = mad.get(&i) {
                (Op::Mad, [r(x), r(y), r(c), 0], 1)
            } else {
                match self.nodes[i] {
                    Node::Un(u, a) => (Op::Un(u), [r(a), 0, 0, 0], 1),
                    Node::Bin(b, x, y) => (Op::Bin(b), [r(x), r(y), 0, 0], 1),
                    Node::Sel(c, a, b) => (Op::Sel, [r(c), r(a), r(b), 0], 1),
                    Node::Tex(t @ Tex::Fbm { .. }, q) => (Op::Tex(t), q.map(r), 4),
                    Node::Tex(t @ Tex::Cells, q) => (Op::Tex(t), q.map(r), 9),
                    _ => unreachable!(),
                }
            };
            for (first, w) in expiring.remove(&i).unwrap_or_default() {
                free.extend(first..first + w);
            }
            let dst = if width == 1 {
                free.pop().unwrap_or_else(|| {
                    count += 1;
                    count - 1
                })
            } else {
                count += width;
                count - width
            };
            reg[i] = dst;
            p.code.push(Inst { op, dst, args });
            if last[i] != usize::MAX {
                expiring.entry(last[i]).or_default().push((dst, width));
            }
        }
        p.regs = count as usize;
        p.outputs = outputs.iter().map(|o| reg[o.0 as usize]).collect();
        p
    }
}
