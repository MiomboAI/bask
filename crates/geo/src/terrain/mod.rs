//! Ground to the horizon as one mesh: fine where it is close or rough, coarse
//! where nobody would see the difference.
//!
//! A square is cut in half along its longest edge again and again. Cutting an
//! edge always cuts the triangles on both of its sides, so the mesh never has
//! gaps, however unevenly it is refined.

use crate::Mesh;
mod refine;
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

pub(super) const NONE: u32 = u32::MAX;

/// A height found among samples this many times as far apart as those around
/// it are by now is looked up again.
pub(super) const STALE: f32 = 1.9;
/// Triangles that one thread looks at together: to start one takes as long as
/// to look at hundreds.
pub(super) const LOT: usize = 1 << 14;

/// Triangle `a b c`. Its sides go from each corner to the next, and `a b` is
/// the one to cut next.
#[derive(Copy, Clone)]
pub(super) struct Tri {
    pub(super) c: [u32; 3],
    /// The triangle beyond each side.
    pub(super) by: [u32; 3],
    /// Vertex in the middle of each side, once it has been looked up.
    pub(super) middle: [u32; 3],
    /// Sides that are about to be cut.
    pub(super) marked: [bool; 3],
    /// Error to expect in it: half of what its parent showed, as on a smooth
    /// surface. One edge can agree with a rough one by accident.
    pub(super) felt: f32,
    /// Cached `excess(&edge)` value (`< 0.0` when not yet evaluated), valid
    /// while none of the triangle's corners or midpoint has been sharpened.
    pub(super) excess: f32,
    /// `sharpen_gen` at which `excess` was computed.
    pub(super) gen: u32,
}

impl Tri {
    pub(super) fn new(c: [u32; 3], felt: f32) -> Tri {
        Tri { c, by: [NONE; 3], middle: [NONE; 3], marked: [false; 3], felt, excess: -1.0, gen: 0 }
    }

    /// The side between two of its corners.
    #[inline(always)]
    pub(super) fn side(&self, a: u32, b: u32) -> usize {
        if (self.c[0] == a && self.c[1] == b) || (self.c[0] == b && self.c[1] == a) {
            0
        } else if (self.c[1] == a && self.c[2] == b) || (self.c[1] == b && self.c[2] == a) {
            1
        } else {
            debug_assert!((self.c[2] == a && self.c[0] == b) || (self.c[2] == b && self.c[0] == a), "two of its corners");
            2
        }
    }
}

pub(super) struct Builder {
    pub(super) p: Vec<V3>,
    /// Distance between samples for which the height of each was looked up.
    pub(super) spacing: Vec<f32>,
    /// `sharpen_gen` when each vertex's height was last updated by `sharpen`.
    pub(super) vert_gen: Vec<u32>,
    pub(super) sharpen_gen: u32,
    /// The triangles beside the two halves of the edge of which each is the
    /// middle, on the side that was cut first.
    pub(super) halves: Vec<[u32; 2]>,
    pub(super) tri: Vec<Tri>,
}

/// Side `k` of triangle `t`.
pub(super) type Side = (u32, usize);

pub type Height<'a> = dyn Fn(&[V3], &[f32]) -> Vec<f32> + Sync + 'a;

pub(super) fn heights(p: &[V3], spacing: &[f32], height: &Height) -> Vec<f32> {
    const BATCH: usize = 2048;
    if p.len() <= BATCH {
        return height(p, spacing);
    }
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
    terrain_of(reach, most, Some(height), excess)
}

/// A flat horizontal surface at `y = 0` over the square of half size `reach`,
/// skipping height probes, vertex sharpening and face normal sums.
pub fn flat_terrain(reach: f32, most: usize, excess: &(dyn Fn(&Edge) -> f32 + Sync)) -> Mesh {
    terrain_of(reach, most, None, excess)
}

fn terrain_of(reach: f32, most: usize, height: Option<&Height>, excess: &(dyn Fn(&Edge) -> f32 + Sync)) -> Mesh {
    let flat = height.is_none();
    // Powers of two keep all coordinates exact.
    let r = reach.log2().ceil().exp2();
    let corners = [(-r, -r), (-r, r), (r, r), (r, -r)].map(|(x, z)| V3::new(x, 0.0, z));
    let p: Vec<V3> = match height {
        Some(h) => {
            let y = h(&corners, &[2.0 * r; 4]);
            corners.iter().zip(y).map(|(c, y)| V3::new(c.x, y, c.z)).collect()
        }
        None => corners.to_vec(),
    };
    let mut b = Builder {
        p,
        spacing: if flat { vec![] } else { vec![2.0 * r; 4] },
        vert_gen: if flat { vec![] } else { vec![0; 4] },
        sharpen_gen: 0,
        halves: vec![[NONE; 2]; 4],
        tri: vec![Tri::new([2, 0, 1], 0.0), Tri::new([0, 2, 3], 0.0)],
    };
    b.join((0, 0), 1);
    for round in (0..ROUNDS).rev() {
        let limit = em_base::power(FINER, round);
        let mut fresh: Vec<u32> = if flat && round < ROUNDS - 1 {
            // Flat meshes never sharpen, so only triangles whose cached excess
            // now exceeds the tighter limit need revisiting in this round.
            (0..b.tri.len() as u32)
                .filter(|&t| {
                    let tri = &b.tri[t as usize];
                    tri.excess > limit || tri.excess < 0.0
                })
                .collect()
        } else {
            (0..b.tri.len() as u32).collect()
        };
        while !fresh.is_empty() {
            if b.tri.len() > most {
                return finish(b, flat);
            }
            fresh = b.refine(&fresh, height, excess, limit);
        }
    }
    finish(b, flat)
}

