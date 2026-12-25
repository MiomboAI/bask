//! Ground to the horizon as one mesh: fine where it is close or rough, coarse
//! where nobody would see the difference.
//!
//! A square is cut in half along its longest edge again and again. Cutting an
//! edge always cuts the triangles on both of its sides, so the mesh never has
//! gaps, however unevenly it is refined.

use crate::Mesh;
use em_base::{par, V3};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// An edge the builder may cut in two.
pub struct Edge {
    /// Its middle, on the surface.
    pub mid: V3,
    pub len: f32,
    /// How far the surface is from the straight edge there, or must be
    /// expected to be from what was found on a larger scale.
    pub error: f32,
    /// Normal of a triangle beside it.
    pub n: V3,
}

/// Keys are pairs of small integers; a multiplication mixes them well enough.
#[derive(Default)]
struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_u32(b as u32));
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0 ^ v as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23);
    }
}

type Map<V> = HashMap<(u32, u32), V, BuildHasherDefault<Mix>>;

const NONE: u32 = u32::MAX;

/// A height found among samples this many times as far apart as those around
/// it are by now is looked up again.
const STALE: f32 = 1.9;

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// Triangles `[a, b, c]`; the edge `a b` is the one to cut next.
struct Builder {
    p: Vec<V3>,
    /// Distance between samples for which the height of each was looked up.
    spacing: Vec<f32>,
    tri: Vec<[u32; 3]>,
    /// Error to expect in each triangle: half of what its parent showed, as on
    /// a smooth surface. One edge can agree with a rough one by accident.
    felt: Vec<f32>,
    /// The one or two triangles along each edge.
    beside: Map<[u32; 2]>,
    /// Vertex in the middle of an edge, once it has been looked up.
    middle: Map<u32>,
}

impl Builder {
    fn attach(&mut self, t: u32) {
        let [a, b, c] = self.tri[t as usize];
        for e in [key(a, b), key(b, c), key(c, a)] {
            let s = self.beside.entry(e).or_insert([NONE; 2]);
            let k = (s[0] != NONE) as usize;
            s[k] = t;
        }
    }

    fn detach(&mut self, t: u32) {
        let [a, b, c] = self.tri[t as usize];
        for e in [key(a, b), key(b, c), key(c, a)] {
            if let Some(s) = self.beside.get_mut(&e) {
                *s = if s[0] == t { [s[1], NONE] } else { [s[0], NONE] };
            }
        }
    }

    fn len(&self, a: u32, b: u32) -> f32 {
        (self.p[a as usize] - self.p[b as usize]).len()
    }

    /// Look up the surface in the middle of every edge in `edges`.
    fn measure(&mut self, edges: &[(u32, u32)], height: &Height) {
        let fresh: Vec<_> = edges.iter().copied().filter(|e| !self.middle.contains_key(e)).collect();
        let mids: Vec<V3> = fresh.iter().map(|&(a, b)| (self.p[a as usize] + self.p[b as usize]) * 0.5).collect();
        let len: Vec<f32> = fresh.iter().map(|&(a, b)| self.len(a, b)).collect();
        for (k, y) in heights(&mids, &len, height).into_iter().enumerate() {
            // An edge can be listed twice.
            if !self.middle.contains_key(&fresh[k]) {
                self.middle.insert(fresh[k], self.p.len() as u32);
                self.p.push(V3 { y, ..mids[k] });
                self.spacing.push(len[k]);
            }
        }
    }

    /// Look up those corners of the triangles `tris` again that were found
    /// when the mesh was much coarser there: what was then too small to count
    /// would leave them as spikes and pits.
    fn sharpen(&mut self, tris: &[u32], height: &Height) {
        let mut stale: Vec<(u32, f32)> = vec![];
        for &t in tris {
            let c = self.tri[t as usize];
            let len = self.len(c[0], c[1]);
            stale.extend(c.iter().filter(|&&i| self.spacing[i as usize] > STALE * len).map(|&i| (i, len)));
        }
        // The finest triangle around a corner decides.
        stale.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        stale.dedup_by_key(|s| s.0);
        let (p, len): (Vec<V3>, Vec<f32>) = stale.iter().map(|&(i, len)| (self.p[i as usize], len)).unzip();
        for ((i, len), y) in stale.into_iter().zip(heights(&p, &len, height)) {
            self.p[i as usize].y = y;
            self.spacing[i as usize] = len;
        }
    }

