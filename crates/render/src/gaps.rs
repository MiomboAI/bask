//! Gaps between walls through which the sky shines in, found by looking around.
//!
//! In a room, light from outside is best asked for where it comes in: see
//! `openings`. Nobody has to say where that is. From a few places in front of
//! the lens the scene is looked at all around; directions that meet nothing
//! and lie together are a gap, and what stands around them tells its plane.
//! Of all rectangles found that way the few are kept that most of the sky is
//! seen through. They only guide the search for light, so one that is a little
//! off costs time and no more.

use crate::env::{texel_angle, texel_dir};
use crate::matter::Matter;
use crate::openings::{Opening, Openings, Pane};
use crate::view::View;
use em_base::hash::Rng;
use em_base::{par, Fx8, Mx8, V3x8, LANES, V3};
use em_geo::{Hit, Ray, Rays};
use std::array::from_fn;
use std::f32::consts::{PI, TAU};

/// Directions of a look, around and from top to bottom.
const W: usize = 96;
const H: usize = 48;
/// Share of the sky in sight from which on it needs no help.
const OPEN: f32 = 0.3;
/// Gaps that show less of what is seen of the sky than this are left out, and
/// ones of more than this many steradians are no gaps.
const LEAST: f32 = 0.004;
const WIDE: f32 = 5.0;
/// Gaps kept, the share of the sky in sight that they have to show, and how
/// much more of what is seen through them has to be sky than all around.
const MOST: usize = 24;
const ENOUGH: f32 = 0.6;
const BETTER: f32 = 3.0;
/// What a direction in which the wall is met beside a gap takes away from the
/// worth of one that shows the sky.
const WASTE: f32 = 0.15;
/// Directions around a gap that tell where it is: this many rows of them.
const RIM: u8 = 3;
/// Planes tried for a gap, of each kind.
const TRIES: usize = 48;
/// Share of what is right beside a gap that has to be in its plane.
const FIRM: f32 = 0.4;
/// Thickest wall.
const THICK: f32 = 60.0;
/// How far a gap may go on past what is seen of it, relative to its size.
const HIDDEN: f32 = 2.0;
/// What hides a part of a gap from one side and is no wall: a curtain this
/// close to it.
const CLOSE: f32 = 30.0;
/// Lattice on which the edges of a gap are found.
const FINE: usize = 32;

/// A look around from one place: how far one sees in every direction, infinite
/// where the sky shows. Each of `ways` stands for a small solid angle.
struct Look<'a> {
    from: V3,
    ways: &'a [(V3, f32)],
    dist: Vec<f32>,
    /// All of the sky that is seen.
    sky: f32,
}

/// A bit of something beside a gap.
struct Bit {
    p: V3,
    /// Its normal, away from the viewer.
    n: V3,
    /// Near things count for more: through a window much is seen that is no
    /// part of it.
    weight: f32,
    /// Right beside the gap.
    next: bool,
}

/// A rectangle and the sky that is seen through it: numbers of directions of
/// all looks, in order, and the share of its look's sky in each.
struct Window {
    pane: Pane,
    sky: Vec<(usize, f32)>,
    /// How much of its wall is taken for a part of it.
    blocked: f32,
}

/// Openings of the scene through which most of its light from outside comes;
/// none if it stands in the open or if there is no telling.
pub fn gaps(matter: &Matter, view: &View) -> Vec<Pane> {
    let from = view.midway(matter);
    let ways: Vec<(V3, f32)> = (0..W * H).map(|i| (texel_dir(i % W, i / W, W, H), texel_angle(i / W, W, H))).collect();
    let mut looks = par::map(from.len(), |i| Look::new(matter, from[i], &ways));
    let open = |l: &Look| l.sky > OPEN * 4.0 * PI;
    // How far one sees in most directions, if the lens is not in the open.
    let room = looks.first().filter(|lens| !open(lens)).map(|lens| {
        let mut dist = lens.dist.clone();
        dist.sort_by(f32::total_cmp);
        (lens.from, dist[dist.len() / 2])
    });
    looks.sort_by(|a, b| a.sky.total_cmp(&b.sky));
    if looks.get(looks.len() / 2).is_none_or(open) && room.is_none() {
        return vec![];
    }
    looks.retain(|l| l.sky > 0.0 && !(room.is_some() && open(l)));
    let found = through(matter, &looks);
    match room {
        // A picture of a window shows what lies outside too, and places there tell
        // nothing of the room.
        Some((lens, far)) if found.is_empty() => {
            looks.retain(|l| (l.from - lens).len() < far);
            through(matter, &looks)
        }
        _ => found,
    }
}

