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
    /// Exact area-weighted centre, bounding radius, mean normal, and minimum
    /// alignment across the patch's triangles, independent of the sample points.
    center: V3,
    radius: f32,
    normal: V3,
    ahead: f32,
    /// Each stands for the same share of the power, or of the area when
    /// `curves` is non-empty. Neighbours in the row are neighbours in space.
    points: Vec<Point>,
    /// Newton forward-difference curves in `4 * facing` when emission varies
    /// with viewing angle; empty when emission is angle-independent.
    curves: Vec<[V3; 5]>,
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
    /// Shading normal, for evaluating `Input::Facing`.
    ns: V3,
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
        let idx = nth(at, POINTS);
        let q = &patch.points[idx];
        let way = q.p - p;
        let r2 = way.len2().max(1e-8);
        let d = way / r2.sqrt();
        let cos = d.dot(q.n);
        let back = cos > 0.0;
        let (light, area_pdf) = match patch.curves.get(idx) {
            Some(c) => (eval_curve(c, d.dot(q.ns).abs()), 1.0 / patch.area),
            None => (q.light, q.light.luma() / patch.power),
        };
        let pdf = area_pdf * r2 / cos.abs().max(1e-6);
        // Step just off the emitting face so shadow rays to `Goal::Place` cannot
        // intersect the target triangle itself at close range or large coordinates.
        let side = if back { -1.0 } else { 1.0 };
        let aim = way + q.n * (side * offset(q.p));
        let dist = aim.len();
        let d = if dist > 0.0 { aim / dist } else { d };
        let look = Look { d, dist, light, pdf, clears: patch.clears[back as usize] };
        a.back.is_none_or(|b| b == back).then_some(look)
    }

    /// The aspect that a triangle of an item belongs to from its front or
    /// `back`, and the density per area of points there for a surface of
    /// luminance `lum`.
    #[inline(always)]
    pub fn aspect(&self, item: u32, tri: u32, back: bool, lum: f32) -> Option<(u32, f32)> {
        let (first, of) = self.bodies.get(item as usize)?.as_ref()?;
        let patch = self.patches.get(first + of[tri as usize] as usize)?;
        let density = if patch.curves.is_empty() { lum / patch.power } else { 1.0 / patch.area };
        Some((patch.seen[back as usize]?, density))
    }
}

/// Does a material glow? Angle-dependent emitters are admitted when their
/// curve in `facing` fits cleanly, and left to paths otherwise.
fn shines(m: &Material) -> bool {
    m.emits()
}

/// Newton forward-difference coefficients for values at `0, 1/4, 1/2, 3/4, 1`.
fn fit_curve(y: [V3; 5]) -> [V3; 5] {
    let (a1, b1, c1, e1) = (y[1] - y[0], y[2] - y[1], y[3] - y[2], y[4] - y[3]);
    let (a2, b2, c2) = (b1 - a1, c1 - b1, e1 - c1);
    let (a3, b3) = (b2 - a2, c2 - b2);
    [y[0], a1, a2, a3, b3 - a3]
}

/// Evaluate a curve fitted by `fit_curve` at `facing` in `[0, 1]`.
#[inline(always)]
fn eval_curve(c: &[V3; 5], facing: f32) -> V3 {
    let t = facing.clamp(0.0, 1.0) * 4.0;
    let p = c[3] + c[4] * ((t - 3.0) * 0.25);
    let p = c[2] + p * ((t - 2.0) * (1.0 / 3.0));
    let p = c[1] + p * ((t - 1.0) * 0.5);
    (c[0] + p * t).max(V3::ZERO)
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
    let mut samples = lit(matter, &hits);
    let patches = samples
        .chunks_mut(POINTS * TRIES)
        .zip(&groups)
        .enumerate()
        .map(|(k, (tried, g))| Patch::new(matter, item, combine(item ^ lot, k as u32), tried, g, mesh, xf))
        .collect();
    (patches, of)
}

/// One tried point on a patch, with its curve in `facing` when angle-dependent
/// and whether that curve fits the material cleanly.
#[derive(Clone, Copy)]
struct Sampled {
    point: Point,
    curve: Option<[V3; 5]>,
    fits: bool,
}

