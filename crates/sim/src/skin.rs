//! The surface of a poured liquid as meshes to look at, and through.
//!
//! The film is given as depths on the vertices of the ground. Its surface is
//! where height above the ground equals the depth below: a scalar field on
//! the ground's own lattice, which also welds the foot of the thread on.
//! Where the ground is dry the depth goes on below zero, so the liquid ends
//! by diving into the solid, with a clean line where the two surfaces cross.

use crate::bake::Bake;
use crate::bubbles;
use crate::film::Film;
use crate::grid::{Grid, BLOCK, CELLS, NODES};
use crate::ground::Ground;
use crate::nets;
use crate::pour::{Foot, Pour, State};
use crate::strand::{self, Knot};
use em_base::{par, v3, V3};
use em_geo::Mesh;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub struct Skin {
    ground: Arc<Ground>,
    /// For every stored block of the ground's lattice, made when needed.
    ties: Vec<OnceLock<Ties>>,
}

/// The vertices each node of a block takes its depth from, and what to add to
/// its height above the nearest ground.
struct Ties {
    first: [u16; BLOCK + 1],
    near: Vec<(u32, f32)>,
    lift: Vec<f32>,
}

/// A pour at any moment, ready to be drawn.
pub struct Moment {
    /// Depth on every vertex of the ground, negative where it is dry.
    depth: Vec<f32>,
    /// Vertices whose surroundings the liquid's surface passes through.
    shown: Vec<u32>,
    thread: Vec<Knot>,
    /// Lower end of the thread, as wide as what it lays down.
    heel: Vec<Knot>,
}

/// Depth given to ground far from any liquid, in cells.
const DEEP: f32 = -3.0;

impl Skin {
    pub fn new(ground: Arc<Ground>) -> Skin {
        let ties = (0..ground.field.len()).map(|_| OnceLock::new()).collect();
        Skin { ground, ties }
    }

    /// The pour `f` of the way between two states of it.
    pub fn moment(&self, film: &Film, a: &State, b: &State, f: f32) -> Moment {
        let g = &*self.ground;
        let mut depth = vec![DEEP * g.dx; g.len()];
        let mut shown: Vec<u32> = vec![];
        for (s, share) in [(a, 1.0 - f), (b, f)] {
            for (i, d) in self.reach(film, s) {
                if depth[i as usize] == DEEP * g.dx {
                    shown.push(i);
                }
                depth[i as usize] += share * (d - DEEP * g.dx);
            }
        }
        let foot = match (a.foot, b.foot) {
            (Some(a), Some(b)) => {
                let coil = a.coil.mix(&b.coil, f);
                let axis = (a.at - a.coil.touch()).mix(b.at - b.coil.touch(), f);
                Some(Foot { at: axis + coil.touch(), r: a.r + (b.r - a.r) * f, coil })
            }
            (a, b) => if f < 0.5 { a } else { b },
        };
        let mut thread = strand::between(&a.strand, &b.strand, f);
        let heel = foot.map_or(vec![], |f| settle(&mut thread, &f));
        Moment { depth, shown, thread, heel }
    }

    /// Depth of a state on wet vertices, and as far beyond its edge as the
    /// surface matters: there it goes on at the slope the edge holds.
    fn reach(&self, film: &Film, s: &State) -> Vec<(u32, f32)> {
        let g = &*self.ground;
        let mut out: Vec<(u32, f32)> = film.reached.iter().copied().zip(s.depth.iter().copied()).collect();
        let mut seen: HashMap<u32, f32> = HashMap::new();
        let mut wet = vec![false; g.len()];
        out.iter().for_each(|o| wet[o.0 as usize] = true);
        let mut from = 0;
        for _ in 0..4 {
            let to = out.len();
            for k in from..to {
                let (i, d) = out[k];
                for l in g.links(i as usize).iter().filter(|l| !wet[l.to as usize]) {
                    let d = (d - l.len * film.grip(l.to)).min(0.0).max(DEEP * g.dx);
                    let e = seen.entry(l.to).or_insert(d);
                    *e = e.max(d);
                }
            }
            let mut ring: Vec<(u32, f32)> = seen.drain().collect();
            ring.sort_unstable_by_key(|r| r.0);
            ring.iter().for_each(|r| wet[r.0 as usize] = true);
            out.extend(ring);
            from = to;
        }
        out
    }

    /// The liquid between two moments: the body with the thread's foot, and
    /// the thread. They overlap, so they have to be drawn as two things of
    /// the same material.
    pub fn draw(&self, open: &Moment, close: &Moment) -> [Mesh; 2] {
        let mut body = Mesh::default();
        if !open.shown.is_empty() {
            let which = self.touched(&[open, close]);
            let (now, then) = (self.field(open, &which), self.field(close, &which));
            body = finish(&now, &then, |p| carried(p, &open.heel, &close.heel));
        }
        [body, strand::tube(&open.thread, &close.thread)]
    }

