//! Ground to the horizon as one mesh: fine where it is close or rough, coarse
//! where nobody would see the difference.
//!
//! A square is cut in half along its longest edge again and again. Cutting an
//! edge always cuts the triangles on both of its sides, so the mesh never has
//! gaps, however unevenly it is refined.

use crate::Mesh;
use em_base::{par, V3};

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

const NONE: u32 = u32::MAX;

/// A height found among samples this many times as far apart as those around
/// it are by now is looked up again.
const STALE: f32 = 1.9;
/// Triangles that one thread looks at together: to start one takes as long as
/// to look at hundreds.
const LOT: usize = 1 << 14;

/// Triangle `a b c`. Its sides go from each corner to the next, and `a b` is
/// the one to cut next.
#[derive(Copy, Clone)]
struct Tri {
    c: [u32; 3],
    /// The triangle beyond each side.
    by: [u32; 3],
    /// Vertex in the middle of each side, once it has been looked up.
    middle: [u32; 3],
    /// Sides that are about to be cut.
    marked: [bool; 3],
    /// Error to expect in it: half of what its parent showed, as on a smooth
    /// surface. One edge can agree with a rough one by accident.
    felt: f32,
}

impl Tri {
    fn new(c: [u32; 3], felt: f32) -> Tri {
        Tri { c, by: [NONE; 3], middle: [NONE; 3], marked: [false; 3], felt }
    }

    /// The side between two of its corners.
    fn side(&self, a: u32, b: u32) -> usize {
        (0..3).find(|&k| (self.c[k] == a && self.c[(k + 1) % 3] == b) || (self.c[k] == b && self.c[(k + 1) % 3] == a)).expect("two of its corners")
    }
}

struct Builder {
    p: Vec<V3>,
    /// Distance between samples for which the height of each was looked up.
    spacing: Vec<f32>,
    /// The triangles beside the two halves of the edge of which each is the
    /// middle, on the side that was cut first.
    halves: Vec<[u32; 2]>,
    tri: Vec<Tri>,
}

/// Side `k` of triangle `t`.
type Side = (u32, usize);

impl Builder {
    fn len(&self, a: u32, b: u32) -> f32 {
        (self.p[a as usize] - self.p[b as usize]).len()
    }

    /// Say something about a side to the triangles on both sides of it.
    fn tell(&mut self, (t, k): Side, mut what: impl FnMut(&mut Tri, usize)) {
        let own = &mut self.tri[t as usize];
        what(own, k);
        let ([a, b], n) = ([own.c[k], own.c[(k + 1) % 3]], own.by[k]);
        if n != NONE {
            let other = &mut self.tri[n as usize];
            what(other, other.side(a, b));
        }
    }

    /// Look up the surface in the middle of every one of these sides.
    fn measure(&mut self, sides: &[Side], height: &Height) {
        let fresh: Vec<(Side, V3, f32)> = in_lots(sides, |&(t, k), out| {
            let tri = &self.tri[t as usize];
            if tri.middle[k] == NONE {
                let (a, b) = (tri.c[k], tri.c[(k + 1) % 3]);
                out.push(((t, k), (self.p[a as usize] + self.p[b as usize]) * 0.5, self.len(a, b)));
            }
        });
        let (mids, len): (Vec<V3>, Vec<f32>) = fresh.iter().map(|f| (f.1, f.2)).unzip();
        for ((side, mid, len), y) in fresh.into_iter().zip(heights(&mids, &len, height)) {
            // It can be listed from both sides.
            if self.tri[side.0 as usize].middle[side.1] == NONE {
                let i = self.p.len() as u32;
                self.tell(side, |t, k| t.middle[k] = i);
                self.p.push(V3 { y, ..mid });
                self.spacing.push(len);
                self.halves.push([NONE; 2]);
            }
        }
    }

