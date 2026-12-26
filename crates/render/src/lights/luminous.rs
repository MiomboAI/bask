//! Luminous surfaces: lampshades, screens, embers. What glows without being a
//! lamp lights other things too, and they ask for that light, at points spread
//! by how brightly it glows there. A body counts as many patches, each of which
//! faces one way, so that hardly anyone asks for its far side.

use super::tree::Glow;
use crate::matter::Matter;
use crate::media::offset;
use crate::path::surface::{look_up, Faces};
use crate::path::GROUP;
use crate::table::Table;
use em_base::hash::{combine, unit};
use em_base::{par, v3, Fx8, V3x8, LANES, V3};
use em_field::{Input, Machine};
use em_geo::{Hit, Ray};
use em_scene::{Item, Material, Slot};
use std::array::from_fn;
use std::f32::consts::TAU;

/// Points on every patch, a power of four, and how many are tried for each.
const POINTS: usize = 64;
const TRIES: usize = 4;
/// Patches of a body, and of all bodies unless these are more.
const PER_BODY: usize = 32;
const PATCHES: usize = 512;
/// Patches no wider than this share of their body, that face as nearly one way,
/// are not cut any more.
const NARROW: f32 = 0.1;
/// Length of the mean normal from which on a patch faces one way.
const FLAT: f32 = 0.7;
/// Patches with less than this share of all the light are left to paths that
/// come upon them.
const FAINT: f32 = 1e-4;
/// Shutter time at which bodies are looked at.
const MIDDLE: f32 = 0.5;

/// All that is luminous in a scene.
#[derive(Default)]
pub struct Luminous {
    patches: Vec<Patch>,
    aspects: Vec<Aspect>,
    /// By item, the place of its first patch, and which one from there each
    /// triangle belongs to.
    bodies: Vec<Option<(usize, Vec<u8>)>>,
}

/// A part of a surface that glows, to both sides.
struct Patch {
    /// Luminance times area, cd.
    power: f32,
    area: f32,
    /// Each stands for the same share of the power. Neighbours in the row are
    /// neighbours in space.
    points: Vec<Point>,
    /// Share of the light to the front and to the back that gets past the body
    /// itself, and the aspects from there.
    clears: [f32; 2],
    seen: [Option<u32>; 2],
}

/// A patch from one side, or from both if it is too round to have sides.
struct Aspect {
    patch: u32,
    back: Option<bool>,
    glow: Glow,
}

#[derive(Clone, Copy)]
struct Point {
    p: V3,
    n: V3,
    light: V3,
    /// Share of other light that ends here.
    solid: f32,
}

/// The way from somewhere to such a point.
pub struct Look {
    pub d: V3,
    pub dist: f32,
    pub light: V3,
    /// Solid-angle density.
    pub pdf: f32,
    /// How likely the body itself is not in the way.
    pub clears: f32,
}

impl Luminous {
    /// What glows among `items`, except for those that count as `other` things.
    /// `lot` changes which points stand for them.
    pub fn new(items: &[Item], matter: &Matter, other: impl Fn(usize) -> bool, lot: u32) -> Luminous {
        let counts = |i: &usize| items[*i].light.is_none() && !other(*i) && items[*i].materials.iter().any(|m| shines(m));
        let which: Vec<usize> = (0..items.len()).filter(counts).collect();
        let most = (PATCHES / which.len().max(1)).clamp(1, PER_BODY);
        let mut all = Luminous::default();
        for (&i, (patches, of)) in which.iter().zip(par::map(which.len(), |k| divide(matter, which[k] as u32, most, lot))) {
            all.bodies.resize_with(items.len(), || None);
            all.bodies[i] = Some((all.patches.len(), of));
            all.patches.extend(patches);
        }
        let least = all.patches.iter().map(|p| p.power).sum::<f32>() * FAINT;
        for (k, p) in all.patches.iter_mut().enumerate().filter(|(_, p)| p.power > least) {
            p.show(k as u32, &mut all.aspects);
        }
        all
    }