    /// Lattice blocks the surface may pass through at any of the moments.
    fn touched(&self, moments: &[&Moment]) -> Vec<usize> {
        let (g, field) = (&*self.ground, &self.ground.field);
        let mut on = vec![false; field.blocks().iter().product()];
        let side = field.h * CELLS as f32;
        let mut mark = |p: V3, r: f32| {
            let n = field.blocks();
            let span = |a: usize| {
                let at = |c: f32| ((c - field.lo[a]) / side).floor().clamp(0.0, n[a] as f32 - 1.0) as usize;
                at(p[a] - r)..=at(p[a] + r)
            };
            for k in span(2) {
                for j in span(1) {
                    for i in span(0) {
                        on[field.number([i, j, k])] = true;
                    }
                }
            }
        };
        for m in moments {
            for &i in &m.shown {
                mark(g.p[i as usize] + g.n[i as usize] * m.depth[i as usize], 3.0 * g.dx);
            }
            m.heel.iter().for_each(|k| mark(k.p, 3.0 * g.dx + k.r));
        }
        (0..on.len()).filter(|&b| on[b]).collect()
    }

    /// Height above the liquid's surface, about, on the lattice.
    fn field(&self, m: &Moment, which: &[usize]) -> Grid {
        let (g, base) = (&*self.ground, &self.ground.field);
        let mut out = Grid::like(base);
        out.store(which);
        let from: Vec<Option<usize>> = (0..out.len()).map(|b| base.stored(out.place(b))).collect();
        let place: Vec<[usize; 3]> = (0..out.len()).map(|b| out.place(b)).collect();
        let corner: Vec<V3> = place.iter().map(|&p| out.corner(p)).collect();
        out.fill(|b, d| {
            if let Some(from) = from[b] {
                let ties = self.ties[from].get_or_init(|| ties(g, from));
                let above = base.block(from);
                for (s, d) in d.iter_mut().enumerate() {
                    let near = &ties.near[ties.first[s] as usize..ties.first[s + 1] as usize];
                    let depth = if near.is_empty() { DEEP * g.dx } else { near.iter().map(|n| n.1 * m.depth[n.0 as usize]).sum() };
                    *d = above[s] + ties.lift[s] + g.ball - depth;
                }
            } else {
                // Either far above the ground or far below it.
                let node = place[b].map(|c| (c * CELLS) as i32);
                d.fill(base.node(node));
            }
            if !m.heel.is_empty() {
                weld(d, corner[b], base.h, &m.heel);
            }
        });
        out
    }
}

/// Which vertices each node of block `b` takes its depth from: those around
/// the nearest point of the ground.
fn ties(g: &Ground, b: usize) -> Ties {
    let corner = g.field.corner(g.field.place(b));
    let mut t = Ties { first: [0; BLOCK + 1], near: vec![], lift: vec![0.0; BLOCK] };
    for s in 0..BLOCK {
        let x = corner + v3((s % NODES) as f32, (s / NODES % NODES) as f32, (s / NODES / NODES) as f32) * g.field.h;
        let feet = feet(g, x);
        let all: f32 = feet.iter().map(|f| f.share).sum();
        for f in &feet {
            t.lift[s] += (f.h - feet[0].h) * f.share / all;
            around(g, f, f.share / all, &mut t.near);
        }
        t.first[s + 1] = t.near.len() as u16;
    }
    t
}

/// A point of the ground straight below some place, by its own normal.
struct Below {
    q: V3,
    n: V3,
    /// Height of the place above it.
    h: f32,
    share: f32,
}

/// Where the ground is nearest to `x`; in the middle of a crease, where that
/// jumps from one side to the other, also where it is nearly as near.
fn feet(g: &Ground, x: V3) -> Vec<Below> {
    let below = |y: V3| {
        let (v, d) = g.field.smooth(y);
        let (h, n) = (v + g.ball, d.norm());
        (Below { q: y - n * h, n, h, share: 1.0 }, d.len2())
    };
    let (first, steep) = below(x);
    if first.h <= 1.2 * DEEP * g.dx || steep < 1e-3 {
        return vec![];
    }
    let mut out = vec![first];
    if steep > 0.95 {
        return out;
    }
    for k in 0..27 {
        let way = v3((k % 3) as f32, (k / 3 % 3) as f32, (k / 9) as f32) - V3::splat(1.0);
        let (mut f, steep) = below(x + way * (1.6 * g.dx));
        f.h = (x - f.q).len();
        f.share = (1.0 - (f.h - out[0].h) / (2.0 * g.dx)).clamp(0.0, 1.0).powi(2);
        if steep > 0.5 && f.share > 0.0 && out.iter().all(|o| o.n.dot(f.n) < 0.8 || (o.q - f.q).len2() > 9.0 * g.dx * g.dx) {
            out.push(f);
        }
    }
    out
}

