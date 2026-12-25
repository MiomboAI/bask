//! The surface where a lattice field takes a given value (surface nets): one
//! vertex per cell the surface passes through, one quad per lattice edge it
//! crosses.

use crate::grid::{slot, Grid, CELLS};
use em_base::{par, v3, V3};
use std::collections::HashMap;

const NONE: u32 = u32::MAX;

/// Points and quads of a surface; the field grows in the direction the quads
/// face.
#[derive(Default)]
pub struct Net {
    pub p: Vec<V3>,
    pub quad: Vec<[u32; 4]>,
}

impl Net {
    /// Every quad cut into four.
    pub fn halved(mut self) -> Net {
        let mut middle: HashMap<(u32, u32), u32> = HashMap::with_capacity(2 * self.quad.len());
        let mut quad = Vec::with_capacity(4 * self.quad.len());
        for q in &self.quad {
            let center = self.p.len() as u32;
            self.p.push(q.iter().fold(V3::ZERO, |s, &i| s + self.p[i as usize]) * 0.25);
            let side: [u32; 4] = std::array::from_fn(|k| {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                *middle.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    self.p.push((self.p[a as usize] + self.p[b as usize]) * 0.5);
                    self.p.len() as u32 - 1
                })
            });
            quad.extend((0..4).map(|k| [q[k], side[k], center, side[(k + 3) % 4]]));
        }
        Net { p: self.p, quad }
    }
}

/// The surface of `g` at `level`. Only cells of stored blocks are looked at.
pub fn surface(g: &Grid, level: f32) -> Net {
    const LOCAL: usize = CELLS * CELLS * CELLS;
    let local = |i: usize, j: usize, k: usize| (k * CELLS + j) * CELLS + i;
    // Vertices, block by block.
    let made = par::map(g.len(), |b| {
        let d = g.block(b);
        let corner = g.corner(g.place(b));
        let mut p = vec![];
        let mut cell = vec![NONE; LOCAL];
        for k in 0..CELLS {
            for j in 0..CELLS {
                for i in 0..CELLS {
                    if let Some(at) = crossing(d, slot(i, j, k), level) {
                        cell[local(i, j, k)] = p.len() as u32;
                        p.push(corner + (v3(i as f32, j as f32, k as f32) + at) * g.h);
                    }
                }
            }
        }
        (p, cell)
    });
    let mut first = vec![0u32; g.len() + 1];
    for (b, m) in made.iter().enumerate() {
        first[b + 1] = first[b] + m.0.len() as u32;
    }
    // Vertex of a cell given by its global position.
    let vertex = |c: [i32; 3]| -> u32 {
        if c.iter().any(|&v| v < 0) {
            return NONE;
        }
        let c = c.map(|v| v as usize);
        let Some(b) = g.stored(c.map(|v| v / CELLS)) else { return NONE };
        let l = made[b].1[local(c[0] % CELLS, c[1] % CELLS, c[2] % CELLS)];
        if l == NONE { NONE } else { first[b] + l }
    };
    let quads = par::map(g.len(), |b| {
        let (d, at) = (g.block(b), g.place(b));
        let mut out = vec![];
        for k in 0..CELLS {
            for j in 0..CELLS {
                for i in 0..CELLS {
                    if made[b].1[local(i, j, k)] == NONE {
                        continue;
                    }
                    let here = d[slot(i, j, k)] < level;
                    let c = [at[0] * CELLS + i, at[1] * CELLS + j, at[2] * CELLS + k].map(|v| v as i32);
                    // The three lattice edges that leave this cell's origin,
                    // each shared by four cells.
                    for a in 0..3 {
                        let mut e = [i, j, k];
                        e[a] += 1;
                        if (d[slot(e[0], e[1], e[2])] < level) == here {
                            continue;
                        }
                        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
                        let step = |du: i32, dv: i32| {
                            let mut c = c;
                            c[u] -= du;
                            c[v] -= dv;
                            vertex(c)
                        };
                        let q = [step(0, 0), step(1, 0), step(1, 1), step(0, 1)];
                        if !q.contains(&NONE) {
                            out.push(if here { q } else { [q[3], q[2], q[1], q[0]] });
                        }
                    }
                }
            }
        }
        out
    });
    Net { p: made.into_iter().flat_map(|m| m.0).collect(), quad: quads.concat() }
}

/// Mean of the points where the surface crosses the edges of the cell that
/// begins at node `s`, in cells from there.
fn crossing(d: &[f32], s: usize, level: f32) -> Option<V3> {
    let at = |c: usize| (c & 1, c >> 1 & 1, c >> 2 & 1);
    let val: [f32; 8] = std::array::from_fn(|c| {
        let (i, j, k) = at(c);
        d[s + slot(i, j, k)] - level
    });
    let inside = val.iter().filter(|v| **v < 0.0).count();
    if inside == 0 || inside == 8 {
        return None;
    }
    let (mut sum, mut n) = (V3::ZERO, 0.0);
    for a in 0..8usize {
        for bit in [1usize, 2, 4] {
            let b = a | bit;
            if a & bit == 0 && (val[a] < 0.0) != (val[b] < 0.0) {
                let t = val[a] / (val[a] - val[b]);
                let c = |c: usize| {
                    let (i, j, k) = at(c);
                    v3(i as f32, j as f32, k as f32)
                };
                sum += c(a).mix(c(b), t);
                n += 1.0;
            }
        }
    }
    Some(sum / n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdf::distance;
    use em_base::{Aabb, Xf};
    use em_geo::shapes;

    #[test]
    fn a_ball_comes_back_closed_and_facing_out() {
        let ball = shapes::sphere(1.0, 64);
        let g = distance(&[(&ball, Xf::ID)], Aabb::new(V3::splat(-1.6), V3::splat(1.6)), 0.08, 0.4);
        let s = surface(&g, 0.2);
        assert!(s.p.iter().all(|p| (p.len() - 1.2).abs() < 0.02));
        // Every edge of a closed surface is walked as often one way as back.
        let mut edges = HashMap::new();
        for q in &s.quad {
            (0..4).for_each(|k| *edges.entry((q[k], q[(k + 1) % 4])).or_insert(0) += 1);
            let [a, b, c, _] = q.map(|i| s.p[i as usize]);
            assert!((b - a).cross(c - a).dot(a) > 0.0);
        }
        assert!(edges.iter().all(|(&(a, b), n)| edges.get(&(b, a)) == Some(n)));
    }
}
