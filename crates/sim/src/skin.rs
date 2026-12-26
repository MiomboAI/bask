//! The surface of a poured liquid as meshes to look at, and through.
//!
//! The film is given as depths on the vertices of the ground. Its surface is
//! the zero level of a field on the ground's own lattice (`shell`), which also
//! welds the ends of the threads on. Where the ground is dry the depth goes on
//! below zero, so the liquid ends by diving into the solid, with a clean line
//! where the two surfaces cross.

use crate::bake::Bake;
use crate::bubbles;
use crate::edge;
use crate::film::Film;
use crate::grid::{Grid, BLOCK, CELLS, NODES};
use crate::ground::Ground;
use crate::nets;
use crate::fall::{Fell, Foot};
use crate::pour::{Pour, State};
use crate::shell::{self, Top};
use crate::strand::{self, Knot};
use em_base::{par, v3, V3};
use em_geo::Mesh;
use std::sync::{Arc, OnceLock};

pub struct Skin {
    ground: Arc<Ground>,
    /// For every stored block of the ground's lattice the vertex nearest to
    /// each node, or `NONE`, found when needed.
    nearest: Vec<OnceLock<Vec<u32>>>,
}

/// A pour at any moment, ready to be drawn.
pub struct Moment {
    /// Depth on every vertex of the ground, negative where it is dry.
    depth: Vec<f32>,
    /// The liquid's surface, wherever it is not hidden for sure.
    tops: Vec<Top>,
    lines: Vec<Line>,
}

/// A thread by its number, and its ends where they join the body.
struct Line {
    id: u32,
    knots: Vec<Knot>,
    /// Lower end, as wide as what it lays down.
    heel: Option<End>,
    /// Upper end, if it hangs from the film.
    neck: Option<End>,
}

/// A part of a thread that belongs to the body as well, never empty.
struct End {
    knots: Vec<Knot>,
    /// How large the fillet is that joins it.
    soft: f32,
}

const NONE: u32 = u32::MAX;

/// Depth given to ground far from any liquid: below what is solid, and not
/// only below what the ground bridges.
fn sunk(g: &Ground) -> f32 {
    -g.ball - 2.0 * g.dx
}

impl Skin {
    pub fn new(ground: Arc<Ground>) -> Skin {
        let nearest = (0..ground.field.len()).map(|_| OnceLock::new()).collect();
        Skin { ground, nearest }
    }

    /// The pour `f` of the way between two states of it.
    pub fn moment(&self, film: &Film, a: &State, b: &State, f: f32) -> Moment {
        let g = &*self.ground;
        let sunk = sunk(g);
        let mut depth = vec![sunk; g.len()];
        let mut shown: Vec<u32> = vec![];
        for (s, share) in [(a, 1.0 - f), (b, f)] {
            let wet: Vec<(u32, f32)> = film.reached.iter().copied().zip(s.depth.iter().copied()).collect();
            for (i, d) in edge::rounded(g, film.liquid.grip, &wet, sunk) {
                if depth[i as usize] == sunk {
                    shown.push(i);
                }
                depth[i as usize] += share * (d - sunk);
            }
        }
        let mut ids: Vec<u32> = a.threads.iter().chain(&b.threads).map(|t| t.0).collect();
        ids.sort_unstable();
        ids.dedup();
        let lines = ids.into_iter().map(|id| {
            let of = |s: &State| s.threads.iter().find(|t| t.0 == id).map(|t| t.1.clone()).unwrap_or_default();
            line(id, &of(a), &of(b), f)
        }).collect();
        let tops = shell::tops(g, &film.liquid, &mut depth, &shown);
        Moment { depth, tops, lines }
    }

    /// The liquid between two moments: the body with the ends of the threads,
    /// and the threads. They overlap, so they have to be drawn as two things of
    /// the same material.
    pub fn draw(&self, open: &Moment, close: &Moment) -> [Mesh; 2] {
        let mut body = Mesh::default();
        if !open.tops.is_empty() {
            let which = self.touched(&[open, close]);
            let (now, then) = (self.field(open, &which), self.field(close, &which));
            body = finish(&now, &then, |p| carried(p, open, close));
        }
        let mut threads = Mesh::default();
        for a in &open.lines {
            let b = close.lines.iter().find(|b| b.id == a.id).map_or(&[][..], |b| &b.knots);
            threads.append(&strand::tube(&a.knots, b));
        }
        [body, threads]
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
            m.tops.iter().for_each(|t| mark(t.p, 3.0 * g.dx));
            m.ends().flat_map(|e| &e.knots).for_each(|k| mark(k.p, 3.0 * g.dx + k.r));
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
        let reach = shell::sorted(&out, &m.tops);
        out.fill(|b, d| {
            let near = from[b].map(|from| self.nearest[from].get_or_init(|| nearest(g, from)));
            let vertex = |s: usize| near.map_or(NONE, |n| n[s]);
            match from[b] {
                Some(from) => {
                    let above = base.block(from);
                    let depth = |s: usize| if vertex(s) == NONE { sunk(g) } else { m.depth[vertex(s) as usize] };
                    d.iter_mut().enumerate().for_each(|(s, d)| *d = above[s] + g.ball - depth(s));
                }
                // Either far above the ground or far below it.
                None => d.fill(base.node(place[b].map(|c| (c * CELLS) as i32))),
            }
            let sides = |s: usize| if vertex(s) == NONE { V3::ZERO } else { g.broad(vertex(s)).0 };
            shell::blend(d, corner[b], base.h, reach[b].iter().map(|&t| &m.tops[t as usize]), sides);
            m.ends().for_each(|e| weld(d, corner[b], base.h, e));
        });
        out
    }
}

