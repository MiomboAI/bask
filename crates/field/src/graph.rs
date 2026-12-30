//! The expression graph: construction, simplification, differentiation.

use crate::edge::Edge;
use crate::noise;
use crate::program::{arc, at_point, soft, Inst, Op, Program};
use em_base::hash::Map;
use em_base::V3;
use std::collections::HashMap;
use std::rc::Rc;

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

/// Inputs that say where on an object a point is: its position, and the
/// surface coordinates with their slopes.
const AXES: [Input; 3] = [Input::X, Input::Y, Input::Z];
const NORMAL: [Input; 3] = [Input::Nx, Input::Ny, Input::Nz];
const SURFACE: [(Input, [Input; 3]); 2] =
    [(Input::U, [Input::Ux, Input::Uy, Input::Uz]), (Input::V, [Input::Vx, Input::Vy, Input::Vz])];

impl Input {
    /// What to read instead when axis `k` of the object is called `to[k]`.
    pub(crate) fn turned(self, to: [usize; 3]) -> Input {
        let vectors = [AXES, NORMAL, SURFACE[0].1, SURFACE[1].1];
        let axis = |v: &[Input; 3]| v.iter().position(|i| *i == self).map(|k| v[to[k]]);
        vectors.iter().find_map(axis).unwrap_or(self)
    }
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
    /// Smooth step: 0 up to 0, 1 from 1 on, 3x^2 - 2x^3 between; then its
    /// slope and the slope of that. One instruction each, because nearly
    /// every pattern goes through it.
    Ease,
    EaseSlope,
    EaseBend,
    /// The number itself, taken for a constant by whoever asks how fast things
    /// change. A pattern pushed about by another one follows it at every point,
    /// and working out how much that stretches it can cost more than both.
    Slow,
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
    Eroded,
    Waves,
}

/// Noise functions; each yields several outputs read through `Graph::out`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tex {
    /// Outputs: value, lost variance, lost slope variance, gradient (3).
    Layers { pattern: Pattern, octaves: u8, gain: u16 },
    /// Outputs: near, gap, id, share of variance lost, gradient of near (3)
    /// and of gap (3).
    Cells,
    /// A number drawn by lot for each value. Outputs: it, lost variance.
    Lot,
    /// Fractional and whole part of x. Outputs: fraction, its lost variance,
    /// whole, slope of the fraction, slope of the whole.
    Saw,
}

/// The most outputs that one of them has.
const OUTPUTS: usize = 10;

/// The output of `Tex::Saw` that is a whole number.
const WHOLE: u8 = 2;

impl Tex {
    /// First output of the gradient belonging to output `i`.
    fn gradient(self, i: u8) -> Option<u8> {
        match (self, i) {
            (Tex::Layers { .. }, 0) => Some(3),
            (Tex::Cells, 0) => Some(4),
            (Tex::Cells, 1) => Some(7),
            (Tex::Saw, 0) => Some(3),
            (Tex::Saw, WHOLE) => Some(4),
            _ => None,
        }
    }

    /// Variance filtered out of output `i`: another output and a factor.
    fn lost(self, i: u8) -> Option<(u8, f32)> {
        match (self, i) {
            (Tex::Layers { .. } | Tex::Lot | Tex::Saw, 0) => Some((1, 1.0)),
            (Tex::Cells, 0..=2) => Some((3, noise::CELLS_VARIANCE[i as usize])),
            _ => None,
        }
    }