/// Openings through which most of the sky is seen that these `looks` have in sight.
fn through(matter: &Matter, looks: &[Look]) -> Vec<Pane> {
    let each = par::map(looks.len(), |i| looks[i].panes(matter)).concat();
    let found = [merge(each.clone()), each].concat();
    let mut windows = par::map(found.len(), |i| Window::new(grown(found[i], matter), looks));
    // The one that shows most of what no other has shown, again and again.
    let mut kept = vec![];
    while kept.len() < MOST {
        let worth = |w: &Window| w.shown() - WASTE * w.blocked;
        let Some((i, most)) = windows.iter().map(worth).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
        if most < LEAST * looks.len() as f32 {
            break;
        }
        let w = windows.swap_remove(i);
        windows.iter_mut().for_each(|o| o.sky.retain(|s| w.sky.binary_search_by_key(&s.0, |s| s.0).is_err()));
        kept.push(w.pane);
    }
    if pays(&kept, looks) { kept } else { vec![] }
}

/// Is most of the sky in sight from `p`? A few looks tell.
pub fn is_open(matter: &Matter, p: V3) -> bool {
    const LOOKS: usize = 64;
    let dir = |i: usize| {
        let (up, turn) = (1.0 - (2 * i + 1) as f32 / LOOKS as f32, i as f32 * 2.399_963);
        let flat = (1.0 - up * up).sqrt();
        V3::new(flat * turn.cos(), up, flat * turn.sin())
    };
    let mut sky = 0usize;
    for base in (0..LOOKS).step_by(LANES) {
        let d = V3x8::from_lanes(|l| dir(base + l));
        let hits = wall8(matter, p, d, Mx8::first(LANES));
        sky += hits.iter().filter(|h| h.item == Hit::NONE).count();
    }
    sky as f32 > OPEN * LOOKS as f32
}

fn open(panes: &[Pane]) -> Openings {
    Openings::new(panes.iter().map(|p| Opening::new(*p, 1.0)).collect())
}

/// Is most of the sky seen through these, and is it found more easily there
/// than by looking up? In a wood it is not.
fn pays(panes: &[Pane], looks: &[Look]) -> bool {
    let panes = open(panes);
    let (mut looked, mut found, mut shown) = (0.0, 0.0, 0.0);
    for l in looks {
        let through = (0..W * H).filter(|&i| panes.first(l.from, l.ways[i].0).is_some());
        let (sky, rest): (Vec<usize>, Vec<usize>) = through.partition(|&i| l.dist[i].is_infinite());
        let [sky, rest] = [sky, rest].map(|v| v.iter().map(|&i| l.ways[i].1).sum::<f32>());
        (looked, found, shown) = (looked + sky + rest, found + sky, shown + sky / l.sky);
    }
    let up = looks.iter().map(|l| l.sky).sum::<f32>() / (looks.len() as f32 * TAU);
    shown > ENOUGH * looks.len() as f32 && found > looked * (BETTER * up).min(0.5)
}

/// The first thing that stops light.
fn wall(matter: &Matter, o: V3, d: V3) -> Hit {
    let mut ray = Ray { o, d, tmin: 0.0, tmax: f32::INFINITY };
    loop {
        let h = matter.world.hit(ray, 0.0);
        if h.item == Hit::NONE || !matter.lets_by(h.item) {
            return h;
        }
        ray.tmin = h.t * 1.000_01 + 1e-3;
    }
}

/// The first thing that stops light, for eight directions side by side.
fn wall8(matter: &Matter, o: V3, d: V3x8, active: Mx8) -> [Hit; LANES] {
    let mut rays = Rays { o: V3x8::splat(o), d, tmin: Fx8::zero(), tmax: Fx8::splat(f32::INFINITY) }.only(active);
    let mut hits = [Hit::MISS; LANES];
    while rays.lanes().any() {
        let got = matter.world.hit_together(rays, Fx8::zero());
        let mut more = 0u32;
        let mut tmin = [0.0f32; LANES];
        for l in rays.lanes().each() {
            hits[l] = got[l];
            if got[l].item != Hit::NONE && matter.lets_by(got[l].item) {
                more |= 1 << l;
                tmin[l] = got[l].t * 1.000_01 + 1e-3;
            }
        }
        if more == 0 {
            break;
        }
        rays = Rays { tmin: Fx8::from_array(tmin), ..rays }.only(Mx8::from_bits(more));
    }
    hits
}