    pub fn is_empty(&self) -> bool {
        self.aspects.is_empty()
    }

    /// How each aspect looks from some distance.
    pub fn glows(&self) -> impl Iterator<Item = Glow> + '_ {
        self.aspects.iter().map(|a| a.glow)
    }

    /// Look from `p` at a point of aspect `k`.
    pub fn sample(&self, k: usize, p: V3, at: (f32, f32)) -> Option<Look> {
        let a = self.aspects.get(k)?;
        let patch = &self.patches[a.patch as usize];
        let q = &patch.points[nth(at, POINTS)];
        let way = q.p - p;
        let r2 = way.len2().max(1e-8);
        let d = way / r2.sqrt();
        let cos = d.dot(q.n);
        let back = cos > 0.0;
        let pdf = q.light.luma() / patch.power * r2 / cos.abs().max(1e-6);
        let look = Look { d, dist: r2.sqrt(), light: q.light, pdf, clears: patch.clears[back as usize] };
        a.back.is_none_or(|b| b == back).then_some(look)
    }

    /// The aspect that a triangle of an item belongs to from its front or
    /// `back`, and the density per area of points there for each unit of
    /// luminance.
    #[inline(always)]
    pub fn aspect(&self, item: u32, tri: u32, back: bool) -> Option<(u32, f32)> {
        let (first, of) = self.bodies.get(item as usize)?.as_ref()?;
        let patch = self.patches.get(first + of[tri as usize] as usize)?;
        Some((patch.seen[back as usize]?, 1.0 / patch.power))
    }
}

/// Does a material glow, and in the same way from wherever it is seen?
fn shines(m: &Material) -> bool {
    m.emits() && !m.program.reads(Input::Facing)
}

/// One of `n` in a row, chosen by a point of the unit square so that close
/// points choose neighbours: the bits of both coordinates take turns.
fn nth((u, v): (f32, f32), n: usize) -> usize {
    let bits = n.ilog(4);
    let cell = |u: f32| ((u * (1 << bits) as f32) as usize).min((1 << bits) - 1);
    let (x, y) = (cell(u), cell(v));
    (0..bits).fold(0, |i, b| i | (x >> b & 1) << (2 * b) | (y >> b & 1) << (2 * b + 1))
}

/// A triangle that glows.
struct Piece {
    tri: usize,
    area: f32,
    /// Where it is, relative to the size of its body, and what it faces.
    at: [f32; 6],
}

/// Pieces that form a patch.
struct Group {
    pieces: Vec<Piece>,
    /// The way in which they differ most, how much they do, and the middle.
    axis: usize,
    width: f32,
    middle: f32,
}

impl Group {
    fn new(pieces: Vec<Piece>) -> Group {
        let widest = (0..6).map(|k| {
            let (lo, hi) = pieces.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.at[k]), hi.max(p.at[k])));
            (k, hi - lo, (lo + hi) * 0.5)
        });
        let (axis, width, middle) = widest.max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        Group { pieces, axis, width, middle }
    }
}