    /// Whether output `i` only tells what was filtered out.
    fn is_loss(self, i: u8) -> bool {
        matches!((self, i), (Tex::Layers { .. }, 1 | 2) | (Tex::Cells, 3) | (Tex::Lot | Tex::Saw, 1))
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

/// What a derivative is for, and so what it does on reaching a pattern.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum For {
    /// The slope of a field: on to the coordinates, by the pattern's gradient.
    /// Whole numbers are steps, and steps are flat.
    Slope,
    /// How fast a coordinate moves, to filter what is drawn on it. The number
    /// of a cell moves as soon as cells are too small to tell apart.
    Rate,
    /// How much a value hangs on each pattern: stop there. Moving a pattern
    /// about leaves it as strong as it was, so what its coordinates lost is
    /// no loss of its own; only whole numbers grow with theirs. Stop also at
    /// bends of which it is known how much slope they pass on.
    Weight,
    /// The same, but stopping at every bend that knows its own loss.
    Spread,
}

/// A bent function of a blurred value, a fold or a threshold. Slopes at the
/// mean tell little of what it does to the values around: at the fold of |x|
/// there is no slope at all.
#[derive(Copy, Clone, Debug)]
struct Bend {
    of: N,
    /// Variance that is gone from the result.
    lost: N,
    /// Mean square of its slope over what `of` lost.
    slope2: Option<N>,
}

/// How much a value hangs on a pattern: its derivative `by` the output `on`.
struct Weight {
    on: N,
    by: N,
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
    /// The smaller of two, round where they are closer than the third.
    Soft(N, N, N),
    /// How far it is from the middle of an arc, by the heights over that and the cosine
    /// between them.
    Arc(N, N, N),
    /// x, y, z, width
    Tex(Tex, [N; 4]),
    Out(N, u8),
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    nodes: Vec<Node>,
    index: Map<Node, N>,
    /// Which nodes depend on a place, and which on a pattern.
    reads: Vec<[bool; 2]>,
    /// Between what each node stays, as far as that shows from what it is made of.
    ranges: Vec<[f32; 2]>,
    derivs: HashMap<(N, For), Rc<Map<N, N>>>,
    bends: HashMap<N, Bend>,
    /// Round edges, by the nodes that are their surfaces.
    pub(crate) round: HashMap<N, Edge>,
    /// Looked at point by point: there is no footprint to blur anything over.
    sharp: bool,
}

fn fold1(op: Un, a: f32) -> f32 {
    match op {
        Un::Neg => -a,
        Un::Abs => a.abs(),
        Un::Floor => a.floor(),
        Un::Sqrt => a.max(0.0).sqrt(),
        Un::Exp => a.exp(),
        Un::Slow => a,
        Un::Ln => a.max(f32::MIN_POSITIVE).ln(),
        Un::Sin => a.sin(),
        Un::Cos => a.cos(),
        Un::Asin => a.clamp(-1.0, 1.0).asin(),
        Un::Acos => a.clamp(-1.0, 1.0).acos(),
        Un::Ease => {
            let k = a.clamp(0.0, 1.0);
            k * k * (3.0 - 2.0 * k)
        }
        Un::EaseSlope => {
            let k = a.clamp(0.0, 1.0);
            6.0 * k * (1.0 - k)
        }
        Un::EaseBend => (6.0 - 12.0 * a) * (a > 0.0 && a < 1.0) as u8 as f32,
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

    /// For a body, whose surface is where it is however small it is seen:
    /// nothing is filtered, and nothing asks what a filter took away.
    pub fn sharp() -> Graph {
        Graph { sharp: true, ..Graph::default() }
    }

    fn add(&mut self, n: Node) -> N {
        if let Some(&i) = self.index.get(&n) {
            return i;
        }
        let i = N(self.nodes.len() as u32);
        self.nodes.push(n);
        self.index.insert(n, i);
        let mut reads = [
            matches!(n, Node::In(x) if AXES.contains(&x) || SURFACE.iter().any(|s| s.0 == x)),
            matches!(n, Node::Out(..)),
        ];
        for a in self.operands(i.0 as usize) {
            let of = self.reads[a.0 as usize];
            reads = [reads[0] | of[0], reads[1] | of[1]];
        }
        self.reads.push(reads);
        self.ranges.push(self.span(n));
        i
    }

    /// Between what a node stays whose operands are there already.
    fn span(&self, n: Node) -> [f32; 2] {
        const ALL: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];
        let span = match n {
            Node::K(v) => [f32::from_bits(v); 2],
            Node::Un(Un::Abs | Un::Sqrt | Un::Exp, _) => [0.0, f32::INFINITY],
            Node::Bin(Bin::Mul, a, b) if a == b => [0.0, f32::INFINITY],
            Node::Un(Un::Neg, a) => {
                let [least, most] = self.range(a);
                [-most, -least]
            }
            Node::Bin(op @ (Bin::Add | Bin::Min | Bin::Max), a, b) => {
                let (a, b) = (self.range(a), self.range(b));
                [fold2(op, a[0], b[0]), fold2(op, a[1], b[1])]
            }
            Node::Bin(Bin::Sub, a, b) => {
                let (a, b) = (self.range(a), self.range(b));
                [a[0] - b[1], a[1] - b[0]]
            }
            // It is as far from the middle as it is over either surface, or further.
            Node::Arc(a, b, _) => [self.range(a)[0].max(self.range(b)[0]), f32::INFINITY],
            _ => ALL,
        };
        [0, 1].map(|end| if span[end].is_nan() { ALL[end] } else { span[end] })
    }

    pub(crate) fn range(&self, n: N) -> [f32; 2] {
        self.ranges[n.0 as usize]
    }

    pub fn k(&mut self, v: f32) -> N {
        self.add(Node::K((v + 0.0).to_bits()))
    }

    pub fn input(&mut self, i: Input) -> N {
        // A body has no surface yet, and is where it is made.
        let i = match i {
            Input::Wx if self.sharp => Input::X,
            Input::Wy if self.sharp => Input::Y,
            Input::Wz if self.sharp => Input::Z,
            i => i,
        };
        if self.sharp && !AXES.contains(&i) {
            return self.k(at_point(i, V3::ZERO, 0.0));
        }
        self.add(Node::In(i))
    }

    /// Whether there is a pattern in it, which may be of any fineness.
    pub fn patterned(&self, n: N) -> bool {
        self.reads[n.0 as usize][1]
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
            (Un::Neg, Node::Bin(Bin::Sub, x, y)) => self.bin(Bin::Sub, y, x),
            (Un::Neg, Node::Bin(Bin::Mul, x, y)) if self.constant(x).or(self.constant(y)).is_some() => {
                let minus = self.k(-1.0);
                self.bin(Bin::Mul, minus, a)
            }
            (Un::Abs, Node::Un(Un::Abs, _)) => a,
            (Un::Abs, Node::Un(Un::Neg, b)) => self.un(Un::Abs, b),
            _ => self.add(Node::Un(op, a)),
        }
    }

