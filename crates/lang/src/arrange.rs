//! Repetition: rows, rings, stacks, scatterings, heaps and showers.

use crate::args::{Got, Want};
use crate::ast::{Arg, Cmd, Expr, Span};
use crate::build::{Builder, Names, LAST};
use crate::cover::{self, Dent};
use crate::error::{err, Result};
use crate::group::{Group, Solid};
use crate::place::{rest, Place, RELATIONS};
use em_base::{hash, v3, Aabb, Xf, V3};
use std::rc::Rc;

pub const ARRANGE: &[&str] = &["row", "ring", "grid", "stack", "scatter", "pile", "cover", "drop", "pour"];

/// Switch of `cover`: the copies follow a plant's spiral.
const SPIRAL: &str = "spiral";

/// Copies in a scattering differ, but only in this many ways, so that shapes
/// are shared between them.
const VARIANTS: u64 = 12;

/// A repetition taken apart: its own arguments and what it repeats, unless
/// that follows as an indented block.
pub(crate) struct Many {
    pub own: Vec<Arg>,
    item: Option<Cmd>,
}

impl Builder<'_> {
    /// What stands before the repeated object is about the arrangement, what
    /// follows it about each copy: `row 5 turn 30 chair` is a slanting row,
    /// `row 5 chair turn 30` one of slanting chairs. Where the whole goes and
    /// the settings in `words` may stand anywhere.
    pub(crate) fn many(&self, c: &Cmd, words: &[&str], names: &Names) -> Many {
        let split = c.args.iter().position(|a| matches!(&a.e, Expr::Name(n) if self.is_object(n)));
        let (own, item) = c.args.split_at(split.unwrap_or(c.args.len()));
        let mut own = own.to_vec();
        let Some((Arg { e: Expr::Name(head), .. }, more)) = item.split_first() else { return Many { own, item: None } };
        let (mut args, mut placed) = (vec![], false);
        let mut more = more.iter().peekable();
        while let Some(a) = more.next() {
            let n = if let Expr::Name(n) = &a.e { n.as_str() } else { "" };
            let relation = RELATIONS.contains(&n);
            placed |= relation || n == "at";
            // Behind the place, a radius is that of the whole.
            if !(relation || n == "at" || words.contains(&n) || placed && n == "radius") {
                args.push(a.clone());
                continue;
            }
            own.push(a.clone());
            let named = |a: &&Arg| matches!(&a.e, Expr::Name(o) if names.contains_key(o) || matches!(n, "on" | "in" | "under" | "above" | "beside"));
            own.extend(more.next_if(|a| if relation { named(a) } else { n != SPIRAL }).cloned());
        }
        Many { own, item: Some(Cmd { head: head.clone(), args, body: vec![], bind: None }) }
    }

    /// Copy number `i` of what `c` repeats, built with its own randomness.
    pub(crate) fn copy(&mut self, many: &Many, c: &Cmd, i: usize, varied: bool, at: Span) -> Result<Group> {
        let outer = (self.env.seed, self.env.draws);
        let v = if varied { hash::combine64(outer.0, i as u64) % VARIANTS } else { i as u64 };
        self.env.seed = hash::combine64(outer.0, v + 1);
        self.env.draws = 0;
        self.env.push();
        self.env.set("i", crate::value::Val::k(i as f32), false);
        let mut g = Group::default();
        let made = match &many.item {
            Some(cmd) => self.placed(cmd, at, None, &Names::new()).map(|m| g.append(&m.all, 0)),
            None => {
                g = self.block(&c.body, None, &mut Names::new());
                Ok(())
            }
        };
        self.env.pop();
        (self.env.seed, self.env.draws) = outer;
        made.map(|_| g)
    }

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
        if c.head == "drop" {
            return Ok((self.dropped(c, at, support, names)?, None));
        }
        if c.head == "pour" {
            return Ok((self.poured(c, at, support, names)?, None));
        }
        let many = self.many(c, &["gap", "spread", "press", "where", SPIRAL], names);
        let mut want: Vec<(String, Want)> =
            ["count", "radius", "spread"].iter().map(|n| (n.to_string(), Want::Value)).collect();
        if c.head == "cover" {
            // How deep each copy presses in, and where they go.
            want.push(("press".into(), Want::Value));
            want.push(("where".into(), Want::Field));
            want.push((SPIRAL.into(), Want::Switch));
        }
        let got = self.arguments(&c.head, &want, false, &many.own, names)?;
        let Got { vals, fields, place, .. } = got;
        let count = vals.get("count").and_then(|v| v.nums()).unwrap_or(vec![1.0]);
        let n = count.iter().product::<f32>().clamp(0.0, 200_000.0) as usize;
        let radius = vals.get("radius").and_then(|v| v.num());
        let varied = matches!(c.head.as_str(), "scatter" | "pile" | "stack" | "cover");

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
                    parts.push(self.copy(&many, c, i, varied, at)?);
                }
                let cell = parts.iter().fold(V3::ZERO, |m, g| m.max(g.bounds().size()));
                let gap = place.gap.unwrap_or(V3::splat(cell.x.min(cell.z) * 0.2));
                let (nx, nz) = match (c.head.as_str(), &count[..]) {
                    ("grid", [a, b, ..]) => (*a as usize, *b as usize),
                    ("grid", _) => ((n as f32).sqrt().ceil() as usize, n.div_ceil((n as f32).sqrt().ceil() as usize)),
                    _ => (n, 1),
                };
                for (i, g) in parts.into_iter().enumerate() {
                    let m = if c.head == "ring" {
                        let r = radius.unwrap_or((cell.x.max(cell.z) + gap.x) * n as f32 / std::f32::consts::TAU);
                        let a = std::f32::consts::TAU * i as f32 / n as f32;
                        Xf::rotate(V3::Y, a) * Xf::translate(v3(0.0, 0.0, r))
                    } else {
                        let (x, z) = ((i % nx) as f32, (i / nx) as f32);
                        let off = |k: f32, n: usize, step: f32| (k - (n as f32 - 1.0) * 0.5) * step;
                        Xf::translate(v3(off(x, nx, cell.x + gap.x), 0.0, off(z, nz, cell.z + gap.z)))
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
                    let mut g = self.copy(&many, c, i, varied, at)?;
                    let w = g.bounds().size();
                    let s = spread.unwrap_or(0.03 * w.x.min(w.z));
                    g.transform(&Xf::rotate(V3::Y, rnd() * std::f32::consts::TAU));
                    let (x, z) = ((rnd() - 0.5) * 2.0 * s, (rnd() - 0.5) * 2.0 * s);
                    let obj = Solid::new(g);
                    let y = below.as_ref().map_or(0.0, |b| rest(&obj, b, x, z, 0.0));
                    let mut g = obj.group.clone();
                    g.transform(&Xf::translate(v3(x, y, z)));
                    out.append(&g, i as u64);
                    below = Some(Solid::new(g));
                }
            }
            "cover" => {
                let target = match &place.relation {
                    Some((_, Some(t))) => Some(&names[t].solid),
                    _ => support.or(names.get(LAST).map(|n| &n.solid)),
                };
                let Some(base) = target else { return err(at, "cover needs something to cover: cover 90 seed on berry") };
                let field = match fields.get("where") {
                    Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
                    None => None,
                };
                let keep = |p: V3| field.as_ref().map_or(1.0, |f| f.eval_points(&[p], 0.0)[0]);
                let mut parts = vec![];
                for i in 0..n {
                    parts.push(self.copy(&many, c, i, varied, at)?);
                }
                // Room each copy keeps for itself; a negative `gap` crowds them.
                let gap = place.gap.map_or(0.0, |g| 0.5 * g.x);
                let reach = |g: &Group| 0.25 * (g.bounds().size().x + g.bounds().size().z) + gap;
                let reach: Vec<f32> = parts.iter().map(reach).collect();
                let spots = match vals.get(SPIRAL) {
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
                    let mut g = self.copy(&many, c, i, varied, at)?;
                    g.transform(&Xf::rotate(V3::Y, rnd() * std::f32::consts::TAU));
                    parts.push(Solid::new(g));
                }
                let offset = place.at.clone().unwrap_or_default();
                let spots = if c.head == "pile" {
                    self.heap(&parts, target.as_deref(), radius)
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
            for attempt in 0..60 {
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
                // Nothing stays at an edge it would roll or tip over.
                let steady = |b: &Solid, top: f32| {
                    let near = [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].map(|(i, j)| b.top_at(x + 0.6 * i, z + 0.6 * j));
                    attempt > 40 || near.into_iter().all(|y| y.is_some_and(|y| (y - top).abs() < 0.4 * r))
                };
                let y = match base {
                    Some(b) if !b.top_at(x, z).is_some_and(|top| steady(b, top)) => continue,
                    Some(b) => rest(p, b, x, z, 0.0),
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
