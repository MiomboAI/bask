//! Where a film ends, as something to look at.
//!
//! The film knows how deep each vertex of the ground is covered. The outline
//! of that is as ragged as the ground is grainy, while surface tension keeps a
//! real one smooth over a few millimetres. So what is drawn ends where the
//! share of covered ground, averaged over about such a distance, falls below
//! one half, and rises from there as steeply as liquid meets dry ground.

use crate::ground::Ground;
use em_base::par;

/// Distance over which the outline is averaged, in cells.
const EVEN: f32 = 1.5;
/// Slope of the surface where it meets the ground, relative to the one it
/// takes to creep on over that.
const RISE: f32 = 1.7;
/// Depth in cm from which on ground counts as covered. What is left where
/// liquid has only just been is less than the ground is rough.
const THIN: f32 = 0.02;
/// Vertices from the edge, to both sides, that matter.
const RINGS: usize = 4;

const NONE: u32 = u32::MAX;
/// Vertices worked on at a time.
const CHUNK: usize = 4096;

/// A vertex near the edge.
struct Near {
    vertex: u32,
    /// Depth on it, 0 where it is dry.
    depth: f32,
    /// How much of the ground around it is wet, and how much liquid there is.
    cover: f32,
    fill: f32,
}

/// The depths to draw for the depths on `wet` vertices: evened out and rounded
/// off towards the edge, and negative beyond it, no further down than
/// `deepest`. `grip` is that of the liquid.
pub fn rounded(g: &Ground, grip: f32, wet: &[(u32, f32)], deepest: f32) -> Vec<(u32, f32)> {
    let mut depth = vec![f32::NAN; g.len()];
    wet.iter().for_each(|&(i, d)| depth[i as usize] = d);
    let zone = zone(g, wet, &depth);
    zone.iter().for_each(|z| depth[z.vertex as usize] = f32::NAN);
    let inside = wet.iter().copied().filter(|w| !depth[w.0 as usize].is_nan());
    let near = zone.iter().map(|z| {
        // From -1 out on the dry ground to 1 well within the liquid.
        let v = 2.0 * z.cover - 1.0;
        let well = v.abs().powi(5);
        // About the distance from the edge, out of bounds further away.
        let rise = RISE * grip * g.sucks(z.vertex as usize);
        let up = rise * EVEN * g.dx * 1.25 * v / (1.0 - well).max(1e-4);
        if up <= 0.0 {
            return (z.vertex, up.max(deepest));
        }
        let even = z.fill / z.cover;
        let d = even + (z.depth - even) * well;
        (z.vertex, d * up / (d * d + up * up).sqrt())
    });
    inside.chain(near).collect()
}

/// The ground on both sides of the edge, and how wet it is around there.
fn zone(g: &Ground, wet: &[(u32, f32)], depth: &[f32]) -> Vec<Near> {
    let bare = |i: u32| !(depth[i as usize] >= THIN);
    // Cover grows with the depth, so that the edge moves evenly and not from
    // cell to cell.
    let own = |i: u32| {
        let depth = depth[i as usize].max(0.0);
        let cover = (depth / THIN).min(1.0);
        Near { vertex: i, depth, cover, fill: depth * cover }
    };
    let mut place = vec![NONE; g.len()];
    let mut zone: Vec<Near> = vec![];
    let edge = wet.iter().flat_map(|w| g.links(w.0 as usize).iter().map(|l| l.to).chain([w.0]));
    for i in edge.filter(|&i| bare(i)) {
        if place[i as usize] == NONE {
            place[i as usize] = zone.len() as u32;
            zone.push(own(i));
        }
    }
    let mut from = 0;
    for _ in 0..RINGS {
        let to = zone.len();
        for k in from..to {
            for l in g.links(zone[k].vertex as usize) {
                if place[l.to as usize] == NONE {
                    place[l.to as usize] = zone.len() as u32;
                    zone.push(own(l.to));
                }
            }
        }
        from = to;
    }
    // Each sweep of averages adds up to half a cell squared to the spread.
    const SWEEPS: usize = 6;
    let part = 2.0 * EVEN * EVEN / SWEEPS as f32;
    for _ in 0..SWEEPS {
        let next: Vec<(f32, f32)> = par::map(zone.len().div_ceil(CHUNK), |c| {
            let mean = |z: &Near| {
                let (mut cover, mut fill, mut all) = (0.0, 0.0, 1e-9);
                for l in g.links(z.vertex as usize) {
                    let (c, f) = match place[l.to as usize] {
                        // Out of reach of the edge.
                        NONE if bare(l.to) => (0.0, 0.0),
                        NONE => (1.0, depth[l.to as usize]),
                        k => (zone[k as usize].cover, zone[k as usize].fill),
                    };
                    cover += l.w * c;
                    fill += l.w * f;
                    all += l.w;
                }
                (z.cover + part * (cover / all - z.cover), z.fill + part * (fill / all - z.fill))
            };
            zone[c * CHUNK..((c + 1) * CHUNK).min(zone.len())].iter().map(mean).collect::<Vec<_>>()
        })
        .concat();
        zone.iter_mut().zip(next).for_each(|(z, n)| (z.cover, z.fill) = n);
    }
    zone
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::{hash, v3, Aabb, Xf};
    use em_geo::shapes;

    #[test]
    fn a_ragged_puddle_has_a_smooth_outline() {
        let slab = shapes::rounded_box(v3(8.0, 1.0, 8.0), 0.2, 3);
        let room = Aabb::new(v3(-3.0, -0.5, -3.0), v3(3.0, 2.0, 3.0));
        let g = Ground::new(&[(&slab, Xf::ID)], room, 0.1, 0.25, 0.3, |_| 0.3);
        let far = |i: u32| g.p[i as usize].x.hypot(g.p[i as usize].z);
        let on_top = |i: &u32| g.n[*i as usize].y > 0.9;
        let ragged = |i: &u32| far(*i) < 1.5 + 0.12 * (hash::unit(hash::combine64(3, *i as u64) as u32) - 0.5);
        let wet: Vec<(u32, f32)> = (0..g.len() as u32).filter(on_top).filter(ragged).map(|i| (i, 0.2)).collect();
        let drawn = rounded(&g, 1.0 / RISE, &wet, -0.3);
        // Where the depth is nought, from the vertices close to that.
        let edge: Vec<f32> = drawn.iter().filter(|d| on_top(&d.0) && d.1.abs() < 0.03).map(|&(i, d)| far(i) + d).collect();
        let (lo, hi) = edge.iter().fold((9.0f32, 0.0f32), |(lo, hi), &r| (lo.min(r), hi.max(r)));
        assert!(edge.len() > 30 && lo > 1.42 && hi < 1.6 && hi - lo < 0.1, "{lo} to {hi}, {} points", edge.len());
        // It is as deep as before inside.
        assert!(drawn.iter().filter(|d| far(d.0) < 1.0 && on_top(&d.0)).all(|d| (d.1 - 0.2).abs() < 0.004));
    }
}