    /// `n` as a constant and the rest of the sum or product it is part of.
    fn split(&self, op: Bin, n: N) -> Option<(f32, N)> {
        match self.nodes[n.0 as usize] {
            Node::Bin(o, x, y) if o == op => match (self.constant(x), self.constant(y)) {
                (Some(k), _) => Some((k, y)),
                (_, Some(k)) => Some((k, x)),
                _ => None,
            },
            Node::Un(Un::Neg, x) if op == Bin::Mul => Some((-1.0, x)),
            _ => None,
        }
    }

    /// `n` if it is `-x`: that `x`.
    fn negated(&self, n: N) -> Option<N> {
        match self.nodes[n.0 as usize] {
            Node::Un(Un::Neg, x) => Some(x),
            _ => None,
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
            (Bin::Mul, Some(-1.0), _) if self.split(op, b).is_none() => return self.un(Un::Neg, b),
            (Bin::Mul, _, Some(-1.0)) if self.split(op, a).is_none() => return self.un(Un::Neg, a),
            _ => {}
        }
        // Chains of constants and signs, which differentiation leaves behind.
        if matches!(op, Bin::Add | Bin::Mul) {
            for (k, x) in [(ka, b), (kb, a)] {
                if let (Some(k), Some((more, rest))) = (k, self.split(op, x)) {
                    let k = self.k(fold2(op, k, more));
                    return self.bin(op, k, rest);
                }
            }
        }
        match (op, self.negated(a), self.negated(b)) {
            (Bin::Add, _, Some(y)) => return self.bin(Bin::Sub, a, y),
            (Bin::Add, Some(x), _) => return self.bin(Bin::Sub, b, x),
            (Bin::Sub, _, Some(y)) => return self.bin(Bin::Add, a, y),
            (Bin::Mul | Bin::Div, Some(x), Some(y)) => return self.bin(op, x, y),
            _ => {}
        }
        let commutes = matches!(op, Bin::Add | Bin::Mul | Bin::Min | Bin::Max);
        let (a, b) = if commutes && b < a { (b, a) } else { (a, b) };
        self.add(Node::Bin(op, a, b))
    }

