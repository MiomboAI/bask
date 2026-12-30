//! Signed distance to a set of meshes, sampled near their surfaces.
//!
//! Which side a point is on is counted along vertical lines: every upward
//! face above it enters matter, every downward face leaves it. Overlapping
//! bodies therefore merge into one, and an open sheet facing up is ground.

use crate::grid::{slot, Grid, BLOCK, CELLS, NODES};
use em_base::{par, Aabb, Fx8, Mx8, V3x8, Xf, V3};
use em_geo::Mesh;
use std::collections::HashMap;

type Tri = [V3; 3];

/// Distance to `parts` within `region`, on nodes `h` apart. Values are exact
/// up to `band` and cut off there.
pub fn distance(parts: &[(&Mesh, Xf)], region: Aabb, h: f32, band: f32) -> Grid {
    distance_by(parts, region, h, band, |_| band)
}

/// The same, exact up to `far`, but only for blocks that something comes
/// within `band` of. That depends on the place and is at most `far`, the value
/// given to everything else.
pub fn distance_by(parts: &[(&Mesh, Xf)], region: Aabb, h: f32, far: f32, band: impl Fn(V3) -> f32 + Sync) -> Grid {
    let tris = gather(parts, region, h, far);
    let mut g = Grid::new(region, h, far);
    let near = blocks(&tris, &g, band);
    let which: Vec<usize> = near.iter().map(|n| n.0).collect();
    g.store(&which);
    let lines = Lines::new(&tris, &g);
    let place: Vec<[usize; 3]> = (0..g.len()).map(|b| g.place(b)).collect();
    let nodes: Vec<Nodes> = place.iter().map(|&at| nodes(&g, at)).collect();
    g.fill(|b, d| {
        let mut away = [far; BLOCK];
        let faces: Vec<Face> = near[b].1.iter().map(|&t| Face::new(&tris[t as usize])).collect();
        closest(&faces, &(0..faces.len() as u32).collect::<Vec<_>>(), &nodes[b], [0; 3], NODES, far, &mut away);
        for k in 0..NODES {
            for i in 0..NODES {
                let line = lines.at(place[b][0] * CELLS + i, place[b][2] * CELLS + k);
                for j in 0..NODES {
                    let s = slot(i, j, k);
                    d[s] = if below(line, nodes[b][1][j]) { -away[s] } else { away[s] };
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

// What is nearest is found by halving: of the triangles near a cube only few
// can be the nearest somewhere in one of its eighths, and so on down to the
// nodes. The eight middles are done at once.

/// Where eighth `e` of a cube begins, in halves of its edge.
fn eighth(e: usize) -> [usize; 3] {
    [e & 1, e >> 1 & 1, e >> 2]
}

/// Which eighths lie in the second half of a cube along an axis.
fn second(axis: usize) -> Mx8 {
    Mx8::from_bits([0b1010_1010, 0b1100_1100, 0b1111_0000][axis])
}

/// For each of eight places the distance to the nearest of the triangles
/// `near`, and which of them may be the nearest, or `far` off at most, to
/// something within `r` of it. `apart` tells the squared distances to one.
fn sift(near: &[u32], apart: impl Fn(u32) -> Fx8, r: f32, far: f32) -> [(f32, Vec<u32>); 8] {
    let away: Vec<Fx8> = near.iter().map(|&t| apart(t).sqrt()).collect();
    let least = away.iter().fold(Fx8::splat(f32::INFINITY), |least, &d| least.min(d));
    // Once across from the nearest, and a little for rounding.
    let most = (least + 2.001 * r).min(Fx8::splat(far + 1.001 * r));
    let mut parts = least.to_array().map(|d| (d, vec![]));
    for (&t, &d) in near.iter().zip(&away) {
        d.le(most).each().for_each(|e| parts[e].1.push(t));
    }
    parts
}

/// For every block that some triangle comes near: its number and those that
/// matter there.
fn blocks(tris: &[Tri], g: &Grid, band: impl Fn(V3) -> f32 + Sync) -> Vec<(usize, Vec<u32>)> {
    let (side, n) = (g.h * CELLS as f32, g.blocks());
    let mut size = n.into_iter().fold(2, usize::max).next_power_of_two();
    let mut cubes = vec![([0; 3], (0..tris.len() as u32).collect::<Vec<u32>>())];
    while size > 1 {
        size /= 2;
        let edge = size as f32 * side;
        let r = 0.5 * 3f32.sqrt() * edge;
        let split = |c: usize| {
            let (first, near) = &cubes[c];
            let place = |e: usize| [0, 1, 2].map(|a| first[a] + eighth(e)[a] * size);
            let middles: [V3; 8] = std::array::from_fn(|e| g.corner(place(e)) + V3::splat(0.5 * edge));
            let axis = |a: usize| Fx8::from_array(middles.map(|m| m[a]));
            let places = V3x8::new(axis(0), axis(1), axis(2));
            let parts = sift(near, |t| Face::new(&tris[t as usize]).apart(places), r, g.far);
            let kept = parts.into_iter().enumerate().filter(|(e, (least, _))| {
                let band = if size > 1 { g.far } else { band(middles[*e]) };
                (0..3).all(|a| place(*e)[a] < n[a]) && *least <= band + r
            });
            kept.map(|(e, (_, near))| (place(e), near)).collect::<Vec<_>>()
        };
        cubes = par::map(cubes.len(), split).concat();
    }
    let mut found: Vec<_> = cubes.into_iter().map(|(at, near)| (g.number(at), near)).collect();
    found.sort_unstable_by_key(|c| c.0);
    found
}

/// Write into `away` how far a cube of nodes, `size` along each edge from
/// `first` on, is from the nearest of the triangles `near`, at most `far`, which
/// is what stands there already.
fn closest(faces: &[Face], near: &[u32], at: &Nodes, first: [usize; 3], size: usize, far: f32, away: &mut [f32; BLOCK]) {
    if near.is_empty() {
        return;
    }
    let half = size / 2;
    let place = |e: usize| [0, 1, 2].map(|a| first[a] + eighth(e)[a] * half);
    let middle = |a: usize| {
        let of = |from: usize| Fx8::splat(0.5 * (at[a][from] + at[a][from + half - 1]));
        second(a).select(of(first[a] + half), of(first[a]))
    };
    let places = V3x8::new(middle(0), middle(1), middle(2));
    if half > 1 {
        let r = 0.5 * 3f32.sqrt() * (at[0][half - 1] - at[0][0]);
        let parts = sift(near, |t| faces[t as usize].apart(places), r, far);
        return parts.iter().enumerate().for_each(|(e, part)| closest(faces, &part.1, at, place(e), half, far, away));
    }
    let least = near.iter().fold(Fx8::splat(f32::INFINITY), |least, &t| least.min(faces[t as usize].apart(places))).sqrt();
    for (e, d) in least.to_array().into_iter().enumerate() {
        let [i, j, k] = place(e);
        away[slot(i, j, k)] = d.min(far);
    }
}

/// A triangle with all that is asked about it again and again.
struct Face {
    edges: [Edge; 3],
    /// Across it, and one over the square of how long that is; none if the
    /// triangle is but a line.
    n: V3,
    flat: Option<f32>,
}

/// From corner `o` along `e`, one over the square of its length, and the way
/// into the triangle.
struct Edge {
    o: V3,
    e: V3,
    short: f32,
    inward: V3,
}

impl Face {
    #[inline(always)]
    fn new([a, b, c]: &Tri) -> Face {
        let (ba, cb, ac) = (*b - *a, *c - *b, *a - *c);
        let n = ba.cross(ac);
        let edge = |o: V3, e: V3| Edge { o, e, short: 1.0 / e.len2().max(1e-24), inward: e.cross(n) };
        Face { edges: [edge(*a, ba), edge(*b, cb), edge(*c, ac)], n, flat: (n.len2() > 0.0).then(|| 1.0 / n.len2().max(1e-30)) }
    }

    /// Squared distance from points to it.
    #[inline(always)]
    fn apart(&self, p: V3x8) -> Fx8 {
        let mut rim = Fx8::splat(f32::INFINITY);
        let mut over = Mx8::splat(self.flat.is_some());
        for Edge { o, e, short, inward } in &self.edges {
            let (d, e) = (p - V3x8::splat(*o), V3x8::splat(*e));
            let t = (d.dot(e) * *short).saturate();
            rim = rim.min((d - e * t).len2());
            over = over & d.dot(V3x8::splat(*inward)).ge(Fx8::zero());
        }
        let up = (p - V3x8::splat(self.edges[0].o)).dot(V3x8::splat(self.n));
        over.select(up * up * self.flat.unwrap_or(0.0), rim)
    }
}

/// Coordinates of a block's nodes along each axis.
type Nodes = [[f32; NODES]; 3];

fn nodes(g: &Grid, at: [usize; 3]) -> Nodes {
    std::array::from_fn(|a| std::array::from_fn(|i| g.line(a, at[a], i)))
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
    fn a_face_is_as_far_away_as_its_nearest_place() {
        const N: usize = 48;
        let mut rng = em_base::hash::Rng::new(5);
        let mut any = |by: f32| v3(rng.range(-by, by), rng.range(-by, by), rng.range(-by, by));
        let mut all: Vec<Tri> = (0..60).map(|_| [any(1.0), any(1.0), any(1.0)]).collect();
        // One is but a line, and one but a point.
        all.extend([[V3::ZERO, V3::X, V3::X * 0.25], [V3::Y; 3]]);
        for t in &all {
            let p: [V3; 8] = std::array::from_fn(|_| any(2.0));
            let away = Face::new(t).apart(V3x8::from_lanes(|l| p[l])).sqrt();
            // Places on it are at most so far from the next one that was tried.
            let step = [t[1] - t[0], t[2] - t[1], t[0] - t[2]].map(|e| e.len()).into_iter().fold(0.0, f32::max) / N as f32;
            for (l, p) in p.into_iter().enumerate() {
                let place = |i: usize, k: usize| t[0] + ((t[1] - t[0]) * i as f32 + (t[2] - t[0]) * k as f32) / N as f32;
                let least = (0..=N).flat_map(|i| (0..=N - i).map(move |k| (place(i, k) - p).len())).fold(f32::INFINITY, f32::min);
                let d = away.lane(l);
                assert!(d < least + 1e-5 && least < d.hypot(step) + 1e-5, "{t:?} from {p:?}: {d} for {least}");
            }
        }
    }

    #[test]
    fn halving_finds_the_same_as_trying_every_triangle() {
        let (ball, ground) = (shapes::sphere(1.0, 48), shapes::plane(20.0, 20.0));
        let parts = [(&ball, Xf::translate(v3(0.2, 0.6, 0.0))), (&ground, Xf::ID)];
        let (h, far) = (0.1, 0.9);
        let region = Aabb::new(v3(-2.0, -1.0, -2.0), v3(2.5, 3.0, 2.0));
        // Asked for less far on one side than on the other.
        let g = distance_by(&parts, region, h, far, |p| if p.x < 0.0 { 0.4 } else { far });
        let tris = gather(&parts, region, h, far);
        for b in (0..g.len()).step_by(7) {
            let at = nodes(&g, g.place(b));
            for s in (0..BLOCK).step_by(5) {
                let p = v3(at[0][s % NODES], at[1][s / NODES % NODES], at[2][s / NODES / NODES]);
                let least = tris.iter().map(|t| Face::new(t).apart(V3x8::splat(p)).lane(0).sqrt()).fold(far, f32::min);
                assert_eq!(g.block(b)[s].abs(), least, "{p:?}");
            }
        }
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