/// Way to it.
fn way(matter: &Matter, o: V3, d: V3) -> f32 {
    let h = wall(matter, o, d);
    if h.item == Hit::NONE { f32::INFINITY } else { h.t }
}

impl<'a> Look<'a> {
    fn new(matter: &Matter, from: V3, ways: &'a [(V3, f32)]) -> Look<'a> {
        let mut dist = Vec::with_capacity(ways.len());
        let mut sky = 0.0f32;
        for chunk in ways.chunks(LANES) {
            let d = V3x8::from_lanes(|l| chunk[l.min(chunk.len() - 1)].0);
            let hits = wall8(matter, from, d, Mx8::first(chunk.len()));
            for (h, w) in hits.iter().zip(chunk) {
                if h.item == Hit::NONE {
                    dist.push(f32::INFINITY);
                    sky += w.1;
                } else {
                    dist.push(h.t);
                }
            }
        }
        Look { from, ways, dist, sky }
    }

    /// Rectangles around the largest gaps that are in sight.
    fn panes(&self, matter: &Matter) -> Vec<Pane> {
        let mut seen = vec![false; W * H];
        let mut all: Vec<(f32, Vec<usize>)> = vec![];
        for start in 0..W * H {
            if seen[start] || self.dist[start].is_finite() {
                continue;
            }
            seen[start] = true;
            let mut gap = vec![start];
            let mut next = 0;
            while next < gap.len() {
                for n in beside(gap[next]).filter(|&n| self.dist[n].is_infinite()) {
                    if !std::mem::replace(&mut seen[n], true) {
                        gap.push(n);
                    }
                }
                next += 1;
            }
            let size: f32 = gap.iter().map(|&i| self.ways[i].1).sum();
            if gap.len() >= 3 && size < WIDE && size > LEAST * self.sky {
                all.push((size, gap));
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        all.iter().take(MOST).filter_map(|g| self.pane(matter, &g.1)).collect()
    }

    /// The rectangle around a gap.
    fn pane(&self, matter: &Matter, gap: &[usize]) -> Option<Pane> {
        let (at, n) = self.plane(gap, &self.rim(matter, gap))?;
        let cross = |i: &usize| {
            let d = self.ways[*i].0;
            let t = (at - self.from).dot(n) / d.dot(n);
            (d.dot(n) > 0.03).then(|| self.from + d * t)
        };
        let points: Vec<V3> = gap.iter().filter_map(cross).collect();
        if points.len() * 3 < gap.len() * 2 {
            return None;
        }
        // Upright if it can be, or else the way it fits best.
        let up = V3::Y - n * n.y;
        let turns = if up.len() > 0.3 { 1 } else { 12 };
        let (a, b) = if turns == 1 { (up.norm().cross(n), up.norm()) } else { n.basis() };
        let turned = |k: usize| {
            let (s, c) = (k as f32 * 0.5 * PI / turns as f32).sin_cos();
            around(&points, at, a * c + b * s, b * c - a * s)
        };
        let rough = (0..turns).map(turned).min_by(|p, q| p.area().total_cmp(&q.area()))?;
        let texel = TAU / W as f32 * (rough.c - self.from).len();
        self.edges(matter, rough.wider(texel))
    }

    /// What is seen around a gap.
    fn rim(&self, matter: &Matter, gap: &[usize]) -> Vec<Bit> {
        let mut row = vec![u8::MAX; W * H];
        gap.iter().for_each(|&i| row[i] = 0);
        let mut all = gap.to_vec();
        let mut next = 0;
        while next < all.len() {
            let (i, far) = (all[next], row[all[next]]);
            for n in beside(i).filter(|_| far < RIM) {
                if row[n] == u8::MAX && self.dist[n].is_finite() {
                    row[n] = far + 1;
                    all.push(n);
                }
            }
            next += 1;
        }
        let bits = |around: &[usize]| {
            let d = V3x8::from_lanes(|l| self.ways[around[l.min(around.len() - 1)]].0);
            let hits = wall8(matter, self.from, d, Mx8::first(around.len()));
            let at = matter.world.contact(from_fn(|l| &hits[l.min(around.len() - 1)]), Fx8::zero());
            let bit = |(l, &i): (usize, &usize)| {
                let (p, n, (d, size)) = (at.p.lane(l), at.ng.lane(l), self.ways[i]);
                Bit { p, n: if n.dot(d) > 0.0 { n } else { -n }, weight: size / self.dist[i].max(1.0), next: row[i] == 1 }
            };
            around.iter().enumerate().map(bit).collect::<Vec<_>>()
        };
        all[gap.len()..].chunks(LANES).flat_map(bits).collect()
    }

    /// A point and the normal, away from the viewer, of the plane that a gap
    /// most likely lies in: that of a wall around it, or of its edges.
    fn plane(&self, gap: &[usize], rim: &[Bit]) -> Option<(V3, V3)> {
        let ahead = gap.iter().fold(V3::ZERO, |s, &i| s + self.ways[i].0 * self.ways[i].1).norm();
        let next: Vec<&Bit> = rim.iter().filter(|b| b.next).collect();
        let sum = |v: &mut dyn Iterator<Item = &Bit>| v.map(|b| b.weight).sum::<f32>();
        let (beside, all) = (sum(&mut next.iter().copied()), sum(&mut rim.iter()));
        // Points that far from the plane still count.
        let near = 0.02 * rim.iter().map(|b| b.weight * (b.p - self.from).len()).sum::<f32>() / all + 1.0;
        // Of a wall, just behind its face: that is where the gap is.
        let walls = rim.iter().step_by(rim.len().div_ceil(TRIES).max(1)).map(|b| (b.p + b.n * (0.5 * near).min(2.0), b.n));
        let mut rng = Rng::new(rim.len() as u32);
        let edges = (0..TRIES).filter_map(|_| {
            let [a, b, c] = from_fn(|_| next[rng.u32() as usize % next.len()].p);
            let n = (b - a).cross(c - a);
            (n.len() > near * near).then(|| (a, if n.dot(a - self.from) < 0.0 { -n.norm() } else { n.norm() }))
        });
        let score = |&(at, n): &(V3, V3)| {
            // The sides of a hole in a thick wall belong to it too.
            let is = |b: &Bit| {
                let (deep, across) = ((b.p - at).dot(n), b.n.dot(n).abs() < 0.2);
                deep > -near && deep < if across { THICK } else { near }
            };
            let firm = sum(&mut next.iter().copied().filter(|b| is(b))) >= FIRM * beside && (at - self.from).dot(n) > near;
            if firm { sum(&mut rim.iter().filter(|b| is(b))) / all * n.dot(ahead).max(0.0) } else { 0.0 }
        };
        // Equally good ones: rather a wall's.
        edges.chain(walls).map(|p| (score(&p), p)).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 > 0.0).map(|b| b.1)
    }

    /// The part of a rectangle behind which the sky shows, on a fine lattice.
    fn edges(&self, matter: &Matter, p: Pane) -> Option<Pane> {
        let at = |k: usize| (2.0 * k as f32 + 1.0) / FINE as f32 - 1.0;
        let dir = |i: usize| (p.at(at(i % FINE), at(i / FINE)) - self.from).norm();
        let mut cells: Vec<usize> = vec![];
        for base in (0..FINE * FINE).step_by(LANES) {
            let d = V3x8::from_lanes(|l| dir(base + l));
            let hits = wall8(matter, self.from, d, Mx8::first(LANES));
            for (l, h) in hits.iter().enumerate() {
                if h.item == Hit::NONE {
                    cells.push(base + l);
                }
            }
        }
        let span = |along: &dyn Fn(usize) -> usize| {
            let (lo, hi) = (cells.iter().map(|&i| along(i)).min()?, cells.iter().map(|&i| along(i)).max()?);
            Some((at(lo) - 1.0 / FINE as f32, at(hi) + 1.0 / FINE as f32))
        };
        let ((x0, x1), (y0, y1)) = (span(&|i| i % FINE)?, span(&|i| i / FINE)?);
        Some(part(p, (x0, y0), (x1, y1)))
    }
}

/// The directions next to one.
fn beside(i: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % W, i / W);
    let rows = [y.checked_sub(1), Some(y + 1).filter(|y| *y < H)];
    [y * W + (x + 1) % W, y * W + (x + W - 1) % W].into_iter().chain(rows.into_iter().flatten().map(move |y| y * W + x))
}

/// Put together what lies in one plane, side by side.
fn merge(mut panes: Vec<Pane>) -> Vec<Pane> {
    let mut i = 0;
    while i < panes.len() {
        let one = panes[i];
        let joined = (i + 1..panes.len()).find_map(|k| Some((k, joined(&one, &panes[k])?)));
        match joined {
            Some((k, both)) => {
                panes.swap_remove(k);
                panes[i] = both;
                i = 0;
            }
            None => i += 1,
        }
    }
    panes
}

/// The rectangle around `points`, with sides along the unit vectors `a` and
/// `b`, in the plane through `at`.
fn around(points: &[V3], at: V3, a: V3, b: V3) -> Pane {
    let span = |a: V3| points.iter().map(|p| (*p - at).dot(a)).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
    let ((x0, x1), (y0, y1)) = (span(a), span(b));
    let half = |l: f32, h: f32| ((h - l) * 0.5).max(1e-3);
    Pane { c: at + a * ((x0 + x1) * 0.5) + b * ((y0 + y1) * 0.5), u: a * half(x0, x1), v: b * half(y0, y1) }
}

/// The part of a rectangle from `lo` to `hi`, each between -1 and 1.
fn part(p: Pane, lo: (f32, f32), hi: (f32, f32)) -> Pane {
    Pane { c: p.at((lo.0 + hi.0) * 0.5, (lo.1 + hi.1) * 0.5), u: p.u * ((hi.0 - lo.0) * 0.5), v: p.v * ((hi.1 - lo.1) * 0.5) }
}

/// Up to what stands around a rectangle in its plane: from where one looks,
/// thick walls hide a part of the gaps in them.
fn grown(p: Pane, matter: &Matter) -> Pane {
    const START: f32 = 0.9;
    let n = p.normal();
    let edge = |a: V3, b: V3| {
        let ahead = |k: i32| {
            let at = |t: f32| p.c + a * t + b * (0.28 * k as f32);
            // The plane may be a little askew, and leave the wall on one side.
            let t = [0.0, 2.0].map(|deep| START + way(matter, at(START) + n * deep, a.norm()) / a.len());
            let t = t[0].min(t[1]).max(1.0);
            let gap = |n: V3, far: f32| way(matter, at(0.5 + 0.5 * t), n) > far;
            if t >= 1.0 + HIDDEN || gap(n, THICK) && gap(-n, CLOSE) { t } else { 1.0 }
        };
        let mut to: Vec<f32> = (-3..=3).map(ahead).filter(|t| *t < 1.0 + HIDDEN).collect();
        to.sort_by(f32::total_cmp);
        to.get(to.len() / 2).copied().unwrap_or(1.0)
    };
    part(p, (-edge(-p.u, p.v), -edge(-p.v, p.u)), (edge(p.u, p.v), edge(p.v, p.u)))
}

/// Two in one, if they lie in one plane and hardly anything between them is
/// neither.
fn joined(p: &Pane, q: &Pane) -> Option<Pane> {
    let n = p.u.cross(p.v).norm();
    let size = p.u.len().max(p.v.len()).max(q.u.len()).max(q.v.len());
    let corners = |p: &Pane| [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, y)| p.at(x, y));
    if corners(q).iter().any(|c| (*c - p.c).dot(n).abs() > 0.1 * size + 6.0) {
        return None;
    }
    let (a, b) = (p.u.norm(), p.v.norm());
    let other = around(&corners(q), p.c, a, b);
    let both = around(&[corners(p), corners(q)].concat(), p.c, a, b);
    let shared = |x: V3, r: f32, s: f32| (r + s - (p.c - other.c).dot(x).abs()).clamp(0.0, 2.0 * r.min(s));
    let common = shared(a, p.u.len(), other.u.len()) * shared(b, p.v.len(), other.v.len());
    (both.area() < 1.25 * (p.area() + q.area() - common)).then_some(both)
}