    /// `n` as the larger or the smaller of two, if that is what it is but for
    /// its sign, a factor and what is added to it.
    pub(crate) fn fold(&mut self, n: N) -> Option<(Bin, [N; 2])> {
        let other = |op: Bin| if op == Bin::Min { Bin::Max } else { Bin::Min };
        match self.nodes[n.0 as usize] {
            Node::Bin(op @ (Bin::Min | Bin::Max), a, b) => Some((op, [a, b])),
            Node::Un(Un::Abs, a) => Some((Bin::Max, [a, self.un(Un::Neg, a)])),
            Node::Un(Un::Neg, a) => {
                let (op, two) = self.fold(a)?;
                Some((other(op), two.map(|x| self.un(Un::Neg, x))))
            }
            Node::Bin(op @ (Bin::Add | Bin::Sub), a, b) => {
                if let Some((which, two)) = self.fold(a) {
                    return Some((which, two.map(|x| self.bin(op, x, b))));
                }
                let (which, two) = self.fold(b)?;
                Some((if op == Bin::Sub { other(which) } else { which }, two.map(|x| self.bin(op, a, x))))
            }
            Node::Bin(Bin::Mul, ..) => {
                let (k, rest) = self.split(Bin::Mul, n)?;
                let ((op, two), factor) = (self.fold(rest)?, self.k(k));
                Some((if k < 0.0 { other(op) } else { op }, two.map(|x| self.mul(factor, x))))
            }
            _ => None,
        }
    }

    /// `n` as one of two, the first where `c` is above nothing, if that is what it
    /// is but for what is done to either alike. A pattern has no place where it
    /// jumps that would be worth a face of its own.
    pub(crate) fn choice(&mut self, n: N) -> Option<(N, [N; 2])> {
        let (c, two) = match self.nodes[n.0 as usize] {
            Node::Sel(c, a, b) => (c, [a, b]),
            Node::Bin(Bin::Less, a, b) => (self.sub(b, a), [1.0, 0.0].map(|v| self.k(v))),
            Node::Un(Un::Neg, a) => {
                let (c, two) = self.choice(a)?;
                (c, two.map(|x| self.un(Un::Neg, x)))
            }
            Node::Bin(op @ (Bin::Add | Bin::Sub | Bin::Mul), a, b) => match self.choice(a) {
                Some((c, two)) => (c, two.map(|x| self.bin(op, x, b))),
                None => {
                    let (c, two) = self.choice(b)?;
                    (c, two.map(|x| self.bin(op, a, x)))
                }
            },
            _ => return None,
        };
        (!self.patterned(c)).then_some((c, two))
    }

    /// `n` without a factor, which does not change where it is below nothing.
    pub(crate) fn bare(&mut self, n: N) -> N {
        match self.split(Bin::Mul, n) {
            Some((k, rest)) if k > 0.0 => rest,
            Some((k, rest)) if k < 0.0 => self.un(Un::Neg, rest),
            _ => n,
        }
    }

    /// `c > 0 ? a : b`
    pub fn select(&mut self, c: N, a: N, b: N) -> N {
        match self.constant(c) {
            Some(v) => [b, a][(v > 0.0) as usize],
            None if a == b => a,
            None => self.add(Node::Sel(c, a, b)),
        }
    }

    /// The smaller of `a` and `b`. Where they come closer to each other than `k`
    /// it goes over from one to the other in a parabola that lies below both.
    pub fn soft(&mut self, a: N, b: N, k: N) -> N {
        match [a, b, k].map(|n| self.constant(n)) {
            [Some(a), Some(b), Some(k)] => self.k(soft(a.into(), b.into(), k.into()).lane(0)),
            _ => self.add(Node::Soft(a, b, k)),
        }
    }

