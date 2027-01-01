//! Repetition: rows, rings, stacks, scatterings and heaps.

use crate::args::{Got, Want, MEASURES};
use crate::ast::{Arg, Cmd, Expr, Span};
use crate::build::{Builder, Names, LAST};
use crate::cover::{self, Dent};
use crate::error::{err, Result};
use crate::group::{Group, Solid};
use crate::limits;
use crate::meant::no_such;
use crate::place::{rest, Place, RELATIONS};
use crate::prims;
use crate::sims::solid;
use crate::sizes::{told, Measure};
use crate::traces::{self, TRACES};
use em_base::{hash, v3, Xf, V3};
use std::mem::take;
use std::rc::Rc;

pub const ARRANGE: &[&str] = &["row", "ring", "grid", "stack", "scatter", "pile", "bunch", "cover", TRACES];

/// Switch of `cover`: the copies follow a plant's spiral.
const SPIRAL: &str = "spiral";

/// Copies in a scattering differ, but only in this many ways, so that shapes
/// are shared between them.
const VARIANTS: u64 = 12;
/// In a row one sees two that are alike, so there each is another one, up to
/// so many.
const DIFFERENT: u64 = 100;

/// Behind these stands what there is only one of.
const INTO: &[&str] = &["on", "in", "under", "above", "beside"];

/// A repetition taken apart: its own arguments and what it repeats, unless
/// that follows as an indented block.
pub(crate) struct Many {
    pub own: Vec<Arg>,
    pub item: Option<Cmd>,
}

impl Many {
    /// What to say if nothing of it is solid, for only what is `could` do so.
    pub fn nothing(&self, could: &str) -> String {
        format!("there is nothing of {} that could {could}", self.item.as_ref().map_or("this", |i| &i.head))
    }
}

