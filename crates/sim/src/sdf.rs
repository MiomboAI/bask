//! Signed distance to a set of meshes, sampled near their surfaces.
//!
//! Which side a point is on is counted along vertical lines: every upward
//! face above it enters matter, every downward face leaves it. Overlapping
//! bodies therefore merge into one, and an open sheet facing up is ground.

use crate::grid::{slot, Grid, CELLS, NODES};
use em_base::{par, Aabb, Fx8, V3x8, Xf, V3};
use em_geo::Mesh;
use std::collections::HashMap;

type Tri = [V3; 3];

/// Distance to `parts` within `region`, on nodes `h` apart. Values are exact
/// up to `band` and cut off there.
pub fn distance(parts: &[(&Mesh, Xf)], region: Aabb, h: f32, band: f32) -> Grid {
    distance_by(parts, region, h, band, |_| band)
}

/// The same with a band that depends on the place and is at most `far`, the
/// value given to everything outside of it.
pub fn distance_by(parts: &[(&Mesh, Xf)], region: Aabb, h: f32, far: f32, band: impl Fn(V3) -> f32) -> Grid {
    let tris = gather(parts, region, h, far);
    let bands: Vec<f32> = tris.iter().map(|t| band((t[0] + t[1] + t[2]) / 3.0)).collect();
    let mut g = Grid::new(region, h, far);
    let near = nearby(&tris, &g, &bands);
    let which: Vec<usize> = near.iter().map(|n| n.0).collect();
    g.store(&which);
    let lines = Lines::new(&tris, &g);
    let place: Vec<[usize; 3]> = (0..g.len()).map(|b| g.place(b)).collect();
    let nodes: Vec<Nodes> = place.iter().map(|&at| nodes(&g, at)).collect();
    g.fill(|b, d| {
        let mut sq = [far * far; NODES * NODES * NODES];
        near[b].1.iter().for_each(|&t| closer(&mut sq, &tris[t as usize], &nodes[b], bands[t as usize]));
        for k in 0..NODES {
            for i in 0..NODES {
                let line = lines.at(place[b][0] * CELLS + i, place[b][2] * CELLS + k);
                for j in 0..NODES {
                    let s = slot(i, j, k);
                    let r = sq[s].sqrt();
                    d[s] = if below(line, nodes[b][1][j]) { -r } else { r };
                }
            }
        }
    });
    // Blocks no surface comes near are uniform; one test each decides.
    let [nx, ny, nz] = g.blocks();
    for k in 0..nz {
        for i in 0..nx {
            let line = lines.at(i * CELLS, k * CELLS);
            for j in 0..ny {
                if g.stored([i, j, k]).is_none() {
                    let y = g.corner([i, j, k]).y;
                    g.sink([i, j, k], below(line, y));
                }
            }
        }
    }
    g
}

/// World-space triangles that matter for `region`. Meshes much finer than
/// the lattice are thinned first; it could not hold their detail anyway.
fn gather(parts: &[(&Mesh, Xf)], region: Aabb, h: f32, band: f32) -> Vec<Tri> {
    let (lo, hi) = (region.lo - V3::splat(band), region.hi + V3::splat(band));
    let mut out = vec![];
    for (m, xf) in parts {
        let flip = xf.det() < 0.0;
        let size = m.tri.iter().step_by(m.tri.len() / 256 + 1).map(|t| {
            xf.vector(m.p[t[1] as usize] - m.p[t[0] as usize]).len()
        });
        let (n, sum) = size.fold((0, 0.0), |(n, s), l| (n + 1, s + l));
        let mut keep = |[a, b, c]: Tri| {
            let (tlo, thi) = (a.min(b).min(c), a.max(b).max(c));
            // Whatever lies above the region still counts for its inside.
            if tlo.x < hi.x && thi.x > lo.x && tlo.z < hi.z && thi.z > lo.z && thi.y > lo.y {
                out.push(if flip { [a, c, b] } else { [a, b, c] });
            }
        };
        let p: Vec<V3> = m.p.iter().map(|&p| xf.point(p)).collect();
        if sum < 0.6 * h * n as f32 {
            thin(&p, &m.tri, 0.8 * h).into_iter().for_each(&mut keep);
        } else {
            m.tri.iter().for_each(|t| keep(t.map(|i| p[i as usize])));
        }
    }
    out
}

/// Merge vertices that share a cube of side `cell`.
fn thin(p: &[V3], tri: &[[u32; 3]], cell: f32) -> Vec<Tri> {
    let mut group: HashMap<[i32; 3], u32> = HashMap::new();
    let mut mean: Vec<(V3, f32)> = vec![];
    let to: Vec<u32> = p
        .iter()
        .map(|&p| {
            let key = [p.x, p.y, p.z].map(|c| (c / cell).floor() as i32);
            let g = *group.entry(key).or_insert_with(|| {
                mean.push((V3::ZERO, 0.0));
                mean.len() as u32 - 1
            });
            mean[g as usize].0 += p;
            mean[g as usize].1 += 1.0;
            g
        })
        .collect();
    let at = |g: u32| mean[g as usize].0 / mean[g as usize].1;
    tri.iter()
        .map(|t| t.map(|i| to[i as usize]))
        .filter(|[a, b, c]| a != b && b != c && c != a)
        .map(|t| t.map(at))
        .collect()
}