    /// How far a place is from the middle of an arc between two surfaces, `a` and `b` being
    /// its heights over that by the ways these face, and `c` the cosine between the ways.
    pub(crate) fn arc(&mut self, a: N, b: N, c: N) -> N {
        match [a, b, c].map(|n| self.constant(n)) {
            [Some(a), Some(b), Some(c)] => self.k(arc(a.into(), b.into(), c.into()).lane(0)),
            _ => self.add(Node::Arc(a, b, c)),
        }
    }

    /// Evaluate a noise at `p`, filtered to the sample footprint. The filter
    /// width follows from how fast `p` changes with object position.
    pub fn tex(&mut self, t: Tex, p: [N; 3]) -> N {
        let mut rates = vec![];
        for c in p {
            let by = self.derivatives(c, For::Rate);
            rates.extend(AXES.iter().filter_map(|&x| self.toward(&by, x)));
            for (x, slopes) in SURFACE {
                if let Some(d) = self.toward(&by, x) {
                    let speed2 = self.length2(slopes);
                    let speed = self.un(Un::Sqrt, speed2);
                    rates.push(self.mul(d, speed));
                }
            }
        }
        let rate = self.largest(&rates);
        let foot = self.input(Input::Foot);
        let width = self.bin(Bin::Mul, rate, foot);
        self.add(Node::Tex(t, [p[0], p[1], p[2], width]))
    }

    /// Largest absolute value.
    fn largest(&mut self, of: &[N]) -> N {
        let all: Vec<N> = of.iter().map(|&x| self.un(Un::Abs, x)).collect();
        all.into_iter().reduce(|a, b| self.bin(Bin::Max, a, b)).unwrap_or_else(|| self.k(0.0))
    }

    /// Output `i` of a noise node.
    pub fn out(&mut self, t: N, i: u8) -> N {
        if self.sharp {
            let (kind, p) = self.texture(t);
            if kind.is_loss(i) {
                return self.k(0.0);
            }
            if kind == Tex::Saw {
                let whole = self.un(Un::Floor, p[0]);
                return match i {
                    WHOLE => whole,
                    0 => self.sub(p[0], whole),
                    // Between its jumps the fraction rises with `x`.
                    _ => self.k((i == 3) as u8 as f32),
                };
            }
        }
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
        let by = self.derivatives(n, For::Slope);
        let mut sum = self.toward(&by, AXES[axis as usize]).unwrap_or_else(|| self.k(0.0));
        for (x, slopes) in SURFACE {
            if let Some(d) = self.toward(&by, x) {
                let slope = self.input(slopes[axis as usize]);
                let part = self.mul(d, slope);
                sum = self.sum(sum, part);
            }
        }
        sum
    }

    /// The derivative with respect to input `x`, if there is one.
    fn toward(&self, by: &Map<N, N>, x: Input) -> Option<N> {
        self.index.get(&Node::In(x)).and_then(|i| by.get(i)).copied()
    }

    /// Derivatives of `n` with respect to everything it reads, in one sweep
    /// from the result back to its inputs: a field has one value and many
    /// inputs, so this shares nearly all of the work between them.
    fn derivatives(&mut self, n: N, what: For) -> Rc<Map<N, N>> {
        if let Some(d) = self.derivs.get(&(n, what)) {
            return d.clone();
        }
        let mut by: Vec<Option<N>> = vec![None; n.0 as usize + 1];
        by[n.0 as usize] = Some(self.k(1.0));
        // Nodes come after their operands.
        for i in (0..=n.0).rev().map(N) {
            let Some(d) = by[i.0 as usize] else { continue };
            if self.is_end(i, what) {
                continue;
            }
            for (a, part) in self.pull(i, d, what) {
                let [place, pattern] = self.reads[a.0 as usize];
                let hangs = if matches!(what, For::Weight | For::Spread) { pattern } else { place };
                if !hangs || self.constant(part) == Some(0.0) {
                    continue;
                }
                let sum = match by[a.0 as usize] {
                    Some(s) => self.sum(s, part),
                    None => part,
                };
                by[a.0 as usize] = Some(sum);
            }
        }
        let by = Rc::new((0..).map(N).zip(by).filter_map(|(i, d)| Some((i, d?))).collect::<Map<N, N>>());
        self.derivs.insert((n, what), by.clone());
        by
    }

