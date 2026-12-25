//! A scalar field on a regular lattice that stores only the blocks that
//! matter: distances near surfaces, liquid levels, smoke.

use em_base::{par, v3, Aabb, V3};

/// Cells and nodes along a block edge. Neighbouring blocks repeat the nodes
/// they share, so a single block answers any lookup that falls into it.
pub const CELLS: usize = 7;
pub const NODES: usize = CELLS + 1;
pub const BLOCK: usize = NODES * NODES * NODES;

/// Entries of `index` for blocks that are not stored.
const ABOVE: u32 = u32::MAX;
const BELOW: u32 = u32::MAX - 1;

pub struct Grid {
    /// Position of node (0, 0, 0) and distance between nodes.
    pub lo: V3,
    pub h: f32,
    /// Blocks along each axis.
    n: [usize; 3],
    index: Vec<u32>,
    data: Vec<[f32; BLOCK]>,
    /// Lattice position of every stored block.
    place: Vec<[usize; 3]>,
    /// Value assumed where nothing is stored: `+far` above, `-far` below.
    pub far: f32,
}

/// Position of node `(i, j, k)` inside a block.
#[inline(always)]
pub fn slot(i: usize, j: usize, k: usize) -> usize {
    (k * NODES + j) * NODES + i
}

impl Grid {
    /// Empty lattice over `b` with every value `+far`.
    pub fn new(b: Aabb, h: f32, far: f32) -> Grid {
        let s = b.size() / (h * CELLS as f32);
        let n = [s.x, s.y, s.z].map(|l| (l.ceil() as usize).max(1));
        Grid { lo: b.lo, h, n, index: vec![ABOVE; n[0] * n[1] * n[2]], data: vec![], place: vec![], far }
    }

    /// An empty lattice of the same make, with nodes in the same places.
    pub fn like(o: &Grid) -> Grid {
        Grid { index: vec![ABOVE; o.index.len()], data: vec![], place: vec![], ..*o }
    }

    pub fn blocks(&self) -> [usize; 3] {
        self.n
    }
    pub fn len(&self) -> usize {
        self.data.len()
    }
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
    pub fn place(&self, b: usize) -> [usize; 3] {
        self.place[b]
    }
    pub fn block(&self, b: usize) -> &[f32; BLOCK] {
        &self.data[b]
    }
    pub fn number(&self, [i, j, k]: [usize; 3]) -> usize {
        (k * self.n[1] + j) * self.n[0] + i
    }
    /// Stored block at a lattice position.
    pub fn stored(&self, at: [usize; 3]) -> Option<usize> {
        let b = self.index[self.number(at)];
        (b < BELOW).then_some(b as usize)
    }

    /// Give storage to the blocks numbered in `which` (sorted, unique).
    pub fn store(&mut self, which: &[usize]) {
        for &w in which {
            self.index[w] = self.data.len() as u32;
            self.data.push([self.far; BLOCK]);
            self.place.push([w % self.n[0], w / self.n[0] % self.n[1], w / (self.n[0] * self.n[1])]);
        }
    }

    /// Say on which side an unstored block lies.
    pub fn sink(&mut self, at: [usize; 3], below: bool) {
        let w = self.number(at);
        assert!(self.index[w] >= BELOW, "only blocks without storage are uniform");
        self.index[w] = if below { BELOW } else { ABOVE };
    }

    /// Position of a block's first node.
    pub fn corner(&self, at: [usize; 3]) -> V3 {
        v3(self.line(0, at[0], 0), self.line(1, at[1], 0), self.line(2, at[2], 0))
    }
    /// Coordinate along axis `a` of local node `i` in the blocks numbered
    /// `block` along it. Blocks that share a node agree on it to the last bit.
    pub fn line(&self, a: usize, block: usize, i: usize) -> f32 {
        self.lo[a] + (block * CELLS + i) as f32 * self.h
    }