fn finish(b: Builder, flat: bool) -> Mesh {
    let Builder { mut p, spacing, vert_gen, halves, tri, .. } = b;
    drop(spacing);
    drop(vert_gen);
    drop(halves);
    if flat {
        // Flat refinement only allocates midpoint vertices for edges that are
        // actually cut, so every vertex in `p` is referenced and needs no remap.
        // Allocate exact-sized `out_tri` rather than `tri.into_iter().collect()`,
        // which would retain `tri`'s 52-byte-per-triangle backing buffer.
        let mut out_tri = Vec::with_capacity(tri.len());
        out_tri.extend(tri.iter().map(|t| t.c));
        drop(tri);
        p.shrink_to_fit();
        let nv = p.len();
        let uv: Vec<[f32; 2]> = p.iter().map(|v| [v.x, v.z]).collect();
        let n = vec![V3::Y; nv];
        return Mesh { p, n, uv, tri: out_tri, ..Mesh::default() };
    }
    let mut place = vec![NONE; p.len()];
    let verts = tri.len() / 2 + 64;
    let mut m = Mesh {
        p: Vec::with_capacity(verts),
        n: Vec::with_capacity(verts),
        uv: Vec::with_capacity(verts),
        tri: Vec::with_capacity(tri.len()),
        ..Mesh::default()
    };
    let mut n = vec![V3::ZERO; p.len()];
    for t in &tri {
        let [a, b, c] = t.c.map(|i| p[i as usize]);
        // Steep and flat neighbours count by the angle they fill, which for
        // these near right-angled triangles is close to equal shares.
        let f = (b - a).cross(c - a).norm();
        t.c.iter().for_each(|&i| n[i as usize] += f);
    }
    for t in tri {
        m.tri.push(t.c.map(|i| {
            let i = i as usize;
            if place[i] == NONE {
                place[i] = m.p.len() as u32;
                m.p.push(p[i]);
                m.n.push(n[i].norm());
                m.uv.push([p[i].x, p[i].z]);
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

    #[test]
    fn cached_and_flat_terrain_match_exact() {
        let seen = std::sync::Mutex::new(std::collections::HashSet::new());
        let dup = std::sync::atomic::AtomicUsize::new(0);
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let m = terrain(
            250.0,
            25_000,
            &|p, s| {
                let mut g = seen.lock().unwrap();
                for (q, &sp) in p.iter().zip(s) {
                    if !g.insert((q.x.to_bits(), q.z.to_bits(), sp.to_bits())) {
                        dup.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                p.iter().map(|q| (q.x * 0.03).sin() * 6.0 + (q.z * 0.04).cos() * 4.0).collect()
            },
            &|e| {
                calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                (e.len / (3.0 + 0.08 * e.mid.x.hypot(e.mid.z))).max(e.error / 1.5)
            },
        );
        assert!(m.tri.len() > 1500 && dup.load(std::sync::atomic::Ordering::Relaxed) == 0);
        assert!(calls.load(std::sync::atomic::Ordering::Relaxed) < m.tri.len() * 2);

        let excess = |e: &Edge| e.len / (3.0 + 0.08 * e.mid.x.hypot(e.mid.z));
        let want = terrain(300.0, 25_000, &|p, _| vec![0.0; p.len()], &excess);
        let got = flat_terrain(300.0, 25_000, &excess);
        assert_eq!((got.p.len(), got.tri.len()), (want.p.len(), want.tri.len()));
        let mut used = vec![false; got.p.len()];
        for (gt, wt) in got.tri.iter().zip(&want.tri) {
            for k in 0..3 {
                let (gi, wi) = (gt[k] as usize, wt[k] as usize);
                used[gi] = true;
                assert_eq!((got.p[gi], got.n[gi], got.uv[gi]), (want.p[wi], want.n[wi], want.uv[wi]));
            }
        }
        assert!(used.into_iter().all(|u| u), "no unreferenced vertices");
    }
}