/// For every block that some triangle comes near: its number and triangles.
fn nearby(tris: &[Tri], g: &Grid, bands: &[f32]) -> Vec<(usize, Vec<u32>)> {
    let side = g.h * CELLS as f32;
    let n = g.blocks();
    const CHUNK: usize = 2048;
    let found = par::map(tris.len().div_ceil(CHUNK), |c| {
        let mut out: Vec<(u32, u32)> = vec![];
        for (t, tri) in tris.iter().enumerate().skip(c * CHUNK).take(CHUNK) {
            let band = bands[t];
            let reach = band + side * 0.5 * 3f32.sqrt();
            let (lo, hi) = (tri[0].min(tri[1]).min(tri[2]), tri[0].max(tri[1]).max(tri[2]));
            let from = [0, 1, 2].map(|a| (((lo[a] - band - g.lo[a]) / side).floor().max(0.0)) as usize);
            let to = [0, 1, 2].map(|a| (((hi[a] + band - g.lo[a]) / side).floor() + 1.0).clamp(0.0, n[a] as f32) as usize);
            for k in from[2]..to[2] {
                for j in from[1]..to[1] {
                    for i in from[0]..to[0] {
                        let c = g.corner([i, j, k]) + V3::splat(side * 0.5);
                        if apart(tri, V3x8::splat(c)).lane(0) < reach * reach {
                            out.push((g.number([i, j, k]) as u32, t as u32));
                        }
                    }
                }
            }
        }
        out
    });
    let mut pairs = found.concat();
    pairs.sort_unstable();
    pairs.chunk_by(|a, b| a.0 == b.0).map(|c| (c[0].0 as usize, c.iter().map(|p| p.1).collect())).collect()
}

/// Squared distance from points to a triangle.
#[inline(always)]
fn apart([a, b, c]: &Tri, p: V3x8) -> Fx8 {
    let (ba, cb, ac) = (*b - *a, *c - *b, *a - *c);
    let n = ba.cross(ac);
    let edge = |o: V3, e: V3| {
        let d = p - V3x8::splat(o);
        let t = (d.dot(V3x8::splat(e)) * (1.0 / e.len2().max(1e-24))).saturate();
        (d - V3x8::splat(e) * t).len2()
    };
    let rim = edge(*a, ba).min(edge(*b, cb)).min(edge(*c, ac));
    let side = |o: V3, e: V3| (p - V3x8::splat(o)).dot(V3x8::splat(e.cross(n)));
    let zero = Fx8::zero();
    let over = side(*a, ba).ge(zero) & side(*b, cb).ge(zero) & side(*c, ac).ge(zero);
    let up = (p - V3x8::splat(*a)).dot(V3x8::splat(n));
    (over & Fx8::splat(n.len2()).gt(zero)).select(up * up * (1.0 / n.len2().max(1e-30)), rim)
}

/// Coordinates of a block's nodes along each axis.
type Nodes = [[f32; NODES]; 3];

fn nodes(g: &Grid, at: [usize; 3]) -> Nodes {
    std::array::from_fn(|a| std::array::from_fn(|i| g.line(a, at[a], i)))
}

/// Lower the squared distances of a block's nodes to those of one triangle.
fn closer(sq: &mut [f32], t: &Tri, at: &Nodes, band: f32) {
    let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
    let within = |a: usize| (0..NODES).filter(move |&i| at[a][i] >= lo[a] - band && at[a][i] <= hi[a] + band);
    let x = Fx8::from_array(at[0]);
    for k in within(2) {
        for j in within(1) {
            let p = V3x8::new(x, Fx8::splat(at[1][j]), Fx8::splat(at[2][k]));
            let row = &mut sq[slot(0, j, k)..][..NODES];
            apart(t, p).min(Fx8::load(row)).store(row);
        }
    }
}

/// Where the vertical line through every column of nodes crosses a surface:
/// heights in falling order, +1 for faces that look up, -1 for the others.
struct Lines {
    wide: usize,
    first: Vec<u32>,
    hits: Vec<(f32, i8)>,
}

/// Is `y` in matter, given the crossings of its line?
fn below(line: &[(f32, i8)], y: f32) -> bool {
    line.iter().take_while(|c| c.0 > y).map(|c| c.1 as i32).sum::<i32>() > 0
}