/// Cut what glows of an item into at most so many patches, and tell which one
/// each of its triangles belongs to.
fn divide(matter: &Matter, item: u32, most: usize, lot: u32) -> (Vec<Patch>, Vec<u8>) {
    let placed = &matter.world.items[item as usize];
    let (mesh, xf) = (&placed.shape.mesh, placed.at(MIDDLE));
    let size = placed.bounds().size().max_comp().max(1e-6);
    let piece = |tri: usize| {
        let [a, b, c] = mesh.corners(tri, MIDDLE).map(|p| xf.point(p));
        let n = (b - a).cross(c - a);
        let (area, m) = (n.len() * 0.5, matter.material(item, mesh.slot_of(tri)));
        let (c, n) = ((a + b + c) / (3.0 * size), n / (4.0 * area.max(1e-20)));
        (area > 0.0 && shines(&matter.materials[m as usize])).then_some(Piece { tri, area, at: [c.x, c.y, c.z, n.x, n.y, n.z] })
    };
    let pieces: Vec<Piece> = (0..mesh.tri.len()).filter_map(piece).collect();
    let mut of = vec![u8::MAX; mesh.tri.len()];
    if pieces.is_empty() {
        return (vec![], of);
    }
    let mut groups = vec![Group::new(pieces)];
    while groups.len() < most {
        let Some(k) = (0..groups.len()).max_by(|&a, &b| groups[a].width.total_cmp(&groups[b].width)) else { break };
        if groups[k].width < NARROW {
            break;
        }
        let g = groups.swap_remove(k);
        let (a, b) = g.pieces.into_iter().partition(|p| p.at[g.axis] < g.middle);
        groups.extend([a, b].map(Group::new));
    }
    let mut hits = vec![];
    for (k, g) in groups.iter().enumerate() {
        g.pieces.iter().for_each(|p| of[p.tri] = k as u8);
        let table = Table::new(g.pieces.len(), 1, |i, _| g.pieces[i].area);
        hits.extend((0..POINTS * TRIES).map(|i| {
            let key = combine(matter.ids[item as usize].to_bits() ^ lot, (k * POINTS * TRIES + i) as u32);
            let u = (i as f32 + unit(combine(key, 0))) / (POINTS * TRIES) as f32;
            let at = (table.sample(u, 0.5).0 * g.pieces.len() as f32) as usize;
            let (a, b) = (unit(combine(key, 1)).sqrt(), unit(combine(key, 2)));
            Hit { t: 0.0, u: 1.0 - a, v: a * b, tri: g.pieces[at.min(g.pieces.len() - 1)].tri as u32, item, ..Hit::MISS }
        }));
    }
    let mut points = lit(matter, &hits);
    let area = |g: &Group| g.pieces.iter().map(|p| p.area).sum();
    let patches = points.chunks_mut(POINTS * TRIES).zip(&groups).map(|(tried, g)| Patch::new(matter, item, tried, area(g))).collect();
    (patches, of)
}

/// How things are where `hits` lie on them.
fn lit(matter: &Matter, hits: &[Hit]) -> Vec<Point> {
    let mut order: Vec<(u32, usize)> = hits.iter().enumerate().map(|(i, h)| (matter.material_at(h), i)).collect();
    order.sort_unstable();
    let mut machine = Machine::default();
    let mut out = vec![Point { p: V3::ZERO, n: V3::Y, light: V3::ZERO, solid: 1.0 }; hits.len()];
    for same in order.chunk_by(|a, b| a.0 == b.0).flat_map(|s| s.chunks(GROUP)) {
        let seen = |part: &[(u32, usize)]| {
            let hits = from_fn(|l| &hits[part[l.min(part.len() - 1)].1]);
            // Looked at from outside.
            let ng = matter.world.contact(hits, Fx8::splat(MIDDLE)).ng;
            Faces::new(matter, hits, -ng, Fx8::splat(MIDDLE), Fx8::zero())
        };
        let mut faces: Vec<Faces> = same.chunks(LANES).map(seen).collect();
        let slots = look_up(matter, &mut machine, &matter.materials[same[0].0 as usize], &mut faces);
        let slot = |s: Slot, g: usize| slots[s as usize][g];
        for (g, (f, part)) in faces.iter().zip(same.chunks(LANES)).enumerate() {
            let solid = slot(Slot::Opacity, g);
            let light = V3x8::new(slot(Slot::EmitR, g), slot(Slot::EmitG, g), slot(Slot::EmitB, g)) * solid;
            for (l, (_, i)) in part.iter().enumerate() {
                out[*i] = Point { p: f.at.p.lane(l), n: f.ng.lane(l), light: light.lane(l), solid: solid.lane(l) };
            }
        }
    }
    out
}