/// Shares of the vertices around a foot, such that a depth that changes evenly
/// over the ground is met exactly.
fn around(g: &Ground, f: &Below, share: f32, out: &mut Vec<(u32, f32)>) {
    let r = 1.75 * g.dx;
    let (u, v) = f.n.basis();
    // Least squares fit of a plane over the ground around the foot.
    let mut m = [[0.0f64; 3]; 3];
    let near = g.near(f.q, r);
    let term = |i: u32| {
        let d = g.p[i as usize] - f.q;
        let w = (1.0 - d.len2() / (r * r)).max(0.0).powi(2) * g.n[i as usize].dot(f.n).max(0.0);
        (w as f64, [1.0, (d.dot(u) / g.dx) as f64, (d.dot(v) / g.dx) as f64])
    };
    for &i in &near {
        let (w, e) = term(i);
        (0..3).for_each(|a| (0..3).for_each(|b| m[a][b] += w * e[a] * e[b]));
    }
    if m[0][0] <= 1e-4 {
        return;
    }
    // A little stiffness keeps lopsided neighbourhoods tame.
    m[1][1] += 0.02 * m[0][0];
    m[2][2] += 0.02 * m[0][0];
    let c = solve(m);
    for &i in &near {
        let (w, e) = term(i);
        let w = w * (c[0] * e[0] + c[1] * e[1] + c[2] * e[2]);
        if w != 0.0 {
            out.push((i, w as f32 * share));
        }
    }
}

/// Solution of the symmetric system m c = (1, 0, 0).
fn solve(m: [[f64; 3]; 3]) -> [f64; 3] {
    let cof = |a: usize, b: usize| {
        let (r, c) = ([(a + 1) % 3, (a + 2) % 3], [(b + 1) % 3, (b + 2) % 3]);
        m[r[0]][c[0]] * m[r[1]][c[1]] - m[r[0]][c[1]] * m[r[1]][c[0]]
    };
    let c = [cof(0, 0), cof(0, 1), cof(0, 2)];
    let det = m[0][0] * c[0] + m[0][1] * c[1] + m[0][2] * c[2];
    c.map(|v| v / det)
}

/// Join the lower end of the thread to the body with a fillet.
fn weld(d: &mut [f32; BLOCK], corner: V3, h: f32, heel: &[Knot]) {
    let stout = heel[0].r;
    let k = 0.9 * stout;
    let side = h * CELLS as f32;
    let middle = corner + V3::splat(0.5 * side);
    let near = heel.iter().map(|k| (k.p - middle).len() - k.r).fold(f32::INFINITY, f32::min);
    if near > side * 0.87 + k {
        return;
    }
    for (s, d) in d.iter_mut().enumerate() {
        let x = corner + v3((s % NODES) as f32, (s / NODES % NODES) as f32, (s / NODES / NODES) as f32) * h;
        let rope = heel.windows(2).map(|w| {
            let (a, along) = (w[0].p, w[1].p - w[0].p);
            let f = ((x - a).dot(along) / along.len2().max(1e-12)).clamp(0.0, 1.0);
            (x - a - along * f).len() - (w[0].r + (w[1].r - w[0].r) * f)
        });
        let rope = rope.fold(f32::INFINITY, f32::min);
        let e = (k - (rope - *d).abs()).max(0.0) / k;
        *d = rope.min(*d) - e * e * k * 0.25;
    }
}

/// Bend the thread to where it touches down, and return its lower end: as
/// stout there as what it lays, slipping inside the thread further up.
fn settle(thread: &mut [Knot], f: &Foot) -> Vec<Knot> {
    for k in thread.iter_mut() {
        k.p += f.coil.lean(k.p.y - f.at.y);
    }
    let up = |k: &Knot| (k.p.y - f.at.y).max(0.0) / f.coil.rope;
    let low = thread.iter().filter(|k| k.p.y > f.at.y - f.coil.rope && up(k) < 3.0);
    let low: Vec<Knot> = low.map(|k| {
        let r = 0.85 * k.r;
        Knot { r: r + (f.coil.rope - r).max(0.0) * (-(up(k) / 1.1).powi(2)).exp(), ..*k }
    }).collect();
    // Knots crowd at the foot; a dozen describe it.
    let step = (low.len() / 12).max(1);
    low.into_iter().step_by(step).collect()
}