impl Lines {
    fn new(tris: &[Tri], g: &Grid) -> Lines {
        let n = g.blocks();
        let (wide, deep) = (n[0] * CELLS + 1, n[2] * CELLS + 1);
        const CHUNK: usize = 4096;
        let found = par::map(tris.len().div_ceil(CHUNK), |c| {
            let mut out: Vec<(u32, f32, i8)> = vec![];
            for t in tris.iter().skip(c * CHUNK).take(CHUNK) {
                crossings(t, g, wide, deep, &mut out);
            }
            out
        });
        let mut first = vec![0u32; wide * deep + 1];
        for c in found.iter().flatten() {
            first[c.0 as usize + 1] += 1;
        }
        for i in 1..first.len() {
            first[i] += first[i - 1];
        }
        let mut hits = vec![(0.0, 0i8); *first.last().unwrap() as usize];
        let mut next = first.clone();
        for &(c, y, s) in found.iter().flatten() {
            hits[next[c as usize] as usize] = (y, s);
            next[c as usize] += 1;
        }
        for c in 0..wide * deep {
            let line = &mut hits[first[c] as usize..first[c + 1] as usize];
            line.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        }
        Lines { wide, first, hits }
    }

    fn at(&self, i: usize, k: usize) -> &[(f32, i8)] {
        let c = k * self.wide + i;
        &self.hits[self.first[c] as usize..self.first[c + 1] as usize]
    }
}

/// Node columns that pass through a triangle seen from above. Edges shared by
/// two triangles are counted for exactly one of them.
fn crossings(t: &Tri, g: &Grid, wide: usize, deep: usize, out: &mut Vec<(u32, f32, i8)>) {
    // Twice the signed area of (a, b, p), computed the same way whichever
    // direction the edge is walked in, so that neighbours never disagree.
    let area = |a: V3, b: V3, px: f64, pz: f64| {
        let swap = (a.x, a.z, a.y) > (b.x, b.z, b.y);
        let (u, v) = if swap { (b, a) } else { (a, b) };
        let (ux, uz) = (u.x as f64, u.z as f64);
        let e = (v.x as f64 - ux) * (pz - uz) - (v.z as f64 - uz) * (px - ux);
        // On the edge itself the forward direction owns the point.
        let e = if e == 0.0 { f64::MIN_POSITIVE } else { e };
        if swap { -e } else { e }
    };
    let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
    let from = |a: usize| ((lo[a] - g.lo[a]) / g.h).floor().max(0.0) as usize;
    let to = |a: usize, n: usize| (((hi[a] - g.lo[a]) / g.h).ceil() + 1.0).clamp(0.0, n as f32) as usize;
    for k in from(2)..to(2, deep) {
        for i in from(0)..to(0, wide) {
            let (px, pz) = ((g.lo.x + i as f32 * g.h) as f64, (g.lo.z + k as f32 * g.h) as f64);
            let w = [area(t[1], t[2], px, pz), area(t[2], t[0], px, pz), area(t[0], t[1], px, pz)];
            let up = w.iter().all(|&e| e < 0.0);
            if up || w.iter().all(|&e| e > 0.0) {
                let sum = w[0] + w[1] + w[2];
                let y = (0..3).map(|c| w[c] / sum * t[c].y as f64).sum::<f64>() as f32;
                out.push(((k * wide + i) as u32, y, if up { 1 } else { -1 }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::v3;
    use em_geo::shapes;

    #[test]
    fn distance_to_overlapping_bodies_on_the_ground() {
        let ball = shapes::sphere(2.0, 96);
        let ground = shapes::plane(20.0, 20.0);
        let two = [Xf::translate(v3(0.0, 1.0, 0.0)), Xf::translate(v3(1.5, 1.0, 0.3))];
        let parts = [(&ball, two[0]), (&ball, two[1]), (&ground, Xf::ID)];
        let g = distance(&parts, Aabb::new(v3(-4.0, -2.0, -4.0), v3(6.0, 5.0, 4.0)), 0.15, 0.6);
        let truth = |p: V3| (p - two[0].o).len().min((p - two[1].o).len()) - 2.0;
        let mut n = 0;
        for i in 0..4000 {
            let r = |k: u32| em_base::hash::unit(em_base::hash::combine(i, k));
            let p = v3(-3.0 + 8.0 * r(1), -1.5 + 6.0 * r(2), -3.0 + 6.0 * r(3));
            let t = truth(p).min(p.y);
            let (v, _) = g.sample(p);
            // Inside a union the true distance is larger than the smallest.
            if t > 0.0 && t < 0.5 {
                assert!((v - t).abs() < 0.04, "{p:?}: {v} for {t}");
                n += 1;
            }
            assert!(t.abs() < 0.03 || (v < 0.0) == (t < 0.0), "wrong side at {p:?}: {v} for {t}");
        }
        assert!(n > 500);
    }

    #[test]
    fn fine_meshes_are_thinned_without_losing_their_inside() {
        let ball = shapes::sphere(1.0, 400);
        let g = distance(&[(&ball, Xf::ID)], Aabb::new(V3::splat(-1.5), V3::splat(1.5)), 0.08, 0.3);
        for d in [v3(0.6, 0.3, -0.2), v3(-0.1, 0.9, 0.2), v3(0.0, -1.0, 0.1)] {
            for r in [0.8, 0.95, 1.1, 1.2] {
                let (v, n) = g.sample(d.norm() * r);
                assert!((v - (r - 1.0)).abs() < 0.03, "{v} at {r}");
                assert!(n.norm().dot(d.norm()) > 0.97);
            }
        }
    }
}