impl Patch {
    /// From points tried all over it.
    fn new(matter: &Matter, item: u32, tried: &mut [Point], area: f32) -> Patch {
        let sum = tried.iter().map(|p| p.light.luma()).sum::<f32>();
        let power = area * sum / tried.len() as f32;
        let mut points = Vec::with_capacity(POINTS);
        if power > 0.0 {
            sort_by_place(tried);
            // One of them for every so much light.
            let mut upto = 0.0;
            for p in tried.iter() {
                upto += p.light.luma();
                while points.len() < POINTS && upto * POINTS as f32 > (points.len() as f32 + 0.5) * sum {
                    points.push(*p);
                }
            }
        }
        let clears = [1.0, -1.0].map(|side| {
            let passes = |(k, q): (usize, &Point)| {
                let key = combine(item ^ 0x9a55, k as u32);
                let (z, turn) = (1.0 - 2.0 * unit(combine(key, 0)), TAU * unit(combine(key, 1)));
                let r = (1.0 - z * z).max(0.0).sqrt();
                let d = (q.n * side + v3(r * turn.cos(), r * turn.sin(), z) * 0.999).norm();
                let ray = Ray { o: q.p + q.n * (side * offset(q.p)), d, tmin: 0.0, tmax: f32::INFINITY };
                if matter.world.hit_item(ray, MIDDLE, item).item == Hit::NONE { 1.0 } else { 1.0 - q.solid }
            };
            points.iter().enumerate().map(passes).sum::<f32>() / POINTS as f32
        });
        Patch { power, area, points, clears, seen: [None; 2] }
    }

    /// Add the aspects of this patch, which is number `k`, to `all`.
    fn show(&mut self, k: u32, all: &mut Vec<Aspect>) {
        let mean = |f: fn(&Point) -> V3| self.points.iter().fold(V3::ZERO, |s, p| s + f(p)) / POINTS as f32;
        let (c, n, light) = (mean(|p| p.p), mean(|p| p.n), mean(|p| p.light));
        let r = self.points.iter().map(|p| (p.p - c).len()).fold(0.0, f32::max);
        let ahead = self.points.iter().map(|p| p.n.dot(n) / n.len().max(1e-6)).fold(1.0, f32::min).max(0.0);
        let mut add = |back: Option<bool>, n: V3, share: f32| {
            let glow = Glow {
                c,
                r,
                far: false,
                n,
                both: false,
                bent: (1.0 - ahead * ahead).sqrt(),
                focus: 0.0,
                power: self.power * share,
                near2: self.area * 0.1,
                tint: light / light.luma().max(1e-20),
            };
            (share > 0.0).then(|| {
                all.push(Aspect { patch: k, back, glow });
                all.len() as u32 - 1
            })
        };
        let [front, back] = self.clears;
        self.seen = if n.len() > FLAT {
            [add(Some(false), n.norm(), front), add(Some(true), -n.norm(), back)]
        } else {
            // Of round things half is out of sight, and the rest is seen at an
            // angle.
            [add(None, V3::ZERO, front.max(back) * 0.25); 2]
        };
    }
}

/// Put neighbours close together.
fn sort_by_place(points: &mut [Point]) {
    let (lo, hi) = points.iter().fold((points[0].p, points[0].p), |(lo, hi), q| (lo.min(q.p), hi.max(q.p)));
    let per = 1023.0 / (hi - lo).max_comp().max(1e-6);
    points.sort_by_cached_key(|q| {
        let c = ((q.p - lo) * per).to_array().map(|v| v as u32);
        (0..10).fold(0u32, |k, b| k | (c[0] >> b & 1) << (3 * b) | (c[1] >> b & 1) << (3 * b + 1) | (c[2] >> b & 1) << (3 * b + 2))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_points_choose_neighbours() {
        let all: Vec<usize> = (0..64).map(|i| nth(((i % 8) as f32 / 8.0, (i / 8) as f32 / 8.0), 64)).collect();
        let mut sorted = all.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..64).collect::<Vec<_>>());
        // A quarter of the square is a quarter of the row.
        assert!((0..64).filter(|i| i % 8 < 4 && i / 8 < 4).all(|i| all[i] < 16));
    }
}