    /// Look up those corners of the triangles `tris` again that were found
    /// when the mesh was much coarser there: what was then too small to count
    /// would leave them as spikes and pits.
    fn sharpen(&mut self, tris: &[u32], height: &Height) {
        let mut stale: Vec<(u32, f32)> = in_lots(tris, |&t, out| {
            let c = self.tri[t as usize].c;
            let len = self.len(c[0], c[1]);
            out.extend(c.iter().filter(|&&i| self.spacing[i as usize] > STALE * len).map(|&i| (i, len)));
        });
        // The finest triangle around a corner decides.
        stale.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        stale.dedup_by_key(|s| s.0);
        let (p, len): (Vec<V3>, Vec<f32>) = stale.iter().map(|&(i, len)| (self.p[i as usize], len)).unzip();
        for ((i, len), y) in stale.into_iter().zip(heights(&p, &len, height)) {
            self.p[i as usize].y = y;
            self.spacing[i as usize] = len;
        }
    }

    fn add(&mut self, c: [u32; 3], felt: f32) -> u32 {
        self.tri.push(Tri::new(c, felt));
        self.tri.len() as u32 - 1
    }

    /// Side `k` of `t` is what side `was` of `old`, the triangle in whose place
    /// it is, used to be.
    fn inherit(&mut self, (t, k): Side, was: usize, (o, old): (u32, &Tri)) {
        let n = old.by[was];
        (self.tri[t as usize].by[k], self.tri[t as usize].middle[k]) = (n, old.middle[was]);
        if n != NONE {
            let other = &mut self.tri[n as usize];
            let side = other.by.iter().position(|&b| b == o).expect("they are neighbours");
            other.by[side] = t;
        }
    }

    /// Side `k` of `t` is one half of an edge with the middle `m`.
    fn halve(&mut self, (t, k): Side, m: u32) {
        let c = &self.tri[t as usize].c;
        let end = if c[k] == m { c[(k + 1) % 3] } else { c[k] };
        let beyond = &mut self.halves[m as usize];
        match beyond.iter().find(|n| **n != NONE && self.tri[**n as usize].c.contains(&end)) {
            Some(&n) => self.join((t, k), n),
            // The other side has not been cut yet.
            None => beyond[(beyond[0] != NONE) as usize] = t,
        }
    }

    /// `t` and `n` have side `k` of `t` in common.
    fn join(&mut self, (t, k): Side, n: u32) {
        let c = &self.tri[t as usize].c;
        let (a, b) = (c[k], c[(k + 1) % 3]);
        self.tri[t as usize].by[k] = n;
        let side = self.tri[n as usize].side(a, b);
        self.tri[n as usize].by[side] = t;
    }

    /// Cut triangle `t` at the marked ones of its sides; `out` gets what comes
    /// out of it.
    fn cut(&mut self, t: u32, out: &mut Vec<u32>) {
        let old = self.tri[t as usize];
        let ([a, b, c], [m, r, q], from) = (old.c, old.middle, (t, &old));
        debug_assert!(old.marked[0], "it is cut across its longest side first");
        // The half with `b`, and the triangle in it that is beside the other.
        let right = if old.marked[1] {
            let far = self.add([c, m, r], 0.25 * old.felt);
            let near = self.add([m, b, r], 0.25 * old.felt);
            self.halve((far, 2), r);
            self.halve((near, 0), m);
            self.halve((near, 1), r);
            self.join((far, 1), near);
            out.extend([far, near]);
            far
        } else {
            let one = self.add([b, c, m], 0.5 * old.felt);
            self.inherit((one, 0), 1, from);
            self.halve((one, 2), m);
            out.push(one);
            one
        };
        // The half with `a` takes its place.
        if old.marked[2] {
            let near = self.add([a, m, q], 0.25 * old.felt);
            self.tri[t as usize] = Tri::new([m, c, q], 0.25 * old.felt);
            self.halve((near, 0), m);
            self.halve((near, 2), q);
            self.halve((t, 1), q);
            self.join((t, 2), near);
            self.join((t, 0), right);
            out.push(near);
        } else {
            self.tri[t as usize] = Tri::new([c, a, m], 0.5 * old.felt);
            self.inherit((t, 0), 2, from);
            self.halve((t, 1), m);
            self.join((t, 2), right);
        }
        out.push(t);
    }
}

/// All that `f` finds in each of `these`, in order.
fn in_lots<S: Sync, T: Send>(these: &[S], f: impl Fn(&S, &mut Vec<T>) + Sync) -> Vec<T> {
    let lot = |l: usize| {
        let mut out = vec![];
        these[l * LOT..((l + 1) * LOT).min(these.len())].iter().for_each(|s| f(s, &mut out));
        out
    };
    par::map(these.len().div_ceil(LOT), lot).into_iter().flatten().collect()
}