    /// Cut triangle `t` at the marked ones of its edges.
    fn cut(&mut self, t: u32, marked: &Map<()>, out: &mut Vec<u32>) {
        self.detach(t);
        let mut todo = vec![(self.tri[t as usize], t, self.felt[t as usize])];
        while let Some(([a, b, c], slot, felt)) = todo.pop() {
            if !marked.contains_key(&key(a, b)) {
                let at = if slot == NONE {
                    self.tri.push([a, b, c]);
                    self.felt.push(felt);
                    self.tri.len() as u32 - 1
                } else {
                    self.felt[slot as usize] = felt;
                    self.tri[slot as usize] = [a, b, c];
                    slot
                };
                self.attach(at);
                out.push(at);
                continue;
            }
            let m = self.middle[&key(a, b)];
            todo.push(([c, a, m], slot, 0.5 * felt));
            todo.push(([b, c, m], NONE, 0.5 * felt));
        }
    }
}

impl Builder {
    /// Cut the longest edges of the triangles `tris` where `cut` says so;
    /// returns the triangles that came out of it.
    fn refine(&mut self, tris: &[u32], height: &Height, cut: &dyn Fn(&Edge) -> bool) -> Vec<u32> {
        let base = |b: &Builder, t: u32| key(b.tri[t as usize][0], b.tri[t as usize][1]);
        self.sharpen(tris, height);
        let edges: Vec<_> = tris.iter().map(|&t| base(self, t)).collect();
        self.measure(&edges, height);
        let mut marked = Map::default();
        let mut stack: Vec<(u32, u32)> = vec![];
        for (e, &t) in edges.into_iter().zip(tris) {
            let [p, q, r] = self.tri[t as usize].map(|i| self.p[i as usize]);
            let mid = self.p[self.middle[&e] as usize];
            let felt = &mut self.felt[t as usize];
            let error = (mid.y - 0.5 * (p.y + q.y)).abs().max(*felt);
            *felt = error;
            let edge = Edge { mid, len: (p - q).len(), error, n: (q - p).cross(r - p).norm() };
            // Cutting does not make a sheer drop any smoother.
            let sheer = (p.x - q.x).hypot(p.z - q.z) < 0.05 * edge.len;
            if !sheer && !marked.contains_key(&e) && cut(&edge) {
                marked.insert(e, ());
                stack.push(e);
            }
        }
        // A triangle can only be cut across its longest edge: cutting another
        // of its edges means cutting that one first.
        let mut touched = vec![];
        let mut k = 0;
        while k < stack.len() {
            for t in self.beside[&stack[k]] {
                if t != NONE {
                    touched.push(t);
                    let e = base(self, t);
                    if marked.insert(e, ()).is_none() {
                        stack.push(e);
                    }
                }
            }
            k += 1;
        }
        self.measure(&stack, height);
        touched.sort_unstable();
        touched.dedup();
        let mut fresh = vec![];
        touched.iter().for_each(|&t| self.cut(t, &marked, &mut fresh));
        fresh
    }
}

/// Heights at points (their `y` is a guess) sampled `spacing` apart.
pub type Height<'a> = dyn Fn(&[V3], &[f32]) -> Vec<f32> + Sync + 'a;

fn heights(p: &[V3], spacing: &[f32], height: &Height) -> Vec<f32> {
    const BATCH: usize = 512;
    let found = par::map(p.len().div_ceil(BATCH), |k| {
        let r = k * BATCH..((k + 1) * BATCH).min(p.len());
        height(&p[r.clone()], &spacing[r])
    });
    found.concat()
}

/// Tolerances worked through, each time this much finer than before.
const ROUNDS: i32 = 7;
const FINER: f32 = 1.5;