/// How things are where `hits` lie on them.
fn lit(matter: &Matter, hits: &[Hit]) -> Vec<Sampled> {
    let mut order: Vec<(u32, usize)> = hits.iter().enumerate().map(|(i, h)| (matter.material_at(h), i)).collect();
    order.sort_unstable();
    let mut machine = Machine::default();
    let empty = Point { p: V3::ZERO, n: V3::Y, ns: V3::Y, light: V3::ZERO, solid: 1.0 };
    let mut out = vec![Sampled { point: empty, curve: None, fits: true }; hits.len()];
    for same in order.chunk_by(|a, b| a.0 == b.0).flat_map(|s| s.chunks(GROUP)) {
        let seen = |part: &[(u32, usize)]| {
            let hits = from_fn(|l| &hits[part[l.min(part.len() - 1)].1]);
            // Looked at from outside.
            let ng = matter.world.contact(hits, Fx8::splat(MIDDLE)).ng;
            Faces::new(matter, hits, -ng, Fx8::splat(MIDDLE), Fx8::zero())
        };
        let mut faces: Vec<Faces> = same.chunks(LANES).map(seen).collect();
        let mat = &matter.materials[same[0].0 as usize];
        if !mat.program.reads(Input::Facing) {
            let slots = look_up(matter, &mut machine, mat, &mut faces);
            let slot = |s: Slot, g: usize| slots[s as usize][g];
            for (g, (f, part)) in faces.iter().zip(same.chunks(LANES)).enumerate() {
                let solid = slot(Slot::Opacity, g);
                let light = V3x8::new(slot(Slot::EmitR, g), slot(Slot::EmitG, g), slot(Slot::EmitB, g)) * solid;
                for (l, (_, i)) in part.iter().enumerate() {
                    out[*i].point = Point { p: f.at.p.lane(l), n: f.ng.lane(l), ns: f.at.n.lane(l), light: light.lane(l), solid: solid.lane(l) };
                }
            }
            continue;
        }
        // Fit a degree-4 curve in `facing` on five knots and check it at the
        // four midpoints so discontinuous shaders are left to paths.
        let eval_at = |f: f32, machine: &mut Machine| {
            let mut at: Vec<Faces> = faces.iter().map(|face| face.with_facing(Fx8::splat(f))).collect();
            let slots = look_up(matter, machine, mat, &mut at);
            let slot = |s: Slot, g: usize| slots[s as usize][g];
            (0..faces.len())
                .map(|g| {
                    let solid = slot(Slot::Opacity, g);
                    (V3x8::new(slot(Slot::EmitR, g), slot(Slot::EmitG, g), slot(Slot::EmitB, g)) * solid, solid)
                })
                .collect::<Vec<_>>()
        };
        let knots = [0.0, 0.25, 0.5, 0.75, 1.0].map(|f| eval_at(f, &mut machine));
        let mids = [0.125, 0.375, 0.625, 0.875].map(|f| (f, eval_at(f, &mut machine)));
        for (g, (f, part)) in faces.iter().zip(same.chunks(LANES)).enumerate() {
            for (l, (_, i)) in part.iter().enumerate() {
                let y = from_fn(|k| knots[k][g].0.lane(l));
                let curve = fit_curve(y);
                let peak = y.iter().map(|v| v.max_comp()).fold(0.0f32, f32::max);
                let fits = mids.iter().all(|(fv, vals)| {
                    let err = (eval_curve(&curve, *fv) - vals[g].0.lane(l)).map(f32::abs).max_comp();
                    err <= 1e-3 * peak.max(1e-6)
                });
                // Cosine-weighted mean radiance over the hemisphere (Simpson).
                let light = (y[1] + y[2] + y[3] * 3.0 + y[4]) * (1.0 / 6.0);
                let solid = knots[4][g].1.lane(l);
                out[*i] = Sampled {
                    point: Point { p: f.at.p.lane(l), n: f.ng.lane(l), ns: f.at.n.lane(l), light, solid },
                    curve: Some(curve),
                    fits,
                };
            }
        }
    }
    out
}