    /// The part of derivative `d` that node `i` hands to each of its operands.
    fn pull(&mut self, i: N, d: N, what: For) -> Vec<(N, N)> {
        match self.nodes[i.0 as usize] {
            Node::K(_) | Node::In(_) | Node::Tex(..) => vec![],
            Node::Un(op, a) => {
                let slope = self.slope(op, a, i);
                vec![(a, self.mul(d, slope))]
            }
            Node::Bin(op, a, b) => self.pull_bin(op, a, b, i, d),
            Node::Sel(c, a, b) => {
                let zero = self.k(0.0);
                vec![(a, self.select(c, d, zero)), (b, self.select(c, zero, d))]
            }
            Node::Soft(a, b, k) => {
                // How far it has gone over from `b` to `a`.
                let [zero, half, one] = [0.0, 0.5, 1.0].map(|v| self.k(v));
                let (apart, twice) = (self.sub(b, a), self.sum(k, k));
                let share = self.div(apart, twice);
                let share = self.sum(share, half);
                let share = self.bin(Bin::Max, share, zero);
                let share = self.bin(Bin::Min, share, one);
                let rest = self.sub(one, share);
                let (first, second) = (self.mul(d, share), self.mul(d, rest));
                let lower = self.mul(first, rest);
                vec![(a, first), (b, second), (k, self.un(Un::Neg, lower))]
            }
            Node::Arc(a, b, c) => {
                let (upper, one) = (self.bin(Bin::Less, b, a), self.k(1.0));
                let sides = [upper, self.sub(one, upper)];
                let [p, q] = self.shares(i, [a, b, c], sides);
                let turn = self.mul(p, q);
                let turn = self.mul(turn, i);
                if what != For::Slope {
                    let lower = self.mul(d, turn);
                    return vec![(a, self.mul(d, p)), (b, self.mul(d, q)), (c, self.un(Un::Neg, lower))];
                }
                // Straight to the axes: where both slopes are the same it is that one, which
                // the shares alone would not tell to who has only their bounds.
                (0..3)
                    .map(|axis| {
                        let two = [self.deriv(a, axis), self.deriv(b, axis)];
                        let (slope, bend) = (self.across(i, [a, b, c], sides, two), self.deriv(c, axis));
                        let bend = self.mul(turn, bend);
                        let slope = self.sub(slope, bend);
                        (self.input(AXES[axis as usize]), self.mul(d, slope))
                    })
                    .collect()
            }
            Node::Out(t, k) => {
                let (kind, p) = self.texture(t);
                let whole = kind == Tex::Saw && k == WHOLE;
                match (what, kind.gradient(k)) {
                    (For::Weight | For::Spread, _) if whole => vec![(p[0], d)],
                    (For::Slope, _) if whole => vec![],
                    (For::Weight | For::Spread, _) | (_, None) => vec![],
                    // Reading a gradient makes the noise work it out, so only
                    // where there is a slope to follow.
                    (_, Some(first)) => (0..3)
                        .filter(|&c| self.reads[p[c].0 as usize][0])
                        .collect::<Vec<_>>()
                        .into_iter()
                        .map(|c| {
                            let g = self.out(t, first + c as u8);
                            (p[c], self.mul(d, g))
                        })
                        .collect(),
                }
            }
        }
    }

    fn pull_bin(&mut self, op: Bin, a: N, b: N, value: N, d: N) -> Vec<(N, N)> {
        match op {
            Bin::Add => vec![(a, d), (b, d)],
            Bin::Sub => vec![(a, d), (b, self.un(Un::Neg, d))],
            Bin::Mul => vec![(a, self.mul(d, b)), (b, self.mul(d, a))],
            Bin::Div => {
                let da = self.div(d, b);
                let db = self.mul(da, value);
                vec![(a, da), (b, self.un(Un::Neg, db))]
            }
            Bin::Min | Bin::Max => {
                let (less, zero) = (self.bin(Bin::Less, a, b), self.k(0.0));
                let (first, second) = (self.select(less, d, zero), self.select(less, zero, d));
                if op == Bin::Min { vec![(a, first), (b, second)] } else { vec![(a, second), (b, first)] }
            }
            Bin::Pow => {
                // Exponent treated as locally constant.
                let (one, tiny) = (self.k(1.0), self.k(1e-6));
                let e = self.sub(b, one);
                let base = self.bin(Bin::Max, a, tiny);
                let p = self.bin(Bin::Pow, base, e);
                let s = self.mul(b, p);
                vec![(a, self.mul(s, d))]
            }
            Bin::Atan2 => {
                let (aa, bb) = (self.mul(a, a), self.mul(b, b));
                let (den, tiny) = (self.sum(aa, bb), self.k(1e-12));
                let den = self.bin(Bin::Max, den, tiny);
                let d = self.div(d, den);
                let db = self.mul(d, a);
                vec![(a, self.mul(d, b)), (b, self.un(Un::Neg, db))]
            }
            Bin::Less => vec![],
        }
    }