impl Builder<'_> {
    /// Where in its arguments a repetition names what it repeats. In `pile 12 in
    /// bowl` it does not, that is where the pile goes.
    pub(crate) fn repeated(&self, c: &Cmd) -> Option<usize> {
        let where_to = |i: usize| i > 0 && matches!(&c.args[i - 1].e, Expr::Name(n) if INTO.contains(&n.as_str()));
        (0..c.args.len()).find(|&i| matches!(&c.args[i].e, Expr::Name(n) if self.is_object(n)) && !where_to(i))
    }

    /// The word behind the number, if nothing goes by it.
    fn unheard(&self, own: &[Arg], words: &[&str]) -> Option<String> {
        let known = |n: &str| words.contains(&n) || n == "at" || RELATIONS.contains(&n) || MEASURES.iter().any(|m| m.0 == n);
        let word = own.windows(2).find_map(|w| match (&w[0].e, &w[1].e) {
            (Expr::Num(..), Expr::Name(n)) if !known(n) => Some(n),
            _ => None,
        })?;
        let things = self.lib.defs.keys().chain(prims::all().map(|p| p.name));
        Some(format!(" {};", no_such("object", word, things)))
    }

    /// Whether the block under a repetition stands on the whole of it, as
    /// butter does on `stack 4 pancake`. Else it is what is repeated, or
    /// stands on each copy: `row 3 plate`.
    pub(crate) fn heaped(&self, c: &Cmd) -> bool {
        matches!(c.head.as_str(), "stack" | "pile") && self.repeated(c).is_some()
    }

    /// What stands before the repeated object is about the arrangement, what
    /// follows it about each copy: `row 5 turn 30 chair` is a slanting row,
    /// `row 5 chair turn 30` one of slanting chairs. Where the whole goes and
    /// the settings in `words` may stand anywhere.
    pub(crate) fn many(&self, c: &Cmd, words: &[&str], at: Span, names: &Names) -> Result<Many> {
        let (own, item) = c.args.split_at(self.repeated(c).unwrap_or(c.args.len()));
        let mut own = own.to_vec();
        let Some((Arg { e: Expr::Name(head), .. }, more)) = item.split_first() else {
            if !c.body.is_empty() {
                return Ok(Many { own, item: None });
            }
            let stuff = own.iter().find_map(|a| if let Expr::Name(n) = &a.e { self.lib.mats.contains_key(n).then_some(n) } else { None });
            let but = stuff.map(|n| format!(" {n} is a material;")).or_else(|| self.unheard(&own, words)).unwrap_or_default();
            return err(at, format!("{0} of what?{but} the thing is named behind the number: {0} 9 orange", c.head));
        };
        // A word that the thing has a setting for is about that, as elsewhere.
        let sets = |n: &str| self.asks(head, n) || prims::find(head).is_some_and(|p| p.params.iter().any(|q| q.0 == n));
        let own_word = |n: &str| sets(n) || n == "radius" && sets("r");
        let (mut args, mut placed) = (vec![], false);
        let mut more = more.iter().peekable();
        while let Some(a) = more.next() {
            let n = if let Expr::Name(n) = &a.e { n.as_str() } else { "" };
            let relation = RELATIONS.contains(&n);
            placed |= relation || n == "at";
            // Behind the place, a radius is that of the whole.
            if !(relation || n == "at" || words.contains(&n) && !own_word(n) || placed && n == "radius") {
                args.push(a.clone());
                continue;
            }
            own.push(a.clone());
            let named = |a: &&Arg| matches!(&a.e, Expr::Name(o) if names.contains_key(o) || INTO.contains(&n));
            own.extend(more.next_if(|a| if relation { named(a) } else { n != SPIRAL }).cloned());
        }
        let body = if self.heaped(c) { vec![] } else { c.body.clone() };
        Ok(Many { own, item: Some(Cmd { head: head.clone(), args, body, bind: None }) })
    }

    /// All `n` copies of what `c` repeats.
    pub(crate) fn copies(&mut self, many: &Many, c: &Cmd, n: usize, varied: bool, at: Span) -> Result<Vec<Group>> {
        let before = self.busy;
        let mut all = Vec::with_capacity(n);
        for i in 0..n {
            all.push(self.copy(many, c, i, varied, at)?);
            if i == 0 {
                self.foresee(before, n, at, |b, i| drop(b.copy(many, c, i, varied, at)))?;
            }
        }
        Ok(all)
    }

    /// Copy number `i`, built with its own randomness.
    fn copy(&mut self, many: &Many, c: &Cmd, i: usize, varied: bool, at: Span) -> Result<Group> {
        let outer = (self.env.seed, self.env.draws);
        let v = if varied { hash::combine64(outer.0, i as u64) % VARIANTS } else { i as u64 % DIFFERENT };
        self.env.seed = hash::combine64(outer.0, v + 1);
        self.env.draws = 0;
        self.env.push();
        self.env.set("i", crate::value::Val::k(i as f32), false);
        let mut g = Group::default();
        let made = match &many.item {
            Some(cmd) => {
                // It does not look for a place of its own.
                self.depth += 1;
                let made = self.placed(cmd, at, None, &Names::new());
                self.depth -= 1;
                made.map(|m| g.append(&m.all, 0))
            }
            None => {
                g = self.block(&c.body, None, &mut Names::new());
                Ok(())
            }
        };
        self.env.pop();
        (self.env.seed, self.env.draws) = outer;
        made.map(|_| g)
    }

    /// How many `head` makes, of which there can be so many at `most`. Those
    /// who ask for more are told, what the library is made of gives way.
    pub(crate) fn counted(&self, head: &str, n: f32, most: usize, at: Span) -> Result<usize> {
        if self.is_authors() && n > most as f32 {
            return err(at, format!("{head} {}: {most} at most", told(n)));
        }
        Ok(n.clamp(0.0, most as f32) as usize)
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
        let mut words = vec!["gap", "spread", "press", "where", SPIRAL];
        if matches!(c.head.as_str(), "scatter" | "ring" | "pile" | TRACES) {
            words.push("radius");
        }
        let many = self.many(c, &words, at, names)?;
        // `grid 4x3` counts both ways.
        let mut want: Vec<(String, Want)> =
            [("count", Want::Value), ("radius", Want::Number), ("spread", Want::Number)].map(|(n, w)| (n.to_string(), w)).into();
        if c.head == "cover" {
            // How deep each copy presses in and how wide a dent it leaves, and
            // where they go.
            want.push(("press".into(), Want::Size(2)));
            want.push(("where".into(), Want::Field));
            want.push((SPIRAL.into(), Want::Switch));
        }
        let mut got = self.arguments(&c.head, &want, false, &many.own, names)?;
        if self.is_authors() {
            ["count", "radius", "spread", "press"].iter().try_for_each(|n| got.check(n, Measure::Share, None))?;
        }
        let own = Got { vals: take(&mut got.vals), fields: take(&mut got.fields), place: take(&mut got.place), ..Got::default() };
        // `row 3 red cup`: what is said of all of them goes for each.
        self.dressed(&c.head, &got, |b| b.arranged(many, own, c, at, support, names))
    }

    fn arranged(
        &mut self,
        many: Many,
        own: Got,
        c: &Cmd,
        at: Span,
        support: Option<&Rc<Solid>>,
        names: &Names,
    ) -> Result<(Group, Option<Place>)> {
        let Got { vals, fields, mut place, .. } = own;
        let count = vals.get("count").and_then(|v| v.nums()).unwrap_or(vec![1.0]);
        if c.head == "grid" && count.len() > 2 {
            return err(at, "a grid counts to the right and to the back, as in: grid 4x3; what goes upwards is a stack");
        }
        let most = match c.head.as_str() {
            "pile" | "bunch" => limits::LOOSE,
            "stack" => limits::STACKED,
            _ => limits::THINGS,
        };
        let n = self.counted(&c.head, count.iter().product(), most, at)?;
        let radius = vals.get("radius").and_then(|v| v.num());
        let varied = matches!(c.head.as_str(), "scatter" | "pile" | "stack" | "cover" | TRACES);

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
                let parts = self.copies(&many, c, n, varied, at)?;
                let cell = parts.iter().fold(V3::ZERO, |m, g| m.max(g.bounds().size()));
                let gap = place.gap.unwrap_or(V3::splat(cell.x.min(cell.z) * 0.2));
                // Of none, or of half a one, there is still a line to stand in.
                let line = |k: f32| (k as usize).max(1);
                let (nx, nz) = match (c.head.as_str(), &count[..]) {
                    ("grid", [a, b]) => (line(*a), line(*b)),
                    ("grid", _) => (line((n as f32).sqrt().ceil()), n.div_ceil(line((n as f32).sqrt().ceil()))),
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
                    out.repeat(&g, i);
                }
            }
            "stack" => {
                // Each copy is laid on the ones below, never quite aligned.
                let spread = vals.get("spread").and_then(|v| v.num());
                let mut below: Option<Rc<Solid>> = None;
                for (i, mut g) in self.copies(&many, c, n, varied, at)?.into_iter().enumerate() {
                    let w = g.bounds().size();
                    let s = spread.unwrap_or(0.03 * w.x.min(w.z));
                    g.transform(&Xf::rotate(V3::Y, rnd() * std::f32::consts::TAU));
                    let (x, z) = ((rnd() - 0.5) * 2.0 * s, (rnd() - 0.5) * 2.0 * s);
                    let obj = Solid::new(g);
                    let y = below.as_ref().map_or(0.0, |b| rest(&obj, b, x, z, 0.0));
                    let mut g = obj.group.clone();
                    g.transform(&Xf::translate(v3(x, y, z)));
                    out.repeat(&g, i);
                    below = Some(Solid::new(g));
                }
            }
            "bunch" => return self.bunch(many, c, at, n, place, support, names, &mut rnd),
            TRACES => {
                let Some(base) = bearer(&place, support, names) else { return err(at, "traces lie on something: traces 30 breadcrumb on top") };
                if self.unused() {
                    return Ok((out, None));
                }
                if self.cache.check && !self.is_authors() {
                    return lies(&place, &c.head, at).map(|_| (out, None));
                }
                let parts = self.copies(&many, c, n, varied, at)?;
                out = traces::left_on(base, parts, radius, place.at.as_ref().map(|_| place.spot()), &mut rnd);
                return lies(&place, &c.head, at).map(|_| (out, None));
            }
            "cover" => {
                let Some(base) = bearer(&place, support, names) else { return err(at, "cover needs something to cover: cover 90 seed on berry") };
                let field = match fields.get("where") {
                    Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
                    None => None,
                };
                let keep = |p: V3| field.as_ref().map_or(1.0, |f| f.eval_points(&[p], 0.0)[0]);
                // Copies change with what they sit on.
                self.env.timed |= names.is_timed(base);
                let parts = self.copies(&many, c, n, varied, at)?;
                // Room each copy keeps for itself; a negative `gap` crowds them.
                let gap = place.gap.map_or(0.0, |g| 0.5 * g.x);
                let reach = |g: &Group| 0.25 * (g.bounds().size().x + g.bounds().size().z) + gap;
                let reach: Vec<f32> = parts.iter().map(reach).collect();
                let spots = match vals.get(SPIRAL) {
                    Some(_) => cover::spiral(base, n, keep, &mut rnd),
                    None if self.env.timed => {
                        let keep = |p: &[V3]| field.as_ref().map_or(vec![1.0; p.len()], |f| f.eval_points(p, 0.0));
                        cover::rooted(base, &reach, keep, seed)
                    }
                    None => cover::strewn(base, &reach, keep, &mut rnd),
                };
                let press = vals.get("press").and_then(|v| v.nums()).unwrap_or_default();
                let depth = press.first().copied().unwrap_or(0.0);
                for (i, (mut g, m)) in parts.into_iter().zip(spots).enumerate() {
                    let Some(m) = m else { continue };
                    if depth > 0.0 {
                        let radius = press.get(1).copied().unwrap_or(2.4 * reach[i]);
                        base.dents.borrow_mut().push(Dent { p: m.o, radius, depth });
                    }
                    g.transform(&(m * Xf::translate(v3(0.0, -depth, 0.0))));
                    out.repeat(&g, i);
                }
                if place.at.is_some() {
                    return err(at, "a cover goes all around; where EXPR(p) keeps it to one side");
                }
                return lies(&place, &c.head, at).map(|_| (out, None));
            }
            _ => {
                let turned = |mut g: Group| {
                    g.transform(&Xf::rotate(V3::Y, rnd() * std::f32::consts::TAU));
                    Solid::new(g)
                };
                let parts: Vec<Rc<Solid>> = self.copies(&many, c, n, varied, at)?.into_iter().map(turned).collect();
                let on = |w: &str| matches!(w, "on" | "in");
                let target = match &place.relation {
                    Some((w, Some(t))) if on(w) => Some(names[t].solid.top()),
                    // Next to something it is laid out by itself.
                    Some((w, _)) if !on(w) => None,
                    _ if support.is_some() => support.cloned(),
                    _ => {
                        let each = parts.iter().fold(V3::ZERO, |m, p| m.max(p.bounds.size()));
                        self.table_under(each, &mut place, names)
                    }
                };
                let heap = c.head == "pile";
                if heap && parts.iter().any(|p| solid(&p.group).is_empty()) {
                    return match many.item {
                        None if !self.errors.is_empty() => Ok((out, None)),
                        _ => err(at, many.nothing("lie on a heap")),
                    };
                }
                // On a level place a heap is a thing like any other and goes
                // where there is room.
                let spread = heap.then(|| heaped(&parts, radius));
                let target = target.filter(|b| !spread.is_some_and(|r| level(b, place.spot(), r)));
                if heap {
                    self.busy = self.busy.and(n, 0).fitting(at)?;
                }
                let spots = match &target {
                    _ if heap => self.heap(&parts, target.as_ref(), radius, place.spot(), names),
                    Some(b) => {
                        // Around a point they lie close together, else all
                        // over the surface.
                        let radius = radius.or(place.at.as_ref().map(|_| 0.9 * area(&parts).sqrt()));
                        let around = radius.map(|r| (r, place.spot()));
                        strew(&parts, Some(b), around, place.gap, &mut rnd)
                    }
                    None => strew(&parts, None, radius.map(|r| (r, (0.0, 0.0))), place.gap, &mut rnd),
                };
                for (i, (p, m)) in parts.iter().zip(spots).enumerate() {
                    let Some(m) = m else { continue };
                    let mut g = p.group.clone();
                    g.transform(&m);
                    out.repeat(&g, i);
                }
                return match target {
                    Some(_) => lies(&place, &c.head, at).map(|_| (out, None)),
                    None => Ok((out, Some(Place { gap: place.gap.filter(|_| heap), ..place }))),
                };
            }
        }
        Ok((out, Some(Place { gap: None, ..place })))
    }
}