    /// Rewrite every stored block; `f` gets the block's number and values.
    pub fn fill(&mut self, f: impl Fn(usize, &mut [f32; BLOCK]) + Sync) {
        par::chunks_mut(&mut self.data, 1, |b, d| f(b, &mut d[0]));
    }

    /// Value at a lattice node.
    #[inline]
    pub fn node(&self, at: [i32; 3]) -> f32 {
        let (mut b, mut l) = ([0; 3], [0; 3]);
        for a in 0..3 {
            let g = at[a].clamp(0, (self.n[a] * CELLS) as i32) as usize;
            b[a] = (g / CELLS).min(self.n[a] - 1);
            l[a] = g - b[a] * CELLS;
        }
        match self.index[self.number(b)] {
            ABOVE => self.far,
            BELOW => -self.far,
            b => self.data[b as usize][slot(l[0], l[1], l[2])],
        }
    }

    /// Trilinear value and gradient. Outside the lattice counts as above.
    #[inline]
    pub fn sample(&self, p: V3) -> (f32, V3) {
        let q = (p - self.lo) / self.h;
        let (mut b, mut l, mut f) = ([0; 3], [0; 3], [0.0; 3]);
        for a in 0..3 {
            let g = q[a];
            if !(g >= 0.0 && g < (self.n[a] * CELLS) as f32) {
                return (self.far, V3::ZERO);
            }
            let c = g as usize;
            f[a] = g - c as f32;
            b[a] = c / CELLS;
            l[a] = c - b[a] * CELLS;
        }
        let d = match self.index[self.number(b)] {
            ABOVE => return (self.far, V3::ZERO),
            BELOW => return (-self.far, V3::ZERO),
            b => &self.data[b as usize],
        };
        let s = slot(l[0], l[1], l[2]);
        let c = |i: usize, j: usize, k: usize| d[s + slot(i, j, k)];
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let [x, y, z] = f;
        let (x00, x10) = (mix(c(0, 0, 0), c(1, 0, 0), x), mix(c(0, 1, 0), c(1, 1, 0), x));
        let (x01, x11) = (mix(c(0, 0, 1), c(1, 0, 1), x), mix(c(0, 1, 1), c(1, 1, 1), x));
        let (y0, y1) = (mix(x00, x10, y), mix(x01, x11, y));
        let gx = mix(
            mix(c(1, 0, 0) - c(0, 0, 0), c(1, 1, 0) - c(0, 1, 0), y),
            mix(c(1, 0, 1) - c(0, 0, 1), c(1, 1, 1) - c(0, 1, 1), y),
            z,
        );
        let gy = mix(x10 - x00, x11 - x01, z);
        (mix(y0, y1, z), v3(gx, gy, y1 - y0) / self.h)
    }

    /// The cubic B-spline through the lattice: value and gradient at `p`.
    /// Slightly smoothed, but without the creases trilinear lookups leave at
    /// every cell, which show in reflections and refractions.
    pub fn smooth(&self, p: V3) -> (f32, V3) {
        self.spline(p, |b| match self.index[b] {
            ABOVE => Err(self.far),
            BELOW => Err(-self.far),
            b => Ok(b),
        })
    }

    /// The same, but only where every node it depends on is stored.
    pub fn smooth_within(&self, p: V3) -> Option<(f32, V3)> {
        let mut whole = true;
        let v = self.spline(p, |b| {
            let b = self.index[b];
            whole &= b < BELOW;
            if b < BELOW { Ok(b) } else { Err(0.0) }
        });
        whole.then_some(v)
    }

