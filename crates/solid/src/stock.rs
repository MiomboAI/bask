//! Meshes as bodies, and bodies as meshes that look like what they were made of.

use crate::{Fault, Net, Solid};
use em_base::hash::Map;
use em_base::v3;
use em_geo::Mesh;
use std::ops::Range;

/// Heights that are no farther apart than this share of the farthest from nothing are one: they
/// were meant to be, and came out differently because they were worked out in two ways.
const ALIKE: f64 = 1e-6;
/// Normals that differ by less look the same.
const EVEN: f64 = 1e-3;

/// A mesh out of which bodies are taken, all of them on one net.
pub struct Stock<'a> {
    mesh: &'a Mesh,
    net: Net,
    places: Vec<P>,
    flats: Vec<Flat>,
    /// The flat that each triangle is in.
    of: Vec<u32>,
}

type P = [f64; 3];
/// What there is to know of a place on a surface: its normal, then its two coordinates there.
type Look = [f64; 5];

/// Triangles beside each other in one plane, over which the look of the surface goes on evenly.
struct Flat {
    /// One of them, by its number.
    tri: u32,
    corner: P,
    /// How far one has come along two of its sides, for a way in the plane.
    along: [P; 2],
    normal: P,
    first: Look,
    /// How the look changes along each of the two.
    more: [Look; 2],
}

