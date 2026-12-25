//! Repetition: rows, rings, stacks, scatterings and heaps.

use crate::args::{Got, Want};
use crate::ast::{Arg, Cmd, Expr, Span};
use crate::build::{Builder, Names};
use crate::cover::{self, Dent};
use crate::error::{err, Result};
use crate::group::{Group, Solid};
use crate::place::{rest, Place, RELATIONS};
use em_base::{hash, v3, Aabb, Xf, V3};
use std::rc::Rc;

pub const ARRANGE: &[&str] = &["row", "ring", "grid", "stack", "scatter", "pile", "cover"];

/// Copies in a scattering differ, but only in this many ways, so that shapes
/// are shared between them.
const VARIANTS: u64 = 12;

impl Builder<'_> {
    /// `scatter 30 radius 12 blueberry on plate`, or with the thing to repeat
    /// as an indented block. Returns no `Place` when the copies already lie
    /// where they belong.
    pub(crate) fn arrangement(
        &mut self,
        c: &Cmd,
        at: Span,
        support: Option<&Rc<Solid>>,
        names: &Names,
    ) -> Result<(Group, Option<Place>)> {
        // Everything from the repeated object's name on belongs to it, except
        // where the whole arrangement goes.
        let split = c.args.iter().position(|a| matches!(&a.e, Expr::Name(n) if self.is_object(n)));
        let (own, item) = c.args.split_at(split.unwrap_or(c.args.len()));
        let mut own = own.to_vec();
        let inner = match item.split_first() {
            Some((Arg { e: Expr::Name(head), .. }, more)) => {
                let cut = more.iter().position(|a| matches!(&a.e, Expr::Name(n) if n == "at" || RELATIONS.contains(&n.as_str())));
                let (args, place) = more.split_at(cut.unwrap_or(more.len()));
                own.extend_from_slice(place);
                Some(Cmd { head: head.clone(), args: args.to_vec(), body: vec![], bind: None })
            }
            _ => None,
        };
        let mut want: Vec<(String, Want)> =
            ["count", "radius", "spread"].iter().map(|n| (n.to_string(), Want::Value)).collect();
        if c.head == "cover" {
            // How deep each copy presses in, where they go, and whether they
            // follow a plant's spiral.
            want.push(("press".into(), Want::Value));
            want.push(("where".into(), Want::Field));
            want.push(("spiral".into(), Want::Switch));
        }
        let got = self.arguments(&c.head, &want, false, &own, names)?;
        let Got { vals, fields, place, .. } = got;
        let count = vals.get("count").and_then(|v| v.nums()).unwrap_or(vec![1.0]);
        let n = count.iter().product::<f32>().clamp(0.0, 200_000.0) as usize;
        let radius = vals.get("radius").and_then(|v| v.num());

        // One copy, built with its own randomness.
        let copy = |b: &mut Self, i: usize| -> Result<Group> {
            let outer = (b.env.seed, b.env.draws);
            let varied = matches!(c.head.as_str(), "scatter" | "pile" | "stack" | "cover");
            let v = if varied { hash::combine64(outer.0, i as u64) % VARIANTS } else { i as u64 };
            b.env.seed = hash::combine64(outer.0, v + 1);
            b.env.draws = 0;
            b.env.push();
            b.env.set("i", crate::value::Val::k(i as f32), false);
            let mut g = Group::default();
            let made = match &inner {
                Some(cmd) => b.placed(cmd, at, None, names).map(|m| g.append(&m.all, 0)),
                None => {
                    g = b.block(&c.body, None, &mut Names::new());
                    Ok(())
                }
            };
            b.env.pop();
            (b.env.seed, b.env.draws) = outer;
            made.map(|_| g)
        };

        let mut out = Group::default();
        let seed = self.env.seed;
        let mut rnd = {
            let mut k = 0u32;
            move || {
                k += 1;
                hash::unit(hash::combine(hash::combine(seed as u32, (seed >> 32) as u32), k ^ 0x5bd1))
            }
        };
        match c.head.as_str() {
            "row" | "grid" | "ring" => {
                let mut parts = vec![];
                for i in 0..n {
                    parts.push(copy(self, i)?);
                }
                let cell = parts.iter().fold(V3::ZERO, |m, g| m.max(g.bounds().size()));
                let gap = place.gap.unwrap_or(cell.x.min(cell.z) * 0.2);
                let (nx, nz) = match (c.head.as_str(), &count[..]) {
                    ("grid", [a, b, ..]) => (*a as usize, *b as usize),
                    ("grid", _) => ((n as f32).sqrt().ceil() as usize, n.div_ceil((n as f32).sqrt().ceil() as usize)),
                    _ => (n, 1),
                };
                for (i, g) in parts.into_iter().enumerate() {
                    let m = if c.head == "ring" {
                        let r = radius.unwrap_or((cell.x.max(cell.z) + gap) * n as f32 / std::f32::consts::TAU);
                        let a = std::f32::consts::TAU * i as f32 / n as f32;
                        Xf::rotate(V3::Y, a) * Xf::translate(v3(0.0, 0.0, r))
                    } else {
                        let (x, z) = ((i % nx) as f32, (i / nx) as f32);
                        let off = |k: f32, n: usize, s: f32| (k - (n as f32 - 1.0) * 0.5) * (s + gap);
                        Xf::translate(v3(off(x, nx, cell.x), 0.0, off(z, nz, cell.z)))
                    };
                    let mut g = g;
                    g.transform(&m);
                    out.append(&g, i as u64);
                }
            }
            "stack" => {
                // Each copy is laid on the ones below, never quite aligned.
                let spread = vals.get("spread").and_then(|v| v.num());
                let mut below: Option<Rc<Solid>> = None;
                for i in 0..n {
                    let mut g = copy(self, i)?;
                    let w = g.bounds().size();
                    let s = spread.unwrap_or(0.03 * w.x.min(w.z));
                    g.transform(&Xf::rotate(V3::Y, rnd() * std::f32::consts::TAU));
                    let (x, z) = ((rnd() - 0.5) * 2.0 * s, (rnd() - 0.5) * 2.0 * s);
                    let obj = Solid::new(g);
                    let y = below.as_ref().map_or(0.0, |b| rest(&obj, b, x, z));
                    let mut g = obj.group.clone();
                    g.transform(&Xf::translate(v3(x, y, z)));
                    out.append(&g, i as u64);
                    below = Some(Solid::new(g));
                }
            }
            "cover" => {
                let target = match &place.relation {
                    Some((_, Some(t))) => Some(&names[t].solid),
                    _ => support,
                };
                let Some(base) = target else { return err(at, "cover needs something to cover: cover 90 seed on berry") };
                let field = match fields.get("where") {
                    Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
                    None => None,
                };
                let keep = |p: V3| field.as_ref().map_or(1.0, |f| f.eval_points(&[p], 0.0)[0]);
                let mut parts = vec![];
                for i in 0..n {
                    parts.push(copy(self, i)?);
                }
                let reach: Vec<f32> = parts.iter().map(|g| g.bounds().size()).map(|s| 0.25 * (s.x + s.z)).collect();
                let spots = match vals.get("spiral") {
                    Some(_) => cover::spiral(base, n, keep),
                    None => cover::strewn(base, &reach, keep, &mut rnd),
                };
                let depth = vals.get("press").and_then(|v| v.num()).unwrap_or(0.0);
                for (i, (mut g, m)) in parts.into_iter().zip(spots).enumerate() {
                    let Some(m) = m else { continue };
                    if depth > 0.0 {
                        base.dents.borrow_mut().push(Dent { p: m.o, radius: reach[i] * 2.4, depth });
                    }
                    g.transform(&(m * Xf::translate(v3(0.0, -depth, 0.0))));
                    out.append(&g, i as u64);
                }
                return Ok((out, None));
            }
            _ => {
                let target = match &place.relation {
                    Some((_, Some(t))) => Some(names[t].solid.clone()),
                    _ => support.cloned(),
                };
                let mut parts = vec![];
                for i in 0..n {
                    let mut g = copy(self, i)?;
                    g.transform(&Xf::rotate(V3::Y, rnd() * std::f32::consts::TAU));
                    parts.push(Solid::new(g));
                }
                let offset = place.at.clone().unwrap_or_default();
                let spots = if c.head == "pile" {
                    heap(&parts, target.as_deref(), radius, &mut rnd)
                } else {
                    strew(&parts, target.as_deref(), radius, &offset, &mut rnd)
                };
                for (i, (p, m)) in parts.iter().zip(spots).enumerate() {
                    let Some(m) = m else { continue };
                    let mut g = p.group.clone();
                    g.transform(&m);
                    out.append(&g, i as u64);
                }
                return Ok((out, target.is_none().then_some(place)));
            }
        }
        Ok((out, Some(Place { gap: None, ..place })))
    }
}

