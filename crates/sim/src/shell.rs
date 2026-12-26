//! The surface of a layer lying on the ground, as a field on a lattice.
//!
//! Every vertex of the ground carries a point of the surface, `depth` out
//! along its normal, and a plane through it. A node of the lattice takes its
//! height above the planes near it, the nearer the more. The depth at the
//! nearest point of the ground would do for a thin layer, but over a hollow
//! that point changes sides, and a deep layer would be torn there.

use crate::grid::{slot, Grid, BLOCK, CELLS, NODES};
use crate::ground::Ground;
use crate::liquid::Liquid;
use em_base::{par, v3, V3};

/// A point of the layer's surface.
pub struct Top {
    pub p: V3,
    /// Which way the surface faces there, and the ground as a whole.
    n: V3,
    broad: V3,
    /// Up to where it counts.
    r: f32,
}

/// Distance up to which a point counts, in cells, where they lie as dense as
/// on level ground.
const REACH: f32 = 2.0;
/// Share of its depth that evening out leaves a layer anywhere, however sharp
/// the ridge it lies on.
const LEFT: f32 = 0.35;
/// Vertices worked on at a time.
const CHUNK: usize = 4096;
/// Weight of what is known from the nearest vertex alone. It decides far from
/// the surface, where only the side matters.
const COARSE: f32 = 0.05;

/// The points over the vertices `shown`, for depths on all of them. Where the
/// surface is evened out the depths follow.
pub fn tops(g: &Ground, liquid: &Liquid, depth: &mut [f32], shown: &[u32]) -> Vec<Top> {
    let one = |&vertex: &u32| {
        let i = vertex as usize;
        let (p, n, h, (broad, curve)) = (g.p[i], g.n[i], depth[i], g.broad(vertex));
        let links = g.links(i).iter();
        let slope = links.fold(V3::ZERO, |s, l| s + (g.p[l.to as usize] - p) * (l.w * (depth[l.to as usize] - h)));
        // Over a ridge the points lie further apart than on the ground.
        let wider = (1.0 + curve * h).max(1.0);
        let slope = slope / (2.0 * g.area[i] * wider);
        let lean = (n - slope * (2.0 / slope.len().max(2.0))).norm();
        Top { p: p + n * h, n: lean, broad, r: REACH * g.dx * wider.sqrt().min(2.0) }
    };
    let mut tops: Vec<Top> = shown.iter().map(one).collect();
    even(g, liquid, depth, shown, &mut tops);
    tops
}

/// Whatever the ground does, a layer's surface has no detail finer than its
/// tension leaves it.
fn even(g: &Ground, liquid: &Liquid, depth: &mut [f32], shown: &[u32], tops: &mut [Top]) {
    let deepest = shown.iter().map(|&i| depth[i as usize]).fold(1e-3, f32::max);
    // Half the way to the mean of the neighbours adds a quarter of a cell
    // squared to the spread along each axis. The last sweep is not a whole one
    // but shared out among all, or the surface would jump as the layer grows.
    let most = liquid.level(deepest);
    let whole = ((most / g.dx).powi(2) * 4.0).min(80.0);
    let sweeps = whole.ceil();
    let half = 0.5 * whole / sweeps;
    let parts: Vec<f32> = shown.iter().map(|&i| half * (liquid.level(depth[i as usize]) / most).powi(2)).collect();
    let mut place = vec![u32::MAX; g.len()];
    shown.iter().enumerate().for_each(|(k, &i)| place[i as usize] = k as u32);
    let mut now: Vec<(V3, V3)> = tops.iter().map(|t| (t.p, t.n)).collect();
    for _ in 0..sweeps as usize {
        let one = |k: usize| {
            let (own, part) = (now[k], parts[k]);
            if part < 0.002 {
                return own;
            }
            let (mut p, mut n, mut all) = (V3::ZERO, V3::ZERO, 1e-6);
            for l in g.links(shown[k] as usize) {
                if let Some(near) = now.get(place[l.to as usize] as usize) {
                    p += (near.0 - own.0) * l.w;
                    n += (near.1 - own.1) * l.w;
                    all += l.w;
                }
            }
            (own.0 + p * (part / all), own.1 + n * (part / all))
        };
        let chunk = |c: usize| (c * CHUNK..((c + 1) * CHUNK).min(now.len())).map(one).collect::<Vec<_>>();
        now = par::map(now.len().div_ceil(CHUNK), chunk).concat();
    }
    // That wears heaps down a little. They get back what they lost, in the
    // measure in which they were worn.
    let (mut lost, mut worn) = (0.0, 1e-6);
    for (k, &i) in shown.iter().enumerate() {
        let (i, area) = (i as usize, g.area[i as usize]);
        let left = (now[k].0 - g.p[i]).dot(g.n[i]);
        let short = if depth[i] > 0.0 { (LEFT * depth[i] - left).max(0.0) } else { 0.0 };
        now[k].0 += g.n[i] * short;
        let left = left + short;
        lost += (depth[i] - left) * area;
        worn += parts[k] * area;
        depth[i] = left;
    }
    for (k, &i) in shown.iter().enumerate() {
        let back = lost / worn * parts[k];
        depth[i as usize] += back;
        tops[k].n = now[k].1.norm();
        tops[k].p = now[k].0 + g.n[i as usize] * back;
    }
}

/// For every stored block of `out`, the points that count somewhere in it.
pub fn sorted(out: &Grid, tops: &[Top]) -> Vec<Vec<u32>> {
    let mut reach = vec![vec![]; out.len()];
    let (side, n) = (out.h * CELLS as f32, out.blocks());
    for (t, top) in tops.iter().enumerate() {
        let span = |a: usize| {
            let at = |c: f32| ((c - out.lo[a]) / side).floor().clamp(0.0, n[a] as f32 - 1.0) as usize;
            at(top.p[a] - top.r)..=at(top.p[a] + top.r)
        };
        for k in span(2) {
            for j in span(1) {
                for i in span(0) {
                    if let Some(b) = out.stored([i, j, k]) {
                        reach[b].push(t as u32);
                    }
                }
            }
        }
    }
    reach
}

/// Heights above the surface at the nodes of the block at `corner`, from the
/// points that count there and the coarse heights `d` holds at first. `sides`
/// gives the direction in which the ground around a node faces: the far side
/// of a thin sheet has a surface of its own.
pub fn blend<'a>(d: &mut [f32; BLOCK], corner: V3, h: f32, tops: impl Iterator<Item = &'a Top>, sides: impl Fn(usize) -> V3) {
    let mut all = [COARSE; BLOCK];
    d.iter_mut().for_each(|d| *d *= COARSE);
    for t in tops {
        let at = (t.p - corner) / h;
        let r = t.r / h;
        let span = |c: f32| (c - r).ceil().max(0.0) as usize..((c + r).floor() + 1.0).clamp(0.0, NODES as f32) as usize;
        for k in span(at.z) {
            for j in span(at.y) {
                for i in span(at.x) {
                    let x = (v3(i as f32, j as f32, k as f32) - at) * h;
                    let near = 1.0 - x.len2() / (t.r * t.r);
                    if near > 0.0 {
                        let s = slot(i, j, k);
                        let facing = ((sides(s).dot(t.broad) + 0.2) / 0.6).clamp(0.0, 1.0);
                        let w = near * near * near * facing;
                        d[s] += w * x.dot(t.n);
                        all[s] += w;
                    }
                }
            }
        }
    }
    d.iter_mut().zip(&all).for_each(|(d, a)| *d /= a);
}
