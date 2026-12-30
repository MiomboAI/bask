//! Which sides of triangles belong together.

use crate::wide::{cross, dot, sub, unit, wide, W3};
use em_base::V3;
use std::f64::consts::TAU;

/// Faces around an edge that differ by less than this angle lie on one another.
const FLUSH: f64 = 1e-3;

/// A side of a triangle that has no neighbour.
pub const LONE: u32 = u32::MAX;

/// How triangles hang together. Side `k` of triangle `t` has the number
/// `3 t + k` and runs from its corner `k` to the next.
#[derive(Default)]
pub struct Sides {
    /// For each the one of its neighbour, which runs the other way, or `LONE`.
    pub mate: Vec<u32>,
    /// Ends of those that have none.
    pub lone: Vec<[u32; 2]>,
    /// Ends of edges at which more than two faces meet.
    pub crowded: Vec<[u32; 2]>,
}

impl Sides {
    /// `tri` are triangles between corners at the places `p`, none twice.
    pub fn of(tri: &[[u32; 3]], p: &[V3]) -> Sides {
        let next = |t: &[u32; 3], k: usize| (t[k], t[(k + 1) % 3]);
        let mut from = vec![0u32; p.len() + 1];
        for t in tri {
            for k in 0..3 {
                let (a, b) = next(t, k);
                from[a.min(b) as usize + 1] += 1;
            }
        }
        (0..p.len()).for_each(|i| from[i + 1] += from[i]);
        // At the lower of its ends every side leaves the other end, its number,
        // and whether it runs down from there.
        let mut all = vec![0u64; 3 * tri.len()];
        let mut to = from.clone();
        for (t, corners) in tri.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = next(corners, k);
                let at = &mut to[a.min(b) as usize];
                all[*at as usize] = (a.max(b) as u64) << 32 | ((3 * t + k) as u64) << 1 | (a > b) as u64;
                *at += 1;
            }
        }
        let mut sides = Sides { mate: vec![LONE; all.len()], ..Sides::default() };
        let number = |s: u64| (s as u32) >> 1;
        let third = |s: u64| p[tri[number(s) as usize / 3][(number(s) as usize + 2) % 3] as usize];
        for a in 0..p.len() {
            let own = &mut all[from[a] as usize..from[a + 1] as usize];
            own.sort_unstable();
            for edge in own.chunk_by(|x, y| x >> 32 == y >> 32) {
                let ends = [a as u32, (edge[0] >> 32) as u32];
                match *edge {
                    [x, y] if (x ^ y) & 1 == 1 => sides.join(number(x), number(y)),
                    [_] => sides.lone.push(ends),
                    _ => {
                        let faces = edge.iter().map(|&s| Face { side: number(s), down: s & 1 == 1, across: third(s) });
                        let pairs = wedges(ends.map(|i| p[i as usize]), faces.collect());
                        sides.lone.extend((2 * pairs.len()..edge.len()).map(|_| ends));
                        sides.crowded.push(ends);
                        pairs.into_iter().for_each(|(x, y)| sides.join(x, y));
                    }
                }
            }
        }
        sides
    }

    fn join(&mut self, x: u32, y: u32) {
        (self.mate[x as usize], self.mate[y as usize]) = (y, x);
    }

    /// Triangles that hang together.
    pub fn shells(&self) -> Vec<Shell> {
        let mut seen = vec![false; self.mate.len() / 3];
        let mut all = vec![];
        for first in 0..seen.len() {
            if std::mem::replace(&mut seen[first], true) {
                continue;
            }
            let mut s = Shell { tri: vec![first as u32], closed: true };
            let mut k = 0;
            while let Some(&t) = s.tri.get(k) {
                for side in 3 * t..3 * t + 3 {
                    match self.mate[side as usize] {
                        LONE => s.closed = false,
                        m if !std::mem::replace(&mut seen[m as usize / 3], true) => s.tri.push(m / 3),
                        _ => {}
                    }
                }
                k += 1;
            }
            all.push(s);
        }
        all
    }
}

/// Triangles that hang together, and whether they close.
pub struct Shell {
    pub tri: Vec<u32>,
    pub closed: bool,
}

/// One of several faces at an edge: which side of it that is, whether that runs
/// from the second end to the first, and the corner across.
pub struct Face {
    pub side: u32,
    pub down: bool,
    pub across: V3,
}

/// Which of the faces along an edge belong together. Going round the edge one
/// enters matter at a face whose side runs down and leaves it at one whose side
/// runs up: those two are of one solid.
pub fn wedges([a, b]: [V3; 2], faces: Vec<Face>) -> Vec<(u32, u32)> {
    let along = unit(sub(wide(b), wide(a)));
    let out = |f: &Face| -> W3 {
        let v = sub(wide(f.across), wide(a));
        let far = dot(v, along);
        std::array::from_fn(|k| v[k] - along[k] * far)
    };
    let zero = unit(out(&faces[0]));
    let quarter = cross(along, zero);
    let mut round: Vec<(f64, Face)> = faces.into_iter().map(|f| (dot(out(&f), quarter).atan2(dot(out(&f), zero)), f)).collect();
    round.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.side.cmp(&y.1.side)));
    // Begin after the widest gap: no two faces that lie on one another are the
    // last and the first then.
    let count = round.len();
    let gap = |k: usize| (round[(k + 1) % count].0 - round[k].0).rem_euclid(TAU);
    let widest = (0..count).max_by(|x, y| gap(*x).total_cmp(&gap(*y)).then(y.cmp(x))).expect("there are faces");
    let ends: Vec<bool> = (0..count).map(|k| gap((widest + 1 + k) % count) >= FLUSH).collect();
    round.rotate_left((widest + 1) % count);
    // Of faces that lie on one another those come first that leave matter.
    let mut heap = 0;
    let mut order: Vec<(usize, bool, u32)> = vec![];
    for ((_, f), ends) in round.iter().zip(ends) {
        order.push((heap, f.down, f.side));
        heap += ends as usize;
    }
    order.sort_by_key(|x| (x.0, x.1));
    let mut pairs = vec![];
    while let Some(k) = (0..order.len()).find(|&k| order[k].1 && !order[(k + 1) % order.len()].1) {
        let next = (k + 1) % order.len();
        pairs.push((order[k].2, order[next].2));
        order.remove(k.max(next));
        order.remove(k.min(next));
    }
    pairs
}