/// Random spots without overlap, each copy lowered onto the surface.
fn strew(
    parts: &[Rc<Solid>],
    base: Option<&Solid>,
    radius: Option<f32>,
    offset: &[f32],
    rnd: &mut impl FnMut() -> f32,
) -> Vec<Option<Xf>> {
    let b = base.map_or(Aabb::EMPTY, |b| b.bounds);
    let area: f32 = parts.iter().map(|p| p.bounds.size().x * p.bounds.size().z).sum();
    let (c, half) = if base.is_some() { (b.center(), b.size() * 0.5) } else { (V3::ZERO, V3::splat(area.sqrt())) };
    let (ox, oz) = (offset.first().copied().unwrap_or(0.0), offset.get(1).copied().unwrap_or(0.0));
    let mut placed: Vec<(f32, f32, f32)> = vec![];
    // Buckets keep the overlap test cheap for thousands of copies.
    let largest = parts.iter().map(|p| p.bounds.size().x.max(p.bounds.size().z)).fold(1e-3, f32::max);
    let mut grid: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
    let key = |x: f32, z: f32| ((x / largest).floor() as i32, (z / largest).floor() as i32);
    let taken = base.map(|b| b.taken.borrow().clone()).unwrap_or_default();
    parts
        .iter()
        .map(|p| {
            let s = p.bounds.size();
            let r = s.x.max(s.z) * 0.5;
            for _ in 0..60 {
                let (x, z) = match radius {
                    Some(m) => {
                        let (d, a) = (m * rnd().sqrt(), rnd() * std::f32::consts::TAU);
                        (c.x + ox + d * a.cos(), c.z + oz + d * a.sin())
                    }
                    None => (c.x + (rnd() * 2.0 - 1.0) * half.x, c.z + (rnd() * 2.0 - 1.0) * half.z),
                };
                let (kx, kz) = key(x, z);
                let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (kx + i, kz + j)));
                let hit = near.filter_map(|k| grid.get(&k)).flatten().any(|&i| {
                    let (px, pz, pr) = placed[i];
                    (px - x).hypot(pz - z) < (pr + r) * 0.92
                });
                let occupied = taken.iter().any(|t| {
                    x + r > t.lo.x && x - r < t.hi.x && z + r > t.lo.z && z - r < t.hi.z
                });
                if hit || occupied {
                    continue;
                }
                let y = match base {
                    Some(b) if b.top_at(x, z).is_none() => continue,
                    Some(b) => rest(p, b, x, z),
                    None => 0.0,
                };
                grid.entry((kx, kz)).or_default().push(placed.len());
                placed.push((x, z, r));
                return Some(Xf::translate(v3(x, y, z)));
            }
            None
        })
        .collect()
}