/// What copies are laid on one by one: what the statement names, what it is
/// indented under, or else the thing before it.
fn bearer<'n>(place: &Place, support: Option<&'n Rc<Solid>>, names: &'n Names) -> Option<&'n Rc<Solid>> {
    match &place.relation {
        Some((_, Some(t))) => Some(&names[t].solid),
        _ => support.or(names.get(LAST).map(|n| &n.solid)),
    }
}

/// Copies that lie on something one by one can no longer be turned or sized as
/// a whole.
fn lies(place: &Place, head: &str, at: Span) -> Result<()> {
    match place.posture().find(|w| *w != "gap") {
        Some(w) => err(at, format!("{w} stands before the object and is about the whole {head}, which already lies on something; behind the object it changes every copy")),
        None => Ok(()),
    }
}

/// How far a heap of `parts` reaches out from its middle.
fn heaped(parts: &[Rc<Solid>], radius: Option<f32>) -> f32 {
    let size = parts.iter().map(|p| p.bounds.size().max_comp()).fold(0.0, f32::max);
    radius.unwrap_or(0.5 * size * (parts.len() as f32).cbrt()) + 0.5 * size
}

/// Is `base` flat all around the spot?
fn level(base: &Solid, (dx, dz): (f32, f32), reach: f32) -> bool {
    let m = base.middle();
    let top = |k: usize| {
        let a = k as f32 * 2.399_963;
        let r = reach * (k as f32 / 16.0).sqrt();
        base.top_at(m.x + dx + r * a.cos(), m.z + dz + r * a.sin())
    };
    let Some(y) = top(0) else { return false };
    (1..=16).all(|k| top(k).is_some_and(|v| (v - y).abs() < 0.02))
}