impl Patch {
    /// From points tried all over it.
    fn new(matter: &Matter, item: u32, seed: u32, tried: &mut [Sampled], g: &Group, mesh: &em_geo::Mesh, xf: em_base::Xf) -> Patch {
        let area: f32 = g.pieces.iter().map(|p| p.area).sum();
        let (mut c_sum, mut n_sum) = (V3::ZERO, V3::ZERO);
        for p in &g.pieces {
            let [a, b, c] = mesh.corners(p.tri, MIDDLE).map(|v| xf.point(v));
            let tn = (b - a).cross(c - a);
            c_sum += (a + b + c) * (p.area / 3.0);
            n_sum += tn * 0.5;
        }
        let center = c_sum / area.max(1e-20);
        let normal = n_sum / area.max(1e-20);
        let n_unit = if normal.len() > 1e-6 { normal.norm() } else { V3::ZERO };
        let (mut radius, mut ahead) = (0.0f32, 1.0f32);
        for p in &g.pieces {
            let [a, b, c] = mesh.corners(p.tri, MIDDLE).map(|v| xf.point(v));
            for v in [a, b, c] {
                radius = radius.max((v - center).len());
            }
            let tn = (b - a).cross(c - a).norm();
            if n_unit != V3::ZERO {
                ahead = ahead.min(tn.dot(n_unit));
            }
        }
        let ahead = ahead.max(0.0);
        let facing = tried.iter().any(|s| s.curve.is_some());
        if facing && tried.iter().any(|s| !s.fits) {
            return Patch { power: 0.0, area, center, radius, normal, ahead, points: vec![], curves: vec![], clears: [0.0; 2], seen: [None; 2] };
        }
        let sum = tried.iter().map(|s| s.point.light.luma()).sum::<f32>();
        let power = area * sum / tried.len() as f32;
        let mut points = Vec::with_capacity(POINTS);
        let mut curves = Vec::new();
        if power > 0.0 {
            if facing {
                // Pick one uniformly random point from each equal-area stratum
                // of `TRIES` points so area sampling has no stratum offset.
                let mut picked: Vec<Sampled> = tried
                    .chunks_exact(TRIES)
                    .take(POINTS)
                    .enumerate()
                    .map(|(j, c)| c[(combine(seed, j as u32) as usize) % TRIES])
                    .collect();
                sort_by_place(&mut picked);
                curves.reserve(picked.len());
                for s in picked {
                    points.push(s.point);
                    curves.push(s.curve.unwrap_or([s.point.light, V3::ZERO, V3::ZERO, V3::ZERO, V3::ZERO]));
                }
            } else {
                sort_by_place(tried);
                // One of them for every so much light.
                let mut upto = 0.0;
                for s in tried.iter() {
                    upto += s.point.light.luma();
                    while points.len() < POINTS && upto * POINTS as f32 > (points.len() as f32 + 0.5) * sum {
                        points.push(s.point);
                    }
                }
            }
        }
        // Measure self-occlusion at deterministic points independent of
        // `points`, so tree weights never correlate with the NEE samples.
        let clears = if points.is_empty() {
            [0.0; 2]
        } else {
            let mean_solid = tried.iter().map(|s| s.point.solid).sum::<f32>() / tried.len().max(1) as f32;
            let table = Table::new(g.pieces.len(), 1, |i, _| g.pieces[i].area);
            [1.0, -1.0].map(|side| {
                let passes = |k: usize| {
                    let key = combine(item ^ 0x9a55, k as u32);
                    let u = (k as f32 + unit(combine(key, 2))) / POINTS as f32;
                    let at = (table.sample(u, 0.5).0 * g.pieces.len() as f32) as usize;
                    let tri = g.pieces[at.min(g.pieces.len() - 1)].tri;
                    let [va, vb, vc] = mesh.corners(tri, MIDDLE).map(|v| xf.point(v));
                    let (sa, sb) = (unit(combine(key, 3)).sqrt(), unit(combine(key, 4)));
                    let (bu, bv) = (1.0 - sa, sa * sb);
                    let qp = va * (1.0 - bu - bv) + vb * bu + vc * bv;
                    let qn = (vb - va).cross(vc - va).norm();
                    let (z, turn) = (1.0 - 2.0 * unit(combine(key, 0)), TAU * unit(combine(key, 1)));
                    let r = (1.0 - z * z).max(0.0).sqrt();
                    let d = (qn * side + v3(r * turn.cos(), r * turn.sin(), z) * 0.999).norm();
                    let ray = Ray { o: qp + qn * (side * offset(qp)), d, tmin: 0.0, tmax: f32::INFINITY };
                    if matter.world.hit_item(ray, MIDDLE, item).item == Hit::NONE { 1.0 } else { 1.0 - mean_solid }
                };
                (0..POINTS).map(passes).sum::<f32>() / POINTS as f32
            })
        };
        Patch { power, area, center, radius, normal, ahead, points, curves, clears, seen: [None; 2] }
    }