/// Round things dropped together: spheres relaxed against each other and the
/// surface below until they are at rest.
fn heap(parts: &[Rc<Solid>], base: Option<&Solid>, radius: Option<f32>, rnd: &mut impl FnMut() -> f32) -> Vec<Option<Xf>> {
    let r: Vec<f32> = parts.iter().map(|p| p.bounds.size().dot(V3::ONE) / 6.0).collect();
    let top = base.map_or(0.0, |b| b.bounds.hi.y);
    let c = base.map_or(V3::ZERO, |b| b.bounds.center());
    let mean = r.iter().sum::<f32>() / r.len().max(1) as f32;
    let spread = radius.unwrap_or(match base {
        Some(b) => b.bounds.size().x.min(b.bounds.size().z) * 0.3,
        None => mean * (parts.len() as f32).cbrt() * 1.5,
    });
    let mut p: Vec<V3> = (0..parts.len())
        .map(|i| {
            let (d, a) = (spread * rnd().sqrt(), rnd() * std::f32::consts::TAU);
            v3(c.x + d * a.cos(), top + mean * (1.0 + 2.0 * i as f32 / 6.0), c.z + d * a.sin())
        })
        .collect();
    let mut old = p.clone();
    let floor = |x: f32, z: f32| base.map_or(Some(0.0), |b| b.top_at(x, z));
    for step in 0..400 {
        let g = 0.05 * mean;
        for i in 0..p.len() {
            let v = (p[i] - old[i]) * 0.94;
            old[i] = p[i];
            p[i] += v + v3(0.0, -g, 0.0);
        }
        for _ in 0..4 {
            for i in 0..p.len() {
                for j in 0..i {
                    let d = p[i] - p[j];
                    let (l, m) = (d.len(), r[i] + r[j]);
                    if l < m {
                        let push = if l > 1e-5 { d * ((m - l) * 0.5 / l) } else { v3(0.0, m * 0.5, 0.0) };
                        p[i] += push;
                        p[j] = p[j] - push;
                    }
                }
            }
            for i in 0..p.len() {
                // Sample the surface around the ball for height and slope.
                let e = r[i] * 0.7;
                let mut push = V3::ZERO;
                for (dx, dz) in [(0.0, 0.0), (e, 0.0), (-e, 0.0), (0.0, e), (0.0, -e)] {
                    if let Some(y) = floor(p[i].x + dx, p[i].z + dz) {
                        let foot = p[i].y - (r[i] * r[i] - dx * dx - dz * dz).sqrt();
                        if foot < y {
                            let lift = (y - foot).min(r[i]);
                            let n = v3(-dx, (r[i] * r[i] - dx * dx - dz * dz).sqrt(), -dz) / r[i];
                            push += n * (lift * n.y * 0.6);
                        }
                    }
                }
                p[i] += push;
            }
        }
        if step > 100 && p.iter().zip(&old).all(|(a, b)| (*a - *b).len() < 1e-4 * mean) {
            break;
        }
    }
    parts
        .iter()
        .zip(p)
        .map(|(s, p)| {
            floor(p.x, p.z)?;
            Some(Xf::translate(p) * Xf::rotate(v3(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5).norm(), rnd() * 0.9)
                * Xf::translate(-s.bounds.center()))
        })
        .collect()
}
