//! A pen that draws strokes of changing width.
//!
//! A stroke is a centre line with a width at every node. Its two edges are
//! curves of their own through the edge points, which is what gives drawn
//! letters their swelling and thinning.

use crate::union::Loop;
use std::f64::consts::SQRT_2;

pub type P = (f64, f64);

pub fn add(a: P, b: P, k: f64) -> P {
    (a.0 + b.0 * k, a.1 + b.1 * k)
}
pub fn unit(a: P) -> P {
    let l = a.0.hypot(a.1).max(1e-12);
    (a.0 / l, a.1 / l)
}
pub fn cross(a: P, b: P) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

#[derive(Copy, Clone, Debug)]
pub struct Node {
    pub p: P,
    pub width: f64,
    /// Direction of travel, where the stroke bends.
    pub dir: Option<P>,
    /// Direction of the cut at an end, if it is not square to the stroke.
    pub cut: Option<P>,
}

/// Points per curve, enough for letters as high as the picture.
const FINE: usize = 14;

/// Points of a curve from `a` to `b` that leaves and arrives in the given
/// directions, without `a`. The lengths of its handles follow Hobby (1986),
/// who fitted what a steady hand would draw.
pub fn curve(a: P, da: P, b: P, db: P, tension: f64, out: &mut Loop) {
    let chord = add(b, a, -1.0);
    let len = chord.0.hypot(chord.1);
    let along = unit(chord);
    let angle = |d: P| cross(along, d).atan2(along.0 * d.0 + along.1 * d.1);
    let (t, f) = (angle(da), -angle(db));
    let handle = |t: f64, f: f64| {
        let bend = SQRT_2 * (t.sin() - f.sin() / 16.0) * (f.sin() - t.sin() / 16.0) * (t.cos() - f.cos());
        let s5 = 5f64.sqrt();
        len * (2.0 + bend) / (3.0 * (1.0 + 0.5 * (s5 - 1.0) * t.cos() + 0.5 * (3.0 - s5) * f.cos())) / tension
    };
    let (c, d) = (add(a, da, handle(t, f)), add(b, db, -handle(f, t)));
    for i in 1..=FINE {
        let u = i as f64 / FINE as f64;
        let v = 1.0 - u;
        let k = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
        out.push((a.0 * k[0] + c.0 * k[1] + d.0 * k[2] + b.0 * k[3], a.1 * k[0] + c.1 * k[1] + d.1 * k[2] + b.1 * k[3]));
    }
}

/// How a face holds its pen.
#[derive(Copy, Clone, Debug)]
pub struct Hand {
    /// Below one curves are fuller than an ellipse.
    pub tension: f64,
    /// How far the inside of a round lags behind its outside: the slant of
    /// the stress left by a broad nib.
    pub slant: f64,
}

impl Hand {
    /// Outline of a stroke: one loop, or outside and inside of a ring.
    pub fn draw(&self, nodes: &[Node], ring: bool) -> Vec<Loop> {
        let (mut left, mut right) = (self.edge(nodes, ring, 1.0), self.edge(nodes, ring, -1.0));
        right.reverse();
        if ring {
            return vec![left, right];
        }
        left.extend(right);
        vec![left]
    }

    /// The middle of a stroke; that of a ring ends where it begins.
    pub fn way(&self, nodes: &[Node], ring: bool) -> Vec<P> {
        let mut way = self.edge(nodes, ring, 0.0);
        way.extend(ring.then(|| way[0]));
        way
    }

    /// Left (`side` 1) or right (-1) edge of a stroke, or its middle (0).
    fn edge(&self, nodes: &[Node], ring: bool, side: f64) -> Loop {
        let n = nodes.len();
        let dir = |i: usize| nodes[i].dir.unwrap_or_else(|| travel(nodes, i));
        let at = |i: usize| {
            let (o, d) = (nodes[i], dir(i));
            let across = o.cut.unwrap_or((-d.1, d.0));
            let p = add(o.p, across, side * 0.5 * o.width / cross(d, across));
            // The inside of a bend lags behind.
            let inner = ring || i > 0 && i + 1 < n && o.dir.is_some();
            let turn = cross(dir((i + n - 1) % n), dir((i + 1) % n)).signum();
            if inner && turn == side { add(p, d, self.slant * side) } else { p }
        };
        let mut out = vec![at(0)];
        for i in 1..if ring { n + 1 } else { n } {
            let (a, b) = (i - 1, i % n);
            match (nodes[a].dir, nodes[b].dir) {
                (Some(da), Some(db)) => curve(at(a), da, at(b), db, self.tension, &mut out),
                _ => out.push(at(b)),
            }
        }
        if ring {
            out.pop();
        }
        out
    }
}

/// Direction of the straight piece next to node `i`.
pub fn travel(nodes: &[Node], i: usize) -> P {
    let (a, b) = if i + 1 < nodes.len() { (i, i + 1) } else { (i - 1, i) };
    unit(add(nodes[b].p, nodes[a].p, -1.0))
}