/// Room that things need when they lie side by side.
fn area(parts: &[Rc<Solid>]) -> f32 {
    parts.iter().map(|p| p.bounds.size().x * p.bounds.size().z).sum()
}

/// Random spots without overlap, each copy lowered onto the surface: within a
/// radius around a spot, or anywhere.
fn strew(
    parts: &[Rc<Solid>],
    base: Option<&Solid>,
    around: Option<(f32, (f32, f32))>,
    gap: Option<V3>,
    rnd: &mut impl FnMut() -> f32,
) -> Vec<Option<Xf>> {
    let gap = gap.map_or(0.0, |g| g.x);
    let (c, half) = match base {
        Some(b) if around.is_some() => (b.middle(), V3::ZERO),
        Some(b) => (b.bounds.center(), b.bounds.size() * 0.5),
        None => (V3::ZERO, V3::splat(area(parts).sqrt())),
    };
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
            // The last tries are for what is too small to be stood on well.
            let last = if around.is_some() { 120 } else { 40 };
            for attempt in 0..last + 20 {
                // Where something else fills the circle, they lie around that.
                let wider = if around.is_some() && (10..=last).contains(&attempt) { 0.015 * (attempt - 10) as f32 } else { 0.0 };
                let (x, z) = match around {
                    Some((m, (ox, oz))) => {
                        let m = m * (1.0 + wider);
                        let (d, a) = (m * rnd().sqrt(), rnd() * std::f32::consts::TAU);
                        (c.x + ox + d * a.cos(), c.z + oz + d * a.sin())
                    }
                    None => (c.x + (rnd() * 2.0 - 1.0) * half.x, c.z + (rnd() * 2.0 - 1.0) * half.z),
                };
                let (kx, kz) = key(x, z);
                let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (kx + i, kz + j)));
                let hit = near.filter_map(|k| grid.get(&k)).flatten().any(|&i| {
                    let (px, pz, pr) = placed[i];
                    (px - x).hypot(pz - z) < (pr + r) * 0.92 + gap
                });
                let occupied = taken.iter().any(|t| {
                    x + r > t.lo.x && x - r < t.hi.x && z + r > t.lo.z && z - r < t.hi.z
                });
                if hit || occupied {
                    continue;
                }
                // Nothing stays at an edge it would roll or tip over, and nobody lays it
                // where a part of it is in the air unless that was asked for.
                let steady = |b: &Solid, top: f32| {
                    let k = if wider > 0.0 { 0.9 } else { 0.6 };
                    let near = [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].map(|(i, j)| b.top_at(x + k * i, z + k * j));
                    attempt > last || near.into_iter().all(|y| y.is_some_and(|y| (y - top).abs() < 0.4 * r))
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