impl Window {
    /// What is seen through `pane`.
    fn new(pane: Pane, looks: &[Look]) -> Window {
        let (mut w, own) = (Window { pane, sky: vec![], blocked: 0.0 }, open(&[pane]));
        for (k, l) in looks.iter().enumerate() {
            for (i, (d, size)) in l.ways.iter().enumerate() {
                match own.first(l.from, *d) {
                    Some(_) if l.dist[i].is_infinite() => w.sky.push((k * W * H + i, size / l.sky)),
                    Some(at) if l.dist[i] < at.t + THICK => w.blocked += size / l.sky,
                    _ => {}
                }
            }
        }
        w
    }

    /// How much of the sky that is, in looks.
    fn shown(&self) -> f32 {
        self.sky.iter().map(|s| s.1).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bokeh::Bokeh;
    use crate::frame::Settings;
    use crate::rush::Rush;
    use em_base::{v3, Xf};
    use em_geo::{shapes, Shape};
    use em_scene::{Camera, Item, Material, Scene};
    use std::sync::Arc;

    fn wall(lo: V3, hi: V3) -> Item {
        let at = v3((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5);
        Item {
            shape: Arc::new(Shape::new(shapes::rounded_box(hi - lo, 0.0, 1))),
            xf: [Xf::translate(at); 2],
            materials: vec![Arc::new(Material::default())],
            id: 1,
            light: None,
            no_shadow: false,
            off_camera: false,
        }
    }

    /// What is found in `walls`, seen from `eye` towards `at`: lowest and
    /// highest corners.
    fn seen(walls: &[Item], eye: V3, at: V3) -> Vec<(V3, V3)> {
        let camera = Camera { xf: [Xf::look_at(eye, at, V3::Y); 2], ..Camera::default() };
        let (scene, set) = (Scene { items: walls.to_vec(), camera, ..Scene::default() }, Settings::default());
        let matter = Matter::new(scene.items.iter(), 0.0, 0.0, &[], |_| false);
        let found = gaps(&matter, &View::new(&scene, &Bokeh::new(&scene, None, set.w), &Rush::default(), &set));
        let ends = |p: &Pane| {
            let r = p.u.map(f32::abs) + p.v.map(f32::abs);
            (p.c - r, p.c + r)
        };
        found.iter().map(ends).collect()
    }

    /// Has something been found as large as the gap from `lo` to `hi` in a
    /// wall, and somewhere within that?
    fn is_there(found: &[(V3, V3)], lo: V3, hi: V3) -> bool {
        let side = |a: f32, l: f32, b: f32, h: f32| if h - l > 31.0 { (a - l).abs() < 12.0 && (b - h).abs() < 12.0 } else { a > l - 8.0 && b < h + 8.0 };
        found.iter().any(|(a, b)| side(a.x, lo.x, b.x, hi.x) && side(a.y, lo.y, b.y, hi.y) && side(a.z, lo.z, b.z, hi.z))
    }

    /// A hall with thick walls, two windows on the left and a hole in the
    /// roof, and a chest that stands in front of one window.
    fn hall() -> [Item; 14] {
        let b = |x0, y0, z0, x1, y1, z1| wall(v3(x0, y0, z0), v3(x1, y1, z1));
        [
            b(-300.0, -20.0, -500.0, 300.0, 0.0, 500.0),
            b(300.0, 0.0, -500.0, 330.0, 300.0, 500.0),
            b(-330.0, 0.0, -530.0, 330.0, 300.0, -500.0),
            b(-330.0, 0.0, 500.0, 330.0, 300.0, 530.0),
            // The left wall: windows from 90 to 220, z -300..-180 and 60..160.
            b(-330.0, 0.0, -500.0, -300.0, 90.0, 500.0),
            b(-330.0, 220.0, -500.0, -300.0, 300.0, 500.0),
            b(-330.0, 90.0, -500.0, -300.0, 220.0, -300.0),
            b(-330.0, 90.0, -180.0, -300.0, 220.0, 60.0),
            b(-330.0, 90.0, 160.0, -300.0, 220.0, 500.0),
            // The roof: a hole over x 50..150, z -100..0.
            b(-330.0, 300.0, -530.0, 50.0, 320.0, 530.0),
            b(150.0, 300.0, -530.0, 330.0, 320.0, 530.0),
            b(50.0, 300.0, -530.0, 150.0, 320.0, -100.0),
            b(50.0, 300.0, 0.0, 150.0, 320.0, 530.0),
            b(-240.0, 0.0, -270.0, -180.0, 130.0, -200.0),
        ]
    }

    fn all_are_found(found: &[(V3, V3)]) {
        assert_eq!(found.len(), 3, "{found:?}");
        let truth = [(v3(-330.0, 90.0, -300.0), v3(-300.0, 220.0, -180.0)), (v3(-330.0, 90.0, 60.0), v3(-300.0, 220.0, 160.0)), (v3(50.0, 300.0, -100.0), v3(150.0, 320.0, 0.0))];
        for (lo, hi) in truth {
            assert!(is_there(found, lo, hi), "{lo:?} to {hi:?} not in {found:?}");
        }
    }

    #[test]
    fn windows_are_found_where_they_are() {
        all_are_found(&seen(&hall(), v3(150.0, 150.0, 400.0), v3(-100.0, 120.0, -300.0)));
    }

    /// The camera stands outside, before a wall that it does not show.
    #[test]
    fn windows_are_found_past_what_is_off_camera() {
        let mut hall = hall();
        hall[3].off_camera = true;
        all_are_found(&seen(&hall, v3(150.0, 150.0, 900.0), v3(-60.0, 120.0, -300.0)));
    }

    /// From there the wall hides most of the window.
    #[test]
    fn a_window_is_found_from_right_below() {
        let found = seen(&hall(), v3(-200.0, 40.0, 110.0), v3(-300.0, 40.0, 110.0));
        assert!(is_there(&found, v3(-330.0, 90.0, 60.0), v3(-300.0, 220.0, 160.0)), "{found:?}");
    }

    /// Most of the picture shows what lies outside.
    #[test]
    fn a_window_that_one_looks_out_of_is_found() {
        let field = wall(v3(-1e5, -60.0, -1e5), v3(-400.0, -20.0, 1e5));
        let walls = [&hall()[..], &[field]].concat();
        for x in [-240.0, -150.0, 0.0] {
            let found = seen(&walls, v3(x, 150.0, 110.0), v3(-300.0, 140.0, 110.0));
            assert!(is_there(&found, v3(-330.0, 90.0, 60.0), v3(-300.0, 220.0, 160.0)), "from {x}: {found:?}");
        }
    }

    #[test]
    fn the_open_has_no_windows() {
        let field = [wall(v3(-1e4, -20.0, -1e4), v3(1e4, 0.0, 1e4)), wall(v3(-100.0, 0.0, -100.0), v3(100.0, 200.0, 100.0))];
        assert!(seen(&field, v3(300.0, 150.0, 400.0), V3::ZERO).is_empty());
    }

    #[test]
    fn eight_wall_rays_match_single_rays_past_panes() {
        let mut items = hall().to_vec();
        // A pane that light goes through across one window.
        let mut pane = wall(v3(-318.0, 90.0, -300.0), v3(-312.0, 220.0, -180.0));
        pane.materials = vec![Arc::new(Material { slots: vec![em_scene::Slot::Clear], ..Material::default() })];
        items.push(pane);
        let matter = Matter::new(items.iter(), 0.0, 0.0, &[], |_| false);
        let o = v3(0.0, 150.0, -240.0);
        let dirs = [
            v3(-1.0, 0.0, 0.0),
            v3(-1.0, 0.1, 0.05).norm(),
            v3(-1.0, -0.5, 0.0).norm(),
            v3(1.0, 0.0, 0.0),
            v3(0.2, 0.8, 0.1).norm(),
            v3(0.0, 1.0, 0.0),
        ];
        let d = V3x8::from_lanes(|l| dirs[l.min(dirs.len() - 1)]);
        let got = wall8(&matter, o, d, Mx8::first(dirs.len()));
        for (l, dir) in dirs.iter().enumerate() {
            let want = super::wall(&matter, o, *dir);
            assert_eq!(got[l].item, want.item, "lane {l}");
            if want.item != Hit::NONE {
                assert!((got[l].t - want.t).abs() < 1e-3, "lane {l}: {} vs {}", got[l].t, want.t);
            }
        }
    }
}