impl Builder {
    /// Cut the longest edges of the triangles `tris` where `cut` says so;
    /// returns the triangles that came out of it.
    fn refine(&mut self, tris: &[u32], height: &Height, cut: &(dyn Fn(&Edge) -> bool + Sync)) -> Vec<u32> {
        self.sharpen(tris, height);
        self.measure(&tris.iter().map(|&t| (t, 0)).collect::<Vec<_>>(), height);
        let judged = in_lots(tris, |&t, out| {
            let tri = &self.tri[t as usize];
            let [p, q, r] = tri.c.map(|i| self.p[i as usize]);
            let mid = self.p[tri.middle[0] as usize];
            let error = (mid.y - 0.5 * (p.y + q.y)).abs().max(tri.felt);
            let edge = Edge { mid, len: (p - q).len(), error, n: (q - p).cross(r - p).norm() };
            // Cutting does not make a sheer drop any smoother.
            let sheer = (p.x - q.x).hypot(p.z - q.z) < 0.05 * edge.len;
            out.push((error, !sheer && cut(&edge)));
        });
        let mut stack: Vec<Side> = vec![];
        for (&t, (error, cut)) in tris.iter().zip(judged) {
            self.tri[t as usize].felt = error;
            if cut && !self.tri[t as usize].marked[0] {
                self.tell((t, 0), |t, k| t.marked[k] = true);
                stack.push((t, 0));
            }
        }
        // A triangle can only be cut across its longest edge: cutting another
        // of its edges means cutting that one first.
        let mut touched = vec![];
        let mut k = 0;
        while k < stack.len() {
            let (t, side) = stack[k];
            for t in [t, self.tri[t as usize].by[side]] {
                if t != NONE {
                    touched.push(t);
                    if !self.tri[t as usize].marked[0] {
                        self.tell((t, 0), |t, k| t.marked[k] = true);
                        stack.push((t, 0));
                    }
                }
            }
            k += 1;
        }
        self.measure(&stack, height);
        touched.sort_unstable();
        touched.dedup();
        let mut fresh = vec![];
        touched.iter().for_each(|&t| self.cut(t, &mut fresh));
        fresh
    }
}

/// Heights at points (their `y` is a guess) sampled `spacing` apart.
pub type Height<'a> = dyn Fn(&[V3], &[f32]) -> Vec<f32> + Sync + 'a;

fn heights(p: &[V3], spacing: &[f32], height: &Height) -> Vec<f32> {
    const BATCH: usize = 2048;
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
pub fn terrain(reach: f32, most: usize, height: &Height, excess: &(dyn Fn(&Edge) -> f32 + Sync)) -> Mesh {
    // Powers of two keep all coordinates exact.
    let r = reach.log2().ceil().exp2();
    let corners = [(-r, -r), (-r, r), (r, r), (r, -r)].map(|(x, z)| V3::new(x, 0.0, z));
    let y = height(&corners, &[2.0 * r; 4]);
    let mut b = Builder {
        p: corners.iter().zip(y).map(|(c, y)| V3::new(c.x, y, c.z)).collect(),
        spacing: vec![2.0 * r; 4],
        halves: vec![[NONE; 2]; 4],
        tri: vec![Tri::new([2, 0, 1], 0.0), Tri::new([0, 2, 3], 0.0)],
    };
    b.join((0, 0), 1);
    for round in (0..ROUNDS).rev() {
        let limit = em_base::power(FINER, round);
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
        let [p, q, r] = t.c.map(|i| b.p[i as usize]);
        // Steep and flat neighbours count by the angle they fill, which for
        // these near right-angled triangles is close to equal shares.
        let f = (q - p).cross(r - p).norm();
        t.c.iter().for_each(|&i| n[i as usize] += f);
    }
    // Points that were looked up but never used stay behind.
    let mut place = vec![NONE; b.p.len()];
    let mut m = Mesh::default();
    for t in b.tri {
        m.tri.push(t.c.map(|i| {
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
        let key = |a: u32, b: u32| (a.min(b), a.max(b));
        let mut edges: std::collections::HashMap<(u32, u32), u32> = Default::default();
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