/// The surface over the square of half size `reach` around the origin.
/// `excess` tells how many times too coarse an edge is: everything above 1 is
/// cut, the worst first, so that a surface that would need more than `most`
/// triangles is equally coarse everywhere.
pub fn terrain(reach: f32, most: usize, height: &Height, excess: &dyn Fn(&Edge) -> f32) -> Mesh {
    // Powers of two keep all coordinates exact.
    let r = reach.log2().ceil().exp2();
    let corners = [(-r, -r), (-r, r), (r, r), (r, -r)].map(|(x, z)| V3::new(x, 0.0, z));
    let y = height(&corners, &[2.0 * r; 4]);
    let mut b = Builder {
        p: corners.iter().zip(y).map(|(c, y)| V3::new(c.x, y, c.z)).collect(),
        spacing: vec![2.0 * r; 4],
        tri: vec![[2, 0, 1], [0, 2, 3]],
        felt: vec![0.0; 2],
        beside: Map::default(),
        middle: Map::default(),
    };
    b.attach(0);
    b.attach(1);
    for round in (0..ROUNDS).rev() {
        let limit = FINER.powi(round);
        let mut fresh: Vec<u32> = (0..b.tri.len() as u32).collect();
        while !fresh.is_empty() {
            if b.tri.len() > most {
                return finish(b);
            }
            fresh = b.refine(&fresh, height, &|e| excess(e) > limit);
        }
    }
    finish(b)
}

fn finish(b: Builder) -> Mesh {
    let mut n = vec![V3::ZERO; b.p.len()];
    for t in &b.tri {
        let [p, q, r] = t.map(|i| b.p[i as usize]);
        // Steep and flat neighbours count by the angle they fill, which for
        // these near right-angled triangles is close to equal shares.
        let f = (q - p).cross(r - p).norm();
        t.iter().for_each(|&i| n[i as usize] += f);
    }
    // Points that were looked up but never used stay behind.
    let mut place = vec![NONE; b.p.len()];
    let mut m = Mesh::default();
    for t in b.tri {
        m.tri.push(t.map(|i| {
            let i = i as usize;
            if place[i] == NONE {
                place[i] = m.p.len() as u32;
                m.p.push(b.p[i]);
                m.n.push(n[i].norm());
                m.uv.push([b.p[i].x, b.p[i].z]);
            }
            place[i]
        }));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uneven_ground_has_no_gaps_and_follows_the_height() {
        let h = |p: V3| (p.x * 0.05).sin() * 8.0 + (p.z * 0.03).cos() * 5.0;
        let m = terrain(
            1000.0,
            200_000,
            &|p, _| p.iter().map(|&p| h(p)).collect(),
            // Fine near a point off centre, coarse far away.
            &|e| (e.len / (2.0 + 0.1 * (e.mid - V3::new(130.0, 0.0, -70.0)).len())).max(e.error / 2.0),
        );
        assert!(m.tri.len() > 1000 && m.tri.len() < 100_000, "{}", m.tri.len());
        // Every inner edge is shared by exactly two triangles.
        let mut edges: Map<u32> = Map::default();
        for t in &m.tri {
            for k in 0..3 {
                *edges.entry(key(t[k], t[(k + 1) % 3])).or_default() += 1;
            }
            let [a, b, c] = t.map(|i| m.p[i as usize]);
            assert!((b - a).cross(c - a).y > 0.0);
        }
        for ((a, b), n) in edges {
            let on_rim = |i: u32| m.p[i as usize].x.abs().max(m.p[i as usize].z.abs()) == 1024.0;
            assert!(n == 2 || (n == 1 && on_rim(a) && on_rim(b)));
        }
        let area: f32 = m.tri.iter().map(|t| t.map(|i| V3 { y: 0.0, ..m.p[i as usize] })).map(|[a, b, c]| (b - a).cross(c - a).y * 0.5).sum();
        assert!((area / 2048.0f32.powi(2) - 1.0).abs() < 1e-3);
        assert!(m.p.iter().all(|&p| (p.y - h(p)).abs() < 1e-3));
    }

    #[test]
    fn what_was_too_small_to_count_from_afar_counts_up_close() {
        // Relief about 40 wide that samples further apart do not show.
        let h = |p: &V3, s: f32| (9.0 + 3.0 * (p.x * 0.15).sin()) * (1.5 - s / 40.0).clamp(0.0, 1.0);
        let m = terrain(1000.0, 200_000, &|p, s| p.iter().zip(s).map(|(p, &s)| h(p, s)).collect(), &|e| {
            e.len / (4.0 + 0.2 * e.mid.x.hypot(e.mid.z))
        });
        let close: Vec<_> = m.p.iter().filter(|p| p.x.hypot(p.z) < 60.0).collect();
        assert!(close.len() > 100);
        for p in close {
            assert!((p.y - h(p, 0.0)).abs() < 1e-3, "{p:?} should be at {}", h(p, 0.0));
        }
    }
}