fn less(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Normal of a triangle, as long as twice its area.
fn normal(t: [P; 3]) -> P {
    cross(less(t[1], t[0]), less(t[2], t[0]))
}

impl Flat {
    /// All that goes on evenly from this triangle. None if it has no area.
    fn new(tri: u32, corners: [P; 3], looks: [Look; 3]) -> Option<Flat> {
        let n = normal(corners);
        let size = dot(n, n);
        if size.sqrt() < f64::MIN_POSITIVE {
            return None;
        }
        let per = |v: P, k: f64| v.map(|c| c / k);
        let (b, c) = (less(corners[1], corners[0]), less(corners[2], corners[0]));
        let by = |k: usize| std::array::from_fn(|i| looks[k][i] - looks[0][i]);
        Some(Flat { tri, corner: corners[0], along: [per(cross(c, n), size), per(cross(n, b), size)], normal: per(n, size.sqrt()), first: looks[0], more: [by(1), by(2)] })
    }

    fn look(&self, p: P) -> Look {
        let way = less(p, self.corner);
        let [u, v] = self.along.map(|a| dot(a, way));
        std::array::from_fn(|i| self.first[i] + u * self.more[0][i] + v * self.more[1][i])
    }
}

/// Do two places on a surface look the same, where lengths may be so far off?
fn alike(a: &Look, b: &Look, slack: f64) -> bool {
    let within = |r: Range<usize>, e: f64| r.into_iter().all(|k| (a[k] - b[k]).abs() <= e);
    within(0..3, EVEN) && within(3..5, slack)
}

impl<'a> Stock<'a> {
    /// Of some of its triangles it `matters` how their surface coordinates run. Those of others may
    /// come out even all over a flat place, which makes it less work.
    pub fn new(mesh: &'a Mesh, matters: impl Fn(usize) -> bool) -> Stock<'a> {
        let mut places: Vec<P> = mesh.p.iter().map(|p| [p.x, p.y, p.z].map(f64::from)).collect();
        let far = places.iter().flatten().fold(0.0, |m: f64, v| m.max(v.abs()));
        (0..3).for_each(|axis| level(&mut places, axis, ALIKE * far));
        let bound = |k: usize, of: fn(f64, f64) -> f64| places.iter().map(|p| p[k]).reduce(of).unwrap_or(0.0);
        let net = Net::between([0, 1, 2].map(|k| bound(k, f64::min)), [0, 1, 2].map(|k| bound(k, f64::max)));
        let (flats, of) = flats(mesh, matters, &places, 10.0 * ALIKE * far);
        Stock { mesh, net, places, flats, of }
    }

    /// The body within these triangles, or the bodies.
    pub fn solid(&self, tris: Range<usize>) -> Result<Solid, Fault> {
        Solid::new(&self.net, &self.places, &self.mesh.tri[tris.clone()], &self.of[tris])
    }

    /// The triangles of a body made of those from here. Their surfaces look as they did, turned
    /// over where they are the wall of a cut. With each goes the number of one that it was
    /// a part of, or lay beside.
    pub fn mesh(&self, solid: &Solid) -> Result<(Mesh, Vec<u32>), Fault> {
        let skin = solid.skin()?;
        let mut outwards = vec![0.0; self.flats.len()];
        for (t, of) in skin.tri.iter().zip(&skin.of) {
            outwards[*of as usize] += dot(normal(t.map(|i| skin.p[i as usize])), self.flats[*of as usize].normal);
        }
        let slack = 1e-4 * self.places.iter().flatten().fold(0.0, |m: f64, v| m.max(v.abs()));
        let mut out = Mesh::default();
        // The corners that there are at each place, one after the other.
        let (mut first, mut next, mut looks) = (vec![u32::MAX; skin.p.len()], vec![], vec![]);
        for (t, of) in skin.tri.iter().zip(&skin.of) {
            let (flat, turn) = (&self.flats[*of as usize], outwards[*of as usize].signum());
            let corners = t.map(|i| {
                let p = skin.p[i as usize];
                let mut look = flat.look(p);
                look[..3].iter_mut().for_each(|c| *c *= turn);
                let mut at = first[i as usize];
                while at != u32::MAX && !alike(&looks[at as usize], &look, slack) {
                    at = next[at as usize];
                }
                if at == u32::MAX {
                    let [x, y, z, u, v] = look.map(|c| c as f32);
                    at = out.push(v3(p[0] as f32, p[1] as f32, p[2] as f32), v3(x, y, z).norm(), [u, v]);
                    next.push(std::mem::replace(&mut first[i as usize], at));
                    looks.push(look);
                }
                at
            });
            out.tri.push(corners);
        }
        Ok((out, skin.of.iter().map(|of| self.flats[*of as usize].tri).collect()))
    }
}

/// Let heights along an axis that lie so close together be one: that of the earliest corner.
fn level(places: &mut [P], axis: usize, slack: f64) {
    let mut order: Vec<(f64, u32)> = places.iter().map(|p| p[axis]).zip(0..).collect();
    order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut rest = &order[..];
    while let Some(low) = rest.first() {
        // Where one follows upon the other without an end they part where the gap is largest.
        let end = rest.partition_point(|h| h.0 <= low.0 + slack).max(1);
        let gap = |k: &usize| rest.get(*k).map_or(f64::INFINITY, |h| h.0 - rest[k - 1].0);
        let (one, more) = rest.split_at((1..=end).max_by(|a, b| gap(a).total_cmp(&gap(b))).expect("one at least"));
        let first = one.iter().map(|h| h.1).min().expect("one at least");
        let height = places[first as usize][axis];
        one.iter().for_each(|h| places[h.1 as usize][axis] = height);
        rest = more;
    }
}

/// The flats of a mesh, and which of them each triangle is in.
fn flats(mesh: &Mesh, matters: impl Fn(usize) -> bool, places: &[P], slack: f64) -> (Vec<Flat>, Vec<u32>) {
    let corners = |t: usize| mesh.tri[t].map(|i| places[i as usize]);
    let look = |i: u32| {
        let (n, uv) = (mesh.n[i as usize], mesh.uv[i as usize]);
        [n.x, n.y, n.z, uv[0], uv[1]].map(f64::from)
    };
    let mut beside: Map<[u32; 2], [u32; 2]> = Map::with_capacity_and_hasher(2 * mesh.tri.len(), Default::default());
    let sides = |t: usize| {
        let [a, b, c] = mesh.tri[t];
        [[a, b, c], [b, c, a], [c, a, b]].map(|[a, b, far]| ([a.min(b), a.max(b)], far))
    };
    for t in 0..mesh.tri.len() {
        for (side, _) in sides(t) {
            beside.entry(side).and_modify(|two| two[1] = t as u32).or_insert([t as u32; 2]);
        }
    }
    // The largest tells best how it goes on.
    let mut order: Vec<(f64, u32)> = (0..mesh.tri.len()).map(|t| normal(corners(t))).map(|n| dot(n, n)).zip(0..).collect();
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let (mut flats, mut of) = (vec![], vec![u32::MAX; mesh.tri.len()]);
    for (_, start) in order {
        if of[start as usize] != u32::MAX {
            continue;
        }
        let own = flats.len() as u32;
        of[start as usize] = own;
        let Some(flat) = Flat::new(start, corners(start as usize), mesh.tri[start as usize].map(look)) else {
            // Nothing is made of it.
            of[start as usize] = 0;
            continue;
        };
        let slot = mesh.slot_of(start as usize);
        let rough = if matters(start as usize) { slack.max(1e-5) } else { f64::INFINITY };
        let goes_on = |t: usize, far: u32| {
            let p = places[far as usize];
            mesh.slot_of(t) == slot && dot(less(p, flat.corner), flat.normal).abs() <= slack && alike(&flat.look(p), &look(far), rough) && dot(normal(corners(t)), flat.normal) > 0.0
        };
        let mut todo = vec![start];
        while let Some(t) = todo.pop() {
            for (side, _) in sides(t as usize) {
                for next in beside[&side] {
                    let far = sides(next as usize).into_iter().find(|s| s.0 == side).expect("it is beside it").1;
                    if of[next as usize] == u32::MAX && goes_on(next as usize, far) {
                        of[next as usize] = own;
                        todo.push(next);
                    }
                }
            }
        }
        flats.push(flat);
    }
    (flats, of)
}