    /// Add the aspects of this patch, which is number `k`, to `all`.
    fn show(&mut self, k: u32, all: &mut Vec<Aspect>) {
        let light = self.points.iter().fold(V3::ZERO, |s, p| s + p.light) / POINTS as f32;
        let (c, n, r, ahead) = (self.center, self.normal, self.radius, self.ahead);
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
fn sort_by_place(points: &mut [Sampled]) {
    let (lo, hi) = points.iter().fold((points[0].point.p, points[0].point.p), |(lo, hi), q| (lo.min(q.point.p), hi.max(q.point.p)));
    let per = 1023.0 / (hi - lo).max_comp().max(1e-6);
    points.sort_by_cached_key(|q| {
        let c = ((q.point.p - lo) * per).to_array().map(|v| v as u32);
        (0..10).fold(0u32, |k, b| k | (c[0] >> b & 1) << (3 * b) | (c[1] >> b & 1) << (3 * b + 1) | (c[2] >> b & 1) << (3 * b + 2))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use em_base::Xf;
    use em_field::Graph;
    use em_geo::{shapes, Shape};
    use std::sync::Arc;

    #[test]
    fn close_points_choose_neighbours() {
        let all: Vec<usize> = (0..64).map(|i| nth(((i % 8) as f32 / 8.0, (i / 8) as f32 / 8.0), 64)).collect();
        let mut sorted = all.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..64).collect::<Vec<_>>());
        // A quarter of the square is a quarter of the row.
        assert!((0..64).filter(|i| i % 8 < 4 && i / 8 < 4).all(|i| all[i] < 16));
    }

    /// A smooth `Input::Facing`-dependent emitter (like a lampshade) is admitted
    /// to `Luminous` with exact radiance and matching area density, while a
    /// discontinuous step shader is rejected and left to paths.
    #[test]
    fn facing_dependent_emitters_match_exact_curve_and_reject_steps() {
        let build = |smooth: bool| {
            let mut g = Graph::new();
            let f = g.input(Input::Facing);
            let e = if smooth {
                let f2 = g.mul(f, f);
                let a = g.k(0.35);
                let b = g.k(0.65);
                let bf2 = g.mul(b, f2);
                let s = g.sum(a, bf2);
                let gain = g.k(300.0);
                g.mul(gain, s)
            } else {
                let half = g.k(0.5);
                let cond = g.sub(f, half);
                let one = g.k(300.0);
                let zero = g.k(0.0);
                g.select(cond, one, zero)
            };
            let m = Arc::new(Material {
                program: g.compile(&[e, e, e]),
                slots: vec![Slot::EmitR, Slot::EmitG, Slot::EmitB],
                ..Material::default()
            });
            let item = Item {
                shape: Arc::new(Shape::new(shapes::plane(20.0, 20.0))),
                xf: [Xf::ID; 2],
                materials: vec![m],
                id: 1,
                light: None,
                no_shadow: false,
                off_camera: false,
            };
            let matter = Matter::new(std::iter::once(&item), 0.0, 0.0, &[], |_| false);
            Luminous::new(&[item], &matter, |_| false, 7)
        };
        let smooth = build(true);
        assert!(!smooth.is_empty(), "smooth facing emitter must be sampled");
        // Density must match `aspect` regardless of viewing-angle luminance.
        let (k, area_pdf) = smooth.aspect(0, 0, false, 1234.0).expect("aspect");
        let look = smooth.sample(k as usize, v3(15.0, 15.0, 0.0), (0.3, 0.7)).expect("sample");
        let f = look.d.dot(V3::Y).abs();
        let expected = 300.0 * (0.35 + 0.65 * f * f);
        assert!((look.light.x - expected).abs() < 1e-2, "got {} expected {expected}", look.light.x);
        let expected_pdf = area_pdf * look.dist * look.dist / look.d.y.abs();
        assert!((look.pdf / expected_pdf - 1.0).abs() < 1e-4, "pdf {} vs {expected_pdf}", look.pdf);

        let step = build(false);
        assert!(step.is_empty(), "discontinuous facing step emitter must be left to paths");
    }
}