/// Way the heel takes what is near it along, from one moment to the next.
fn carried(p: V3, open: &[Knot], close: &[Knot]) -> V3 {
    let (Some(a), Some(b)) = (open.first(), close.first()) else { return V3::ZERO };
    let near = open.iter().map(|k| (p - k.p).len() - k.r).fold(f32::INFINITY, f32::min);
    let share = (1.0 - near / a.r).clamp(0.0, 1.0);
    // Higher up the thread leans less and moves less.
    let up = ((p.y - a.p.y) / (3.0 * a.r)).clamp(0.0, 1.0);
    let top = open.last().zip(close.last()).map_or(V3::ZERO, |(a, b)| b.p - a.p);
    (b.p - a.p).mix(top, up) * share
}

/// Mesh of the zero level of `now`, moving to that of `then`; `ahead` is a
/// first guess of the way there.
fn finish(now: &Grid, then: &Grid, ahead: impl Fn(V3) -> V3 + Sync) -> Mesh {
    let net = nets::surface(now, 0.0).halved();
    let onto = |g: &Grid, p: V3| {
        let (v, d) = g.smooth_within(p)?;
        let l = d.len2();
        (l > 0.04).then(|| p - d * (v / l).clamp(-g.h, g.h))
    };
    let placed = par::map(net.p.len().div_ceil(1024), |c| {
        let one = |i: usize| -> Option<(V3, V3, V3)> {
            let p = onto(now, onto(now, net.p[i])?)?;
            let n = now.smooth_within(p)?.1.norm();
            let q = onto(then, onto(then, p + ahead(p))?)?;
            Some((p, n, q - p))
        };
        (c * 1024..((c + 1) * 1024).min(net.p.len())).map(one).collect::<Vec<_>>()
    })
    .concat();
    // Leave out what touches the rim of the stored region: it is out of
    // sight, inside the solid.
    let mut to = vec![u32::MAX; placed.len()];
    let mut m = Mesh::default();
    for q in &net.quad {
        if q.iter().any(|&i| placed[i as usize].is_none()) {
            continue;
        }
        let c = q.map(|i| {
            if to[i as usize] == u32::MAX {
                let (p, n, v) = placed[i as usize].unwrap();
                m.motion.push(v);
                to[i as usize] = m.push(p, n, [p.x, p.z]);
            }
            to[i as usize]
        });
        m.quad(c[0], c[1], c[2], c[3]);
    }
    m
}

/// What a pour looks like while the shutter is open: `[body, thread, bubbles]`.
pub fn exposed(skin: &Skin, bake: &mut Bake<Pour>, open: f32, close: f32) -> [Mesh; 3] {
    bake.run(close);
    let moment = |t: f32| {
        let (a, b, f) = bake.get(t);
        skin.moment(&bake.process().film, a, b, f)
    };
    let air = |t: f32| {
        let (a, b, f) = bake.get(t);
        bubbles::between(&a.bubbles, &b.bubbles, f)
    };
    let [body, thread] = skin.draw(&moment(open), &moment(close));
    [body, thread, bubbles::spheres(&air(open), &air(close))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::liquid::Liquid;
    use crate::stream::Spout;
    use em_base::{Aabb, Xf};
    use em_geo::shapes;

    #[test]
    fn what_is_drawn_holds_what_was_poured() {
        let m = shapes::rounded_box(v3(10.0, 1.0, 10.0), 0.3, 4);
        let room = Aabb::new(v3(-6.0, -0.5, -6.0), v3(6.0, 2.5, 6.0));
        let ground = Arc::new(Ground::new(&[(&m, Xf::ID)], room, 0.1, 0.25, 1.5, |_| 1.5));
        let liquid = Liquid::kitchen(8.0);
        let spout = Spout { path: vec![v3(0.0, 12.0, 0.0)], rate: 8.0, from: 0.0, until: 1.0 };
        let mut bake = Bake::new(Pour::new(ground.clone(), liquid, spout));
        let skin = Skin::new(ground);
        let [body, ..] = exposed(&skin, &mut bake, 2.9, 2.92);
        assert!(body.p.iter().chain(&body.motion).all(|p| p.is_finite()));
        // Volume between the liquid's surface and the slab's top at y = 1.
        let mut volume = 0.0;
        for t in 0..body.tri.len() {
            let c = body.corners(t, 0.0);
            let flat = 0.5 * ((c[2].x - c[0].x) * (c[1].z - c[0].z) - (c[1].x - c[0].x) * (c[2].z - c[0].z));
            volume += flat * c.iter().map(|p| (p.y - 1.0).max(0.0)).sum::<f32>() / 3.0;
        }
        let poured = bake.process().film.total();
        assert!((volume / poured - 1.0).abs() < 0.06, "{volume} drawn, {poured} poured");
        // It creeps to rest: nothing in sight moves any more.
        let [body, ..] = exposed(&skin, &mut bake, 12.0, 12.02);
        let seen = body.p.iter().zip(&body.motion).filter(|(p, _)| p.y > 1.01);
        assert!(seen.map(|(_, m)| m.len()).fold(0.0, f32::max) < 0.005);
    }
}