/// The vertex nearest to each node of block `b`, but for those deep inside.
fn nearest(g: &Ground, b: usize) -> Vec<u32> {
    let corner = g.field.corner(g.field.place(b));
    let one = |s: usize| {
        let x = corner + v3((s % NODES) as f32, (s / NODES % NODES) as f32, (s / NODES / NODES) as f32) * g.field.h;
        let (h, n) = g.height(x);
        if h <= sunk(g) {
            return NONE;
        }
        let foot = x - n * h;
        let far = |i: &u32| (g.p[*i as usize] - foot).len2();
        g.near(foot, 1.75 * g.dx).into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(NONE)
    };
    (0..BLOCK).map(one).collect()
}

impl Moment {
    /// Ends of threads that join the body.
    fn ends(&self) -> impl Iterator<Item = &End> {
        self.lines.iter().flat_map(|l| [&l.heel, &l.neck]).flatten()
    }
}

/// The thread `id` a share `f` of the way between two ticks.
fn line(id: u32, a: &Fell, b: &Fell, f: f32) -> Line {
    let foot = match (a.foot, b.foot) {
        (Some(a), Some(b)) => {
            let coil = a.coil.mix(&b.coil, f);
            let axis = (a.at - a.coil.touch()).mix(b.at - b.coil.touch(), f);
            Some(Foot { at: axis + coil.touch(), r: a.r + (b.r - a.r) * f, coil, clings: a.clings.mix(b.clings, f) })
        }
        (a, b) => if f < 0.5 { a } else { b },
    };
    let mut knots = strand::between(&a.strand, &b.strand, f);
    let heel = foot.and_then(|f| settle(&mut knots, &f));
    let deep = a.root.zip(b.root).map(|(a, b)| a + (b - a) * f).or(b.root);
    let neck = deep.and_then(|deep| neck(&knots, deep));
    Line { id, knots, heel, neck }
}

/// The upper end of a thread that comes out of a drop `deep` below: as far down
/// as the fillet reaches, then slipping inside the thread.
fn neck(thread: &[Knot], deep: f32) -> Option<End> {
    let down = |k: &Knot| thread[thread.len() - 1].p.y - k.p.y;
    let soft = 2.0 * thread.iter().find(|k| down(k) < deep)?.r;
    let long = deep + 1.3 * soft;
    let low = thread.iter().filter(|k| down(k) < long);
    Some(End { knots: low.map(|k| Knot { r: k.r * (0.98 - 0.23 * (down(k) / long).powi(8)), ..*k }).collect(), soft })
}