    /// Kind and coordinates of a noise node.
    fn texture(&self, t: N) -> (Tex, [N; 3]) {
        match self.nodes[t.0 as usize] {
            Node::Tex(kind, [x, y, z, _]) => (kind, [x, y, z]),
            _ => unreachable!("not a texture"),
        }
    }

    /// Variance that footprint filters removed from `n`: the sum over the
    /// patterns it reads of what each lost, as `n` passes it on.
    pub fn lost(&mut self, n: N) -> N {
        let mut sum = self.k(0.0);
        for w in self.weights(n, For::Spread) {
            if let Some(lost) = self.lost_output(w.on) {
                let gain = self.mean_square(&w, For::Spread, 0.5);
                let part = self.mul(gain, lost);
                sum = self.sum(sum, part);
            }
        }
        sum
    }

    /// Variance that footprint filters removed from the slope of `n`, summed
    /// over the two directions along the surface.
    pub fn lost_slope(&mut self, n: N) -> N {
        let zero = self.k(0.0);
        let (mut axes, mut surface, mut bent) = ([zero; 3], [zero; 2], zero);
        for w in self.weights(n, For::Weight) {
            if let Some(&Bend { of, slope2: Some(slope2), .. }) = self.bends.get(&w.on) {
                let gain = self.mean_square(&w, For::Weight, 1.0);
                let inner = self.lost_slope(of);
                let part = self.mul(slope2, inner);
                let part = self.mul(gain, part);
                bent = self.sum(bent, part);
                continue;
            }
            let (t, i) = self.output(w.on);
            let (kind, p) = self.texture(t);
            let Some((from, scale)) = kind.lost_slope(i) else { continue };
            let gain = self.mean_square(&w, For::Weight, 1.0);
            let lost = self.scaled(t, from, scale);
            let part = self.mul(gain, lost);
            for c in p {
                let by = self.derivatives(c, For::Slope);
                let sums = axes.iter_mut().zip(AXES).chain(surface.iter_mut().zip(SURFACE.map(|s| s.0)));
                for (sum, x) in sums {
                    if let Some(rate) = self.toward(&by, x) {
                        let rate2 = self.mul(rate, rate);
                        let part = self.mul(part, rate2);
                        *sum = self.sum(*sum, part);
                    }
                }
            }
        }
        // Of a slope along an axis, the surface sees what is not along its
        // normal; surface coordinates only change along it.
        let mut sum = if axes == [axes[0]; 3] {
            let two = self.k(2.0);
            self.mul(axes[0], two)
        } else {
            axes.into_iter().zip([Input::Nx, Input::Ny, Input::Nz]).fold(zero, |sum, (part, n)| {
                let (n, one) = (self.input(n), self.k(1.0));
                let nn = self.mul(n, n);
                let seen = self.sub(one, nn);
                let part = self.mul(part, seen);
                self.sum(sum, part)
            })
        };
        for (part, (_, slopes)) in surface.into_iter().zip(SURFACE) {
            let speed2 = self.length2(slopes);
            let part = self.mul(part, speed2);
            sum = self.sum(sum, part);
        }
        self.sum(sum, bent)
    }

    /// State what is known of `n`, a fold or a threshold of the blurred value
    /// `of`: the variance gone from it, and the mean square of its slope over
    /// the values that were blurred, if that is known too.
    pub fn bend(&mut self, n: N, of: N, lost: N, slope2: Option<N>) {
        self.bends.insert(n, Bend { of, lost, slope2 });
    }