    #[inline(always)]
    fn spline(&self, p: V3, mut look: impl FnMut(usize) -> Result<u32, f32>) -> (f32, V3) {
        let q = (p - self.lo) / self.h;
        let base = q.map(f32::floor);
        let f = q - base;
        let w = [spline(f.x), spline(f.y), spline(f.z)];
        // Along each axis the four nodes lie in one block or two.
        let (mut first, mut two) = ([0; 3], [false; 3]);
        let mut local = [[(0usize, 0usize); 4]; 3];
        for a in 0..3 {
            let top = self.n[a] * CELLS;
            let at = |i: usize| (base[a] as i32 + i as i32 - 1).clamp(0, top as i32) as usize;
            first[a] = (at(0) / CELLS).min(self.n[a] - 1);
            for i in 0..4 {
                let l = at(i) - first[a] * CELLS;
                local[a][i] = if l < NODES { (0, l) } else { (1, l - CELLS) };
                two[a] |= l >= NODES;
            }
        }
        let mut block = [Err(0.0); 8];
        for (c, b) in block.iter_mut().enumerate() {
            let on = [c & 1, c >> 1 & 1, c >> 2];
            if (0..3).all(|a| on[a] == 0 || two[a]) {
                *b = look(self.number([first[0] + on[0], first[1] + on[1], first[2] + on[2]]));
            }
        }
        let (mut v, mut g) = (0.0, V3::ZERO);
        for k in 0..4 {
            for j in 0..4 {
                let (mut row, mut slope) = (0.0, 0.0);
                let (y, z) = (local[1][j], local[2][k]);
                for i in 0..4 {
                    let x = local[0][i];
                    let d = match block[z.0 << 2 | y.0 << 1 | x.0] {
                        Ok(b) => self.data[b as usize][slot(x.1, y.1, z.1)],
                        Err(v) => v,
                    };
                    row += d * w[0][i].0;
                    slope += d * w[0][i].1;
                }
                let (y, z) = (w[1][j], w[2][k]);
                v += row * y.0 * z.0;
                g += v3(slope * y.0 * z.0, row * y.1 * z.0, row * y.0 * z.1);
            }
        }
        (v, g / self.h)
    }
}

/// Weights and their slopes of the four nodes around `f` in [0, 1).
pub fn spline(f: f32) -> [(f32, f32); 4] {
    let (e, f2) = (1.0 - f, f * f);
    let s = 1.0 / 6.0;
    [
        (e * e * e * s, -0.5 * e * e),
        ((3.0 * f2 * f - 6.0 * f2 + 4.0) * s, 1.5 * f2 - 2.0 * f),
        ((-3.0 * f2 * f + 3.0 * f2 + 3.0 * f + 1.0) * s, -1.5 * f2 + f + 0.5),
        (f2 * f * s, 0.5 * f2),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_agree_on_shared_nodes_and_lookups_are_linear() {
        let f = |p: V3| 0.3 * p.x - 0.7 * p.y + 0.2 * p.z + 0.1;
        let mut g = Grid::new(Aabb::new(V3::splat(-1.0), V3::ONE), 0.1, 9.0);
        let all: Vec<usize> = (0..g.blocks().iter().product()).collect();
        g.store(&all);
        let corners: Vec<V3> = (0..g.len()).map(|b| g.corner(g.place(b))).collect();
        g.fill(|b, d| {
            for (s, v) in d.iter_mut().enumerate() {
                let at = v3((s % NODES) as f32, (s / NODES % NODES) as f32, (s / NODES / NODES) as f32);
                *v = f(corners[b] + at * 0.1);
            }
        });
        for p in [v3(0.0, 0.0, 0.0), v3(-0.31, 0.4, 0.399), v3(0.62, -0.85, 0.7)] {
            for (v, d) in [g.sample(p), g.smooth(p)] {
                assert!((v - f(p)).abs() < 1e-5 && (d - v3(0.3, -0.7, 0.2)).len() < 1e-4);
            }
        }
        assert!((g.node([7, 14, 3]) - f(v3(-0.3, 0.4, -0.7))).abs() < 1e-5);
        assert_eq!(g.sample(v3(5.0, 0.0, 0.0)).0, 9.0);
    }
}