/// Join the end of a thread to the body.
fn weld(d: &mut [f32; BLOCK], corner: V3, h: f32, end: &End) {
    let side = h * CELLS as f32;
    let middle = corner + V3::splat(0.5 * side);
    let (knots, k) = (&end.knots, end.soft);
    let near = knots.iter().map(|k| (k.p - middle).len() - k.r).fold(f32::INFINITY, f32::min);
    if near > side * 0.87 + k {
        return;
    }
    for (s, d) in d.iter_mut().enumerate() {
        let x = corner + v3((s % NODES) as f32, (s / NODES % NODES) as f32, (s / NODES / NODES) as f32) * h;
        let rope = knots.windows(2).map(|w| {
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
/// stout there as what it lays, slipping inside the thread further up. What
/// meets a steep side bends to that and ends in there, out of sight.
fn settle(thread: &mut [Knot], f: &Foot) -> Option<End> {
    let high = 4.0 * f.r + f.clings.len();
    for k in thread.iter_mut() {
        let up = k.p.y - f.at.y;
        let near = (1.0 - up / high).clamp(0.0, 1.0);
        k.p += f.coil.lean(up) + f.clings * (near * near);
    }
    let up = |k: &Knot| (k.p.y - f.at.y).max(0.0) / f.coil.rope;
    let low = thread.iter().filter(|k| k.p.y > f.at.y - f.coil.rope && up(k) < 3.0);
    let low: Vec<Knot> = low.map(|k| {
        let r = 0.85 * k.r;
        Knot { r: r + (f.coil.rope - r).max(0.0) * (-(up(k) / 1.1).powi(2)).exp(), ..*k }
    }).collect();
    // Knots crowd at the foot; a dozen describe it.
    let step = (low.len() / 12).max(1);
    let knots: Vec<Knot> = low.into_iter().step_by(step).collect();
    let soft = 0.9 * knots.first()?.r;
    Some(End { knots, soft })
}

/// Way the heels take what is near them along, from one moment to the next.
fn carried(p: V3, open: &Moment, close: &Moment) -> V3 {
    let pairs = open.lines.iter().filter_map(|a| {
        let b = close.lines.iter().find(|b| b.id == a.id)?;
        Some((&a.heel.as_ref()?.knots, &b.heel.as_ref()?.knots))
    });
    pairs.fold(V3::ZERO, |sum, (open, close)| {
        let (a, b) = (open[0], close[0]);
        let near = open.iter().map(|k| (p - k.p).len() - k.r).fold(f32::INFINITY, f32::min);
        let share = (1.0 - near / a.r).clamp(0.0, 1.0);
        // Higher up the thread leans less and moves less.
        let up = ((p.y - a.p.y) / (3.0 * a.r)).clamp(0.0, 1.0);
        let top = close[close.len() - 1].p - open[open.len() - 1].p;
        sum + (b.p - a.p).mix(top, up) * share
    })
}

/// Mesh of the zero level of `now`, moving to that of `then`; `ahead` is a
/// first guess of the way there.
fn finish(now: &Grid, then: &Grid, ahead: impl Fn(V3) -> V3 + Sync) -> Mesh {
    let net = nets::surface(now, 0.0).halved();
    let onto = |g: &Grid, p: V3| {
        let (v, d) = g.smooth_within(p)?;
        // In a fold the field is flat, and the nearest zero anywhere.
        let l = d.len2().max(0.04);
        Some(p - d * (v / l).clamp(-g.h, g.h))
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

/// What a pour looks like while the shutter is open: `[body, thread, bubbles,
/// stain]`.
pub fn exposed(skin: &Skin, bake: &mut Bake<Pour>, open: f32, close: f32) -> [Mesh; 4] {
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
    let (a, b, f) = bake.get(open);
    let stain = bake.process().soak.stain(&a.soaked, &b.soaked, f);
    [body, thread, bubbles::spheres(&air(open), &air(close)), stain]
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
        let spout = Spout { path: vec![v3(0.0, 12.0, 0.0)], rate: 8.0, from: 0.0, until: 1.0, ..Spout::default() };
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

    #[test]
    fn a_sheet_comes_down_over_a_gap_in_one_piece() {
        // Two discs with round rims on each other, and honey over their edge.
        let rim = (0..=12).map(|k| (std::f32::consts::PI * (k as f32 / 12.0 - 0.5)).sin_cos());
        let mut line = vec![(0.0, 0.0)];
        line.extend(rim.map(|(s, c)| (2.4 + 0.6 * c, 0.6 + 0.6 * s)));
        line.push((0.0, 1.2));
        let disc = shapes::lathe(&line, 128);
        let parts = [(&disc, Xf::ID), (&disc, Xf::translate(v3(0.0, 1.2, 0.0)))];
        let room = Aabb::new(v3(-5.0, -0.5, -5.0), v3(5.0, 4.0, 5.0));
        let honey = Liquid::kitchen(10.0);
        let ground = Arc::new(Ground::new(&parts, room, 0.1, honey.sheet(2.0), 1.8, |_| 1.8));
        let spout = Spout { path: vec![v3(0.0, 9.0, 1.6)], rate: 10.0, from: 0.0, until: 9.0, ..Spout::default() };
        let mut bake = Bake::new(Pour::new(ground.clone(), honey, spout));
        let skin = Skin::new(ground.clone());
        let [body, ..] = exposed(&skin, &mut bake, 2.5, 2.52);
        // Every triangle in sight faces as its corners do, unless it is torn.
        let (mut lowest, mut all, mut torn) = (f32::MAX, 0.0, 0.0);
        for (t, tri) in body.tri.iter().enumerate() {
            let c = body.corners(t, 0.0);
            if c[1].y < 0.2 || c[1].z < 2.0 || ground.height(c[1]).0 < 0.05 {
                continue;
            }
            let face = (c[1] - c[0]).cross(c[2] - c[0]);
            lowest = lowest.min(c[1].y);
            all += face.len();
            if tri.iter().any(|&i| body.n[i as usize].dot(face) < 0.3 * face.len()) {
                torn += face.len();
            }
        }
        assert!(lowest < 0.9, "it is still at {lowest}");
        assert!(torn < 0.002 * all, "{torn} of {all} is torn");
    }
}