    /// Whether a sweep for `what` ends at node `n`.
    fn is_end(&self, n: N, what: For) -> bool {
        match what {
            For::Slope | For::Rate => false,
            For::Weight => self.bends.get(&n).is_some_and(|b| b.slope2.is_some()),
            For::Spread => self.bends.contains_key(&n),
        }
    }

    /// Squared length of a slope that is an input.
    fn length2(&mut self, slopes: [Input; 3]) -> N {
        let zero = self.k(0.0);
        slopes.into_iter().fold(zero, |sum, x| {
            let x = self.input(x);
            let xx = self.mul(x, x);
            self.sum(sum, xx)
        })
    }

    /// Mean square of a weight over what its pattern lost. The weight itself
    /// varies with the pattern where that is bent: a row of domes x^2 has no
    /// slope at its mean x = 0. Patterns acting on each other are left out.
    fn mean_square(&mut self, w: &Weight, what: For, share: f32) -> N {
        let square = self.mul(w.by, w.by);
        let bend = self.derivatives(w.by, what).get(&w.on).copied();
        let (Some(bend), Some(lost)) = (bend, self.lost_output(w.on)) else { return square };
        let share = self.k(share);
        let bend2 = self.mul(bend, bend);
        let spread = self.mul(lost, share);
        let spread = self.mul(bend2, spread);
        self.sum(square, spread)
    }

    /// Variance filtered out of `o`, the output of a pattern or a bend.
    fn lost_output(&mut self, o: N) -> Option<N> {
        if let Some(bend) = self.bends.get(&o) {
            return Some(bend.lost);
        }
        let (t, i) = self.output(o);
        let (from, scale) = self.texture(t).0.lost(i)?;
        Some(self.scaled(t, from, scale))
    }

    /// Output `from` of noise `t` times `scale`.
    fn scaled(&mut self, t: N, from: u8, scale: f32) -> N {
        let (v, k) = (self.out(t, from), self.k(scale));
        self.mul(v, k)
    }

    /// The noise a pattern output belongs to, and its number.
    fn output(&self, o: N) -> (N, u8) {
        match self.nodes[o.0 as usize] {
            Node::Out(t, i) => (t, i),
            _ => unreachable!("not a pattern"),
        }
    }

    /// How strongly `n` hangs on each pattern and bend it reads.
    fn weights(&mut self, n: N, what: For) -> Vec<Weight> {
        let by = self.derivatives(n, what);
        let patterns = by.iter().filter(|(o, _)| matches!(self.nodes[o.0 as usize], Node::Out(..)) || self.is_end(**o, what));
        let mut found: Vec<Weight> = patterns.map(|(&on, &by)| Weight { on, by }).collect();
        // The same order every time, so that a frame is reproducible.
        found.sort_by_key(|w| w.on);
        found
    }

    /// Nodes that node `i` reads. They always come before it.
    fn operands(&self, i: usize) -> Vec<N> {
        match self.nodes[i] {
            Node::K(_) | Node::In(_) => vec![],
            Node::Un(_, a) => vec![a],
            Node::Bin(_, a, b) => vec![a, b],
            Node::Sel(a, b, c) | Node::Soft(a, b, c) | Node::Arc(a, b, c) => vec![a, b, c],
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
            Un::Floor | Un::Slow => self.k(0.0),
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
            Un::Ease => self.un(Un::EaseSlope, a),
            Un::EaseSlope => self.un(Un::EaseBend, a),
            Un::EaseBend => self.k(0.0),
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

    /// May it hold more values than an instruction can name? Then it cannot be
    /// lowered.
    pub fn is_full(&self) -> bool {
        let values = |n: &Node| if let Node::Tex(..) = n { OUTPUTS } else { 1 };
        self.nodes.iter().map(values).sum::<usize>() > u16::MAX as usize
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
                    Node::Soft(a, b, k) => (Op::Soft, [r(a), r(b), r(k), 0]),
                    Node::Arc(a, b, c) => (Op::Arc, [r(a), r(b), r(c), 0]),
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
