//! `sow`: countless copies of one thing over the land, a meadow or a forest.
//!
//! The land is divided into square cells that double in size with distance.
//! Neighbouring copies of small things are merged into beds, of which a few
//! different ones are repeated turned and tilted, so memory depends on how
//! many levels of detail there are and not on how far the land goes.

use super::{Conditions, Soil, Viewpoint, Vista, REACH};
use crate::args::Want;
use crate::ast::{Arg, Cmd, Expr, Span, Unit};
use crate::build::{fuse, Builder, Names, Skin};
use crate::error::{err, Result};
use crate::eval::Var;
use crate::group::{Group, Piece};
use crate::place::Place;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_field::Program;
use std::collections::HashMap;
use std::rc::Rc;

/// Parameter a definition may take to stand for this many copies in a row,
/// so that one clump far away can replace a whole patch.
const CROWD: &str = "crowd";
/// Parameter a definition may take to be built from parts this many times
/// larger, and fewer of them.
const COARSE: &str = "coarse";

/// Triangles merged into one bed. Larger beds overlap less at their edges and
/// are faster to trace, but there are several per level to keep in memory.
const BED: f32 = 64_000.0;
/// Copies along the side of a bed at most.
const WIDEST: usize = 32;
/// Different copies, and different beds of them, per level of detail.
const KINDS: u64 = 6;
const BEDS: u64 = 4;
/// Along the edges of patches beds down to an eighth as wide are used.
const HALVINGS: usize = 4;
/// Copies with more triangles than this come in fewer kinds.
const HEAVY: f32 = 20_000.0;
/// Size of the finest parts in pixels at which the next level takes over.
const FINE: f32 = 0.8;
/// Height in pixels below which one copy may stand for several.
const SMALL: f32 = 26.0;
const LEVELS: u32 = 8;

/// A recorded `sow` statement.
pub struct Sown {
    item: Cmd,
    at: Span,
    /// What the statement could see, to build the copies with later.
    scopes: Vec<HashMap<String, Var>>,
    skin: Skin,
    /// Distance between neighbours.
    every: f32,
    /// Share of the places that are taken, over `p`.
    keep: Option<Program>,
    /// Distance from the camera up to which copies are placed.
    far: Option<f32>,
    /// How much they give way to the wind.
    sway: Option<f32>,
    /// How much smaller than usual the smallest copies are.
    vary: f32,
    crowds: bool,
    coarsens: bool,
}

/// One copy or bed in its place.
struct Spot {
    bed: usize,
    xf: Xf,
    id: u64,
}

/// Everything one statement puts on the land for one shot.
pub struct Crop {
    beds: Vec<Rc<Group>>,
    spots: Vec<Spot>,
    sway: f32,
}

/// How one level of detail is laid out.
struct Level {
    /// Distance between copies, copies along the side of the largest bed,
    /// such beds along the side of a cell, side of a cell.
    gap: f32,
    n: usize,
    beds: usize,
    cell: f32,
    /// The different copies, and where they stand in `Crop::beds`. Beds
    /// follow: first the largest, then those half as wide, and so on.
    copies: Vec<Rc<Group>>,
    first: usize,
}

/// Place of copy `i` within bed `kind`: which copy it is and where it stands.
fn within(seed: u64, i: usize, n: usize, gap: f32, vary: f32, upright: bool) -> (u64, Xf) {
    let mut r = Dice(hash::combine64(seed, i as u64));
    let at = |k: usize, j: f32| (k as f32 + j - n as f32 * 0.5) * gap;
    let (x, z) = (at(i % n, r.f()), at(i / n, r.f()));
    let size = 1.0 - vary + (vary + vary.min(0.2)) * r.f();
    let lean = if upright { 0.0 } else { 0.12 * (r.f() - 0.5) };
    let turn = Xf::rotate(V3::Y, r.f() * std::f32::consts::TAU) * Xf::rotate(V3::X, lean);
    (r.next(), Xf::translate(v3(x, 0.0, z)) * turn * Xf::scale(V3::splat(size)))
}

impl Level {
    /// Widths of bed there are, each half of the one before.
    fn halvings(&self) -> usize {
        (self.n.ilog2() as usize).min(HALVINGS)
    }

    /// Where bed number `kind` stands in `Crop::beds` after `half` halvings.
    fn bed(&self, half: usize, kind: usize) -> usize {
        self.first + self.copies.len() + half * BEDS as usize + kind
    }

    /// All copies within a bed, as one shape.
    fn plant(&self, seed: u64, half: usize, kind: usize, vary: f32, upright: bool) -> Group {
        let (key, n) = (hash::combine64(seed, self.bed(half, kind) as u64), self.n >> half);
        let mut g = Group::default();
        for i in 0..n * n {
            let (which, m) = within(key, i, n, self.gap, vary, upright);
            let mut c = (*self.copies[which as usize % self.copies.len()]).clone();
            c.transform(&m);
            g.append(&c, i as u64);
        }
        fuse(g, key)
    }
}

/// Random numbers from a key.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = hash::combine64(self.0, 0x9d1c);
        self.0
    }
    fn f(&mut self) -> f32 {
        hash::unit((self.next() >> 32) as u32)
    }
}

/// Mean size of a triangle, a measure of the finest parts of a thing.
fn fineness(g: &Group) -> (f32, f32) {
    let (mut area, mut n) = (0.0, 0);
    for p in &g.pieces {
        let k = p.xf.mean_scale().powi(2);
        let m = &p.shape.mesh;
        area += (0..m.tri.len()).map(|t| m.face_normal(t, 0.0).len() * 0.5 * k).sum::<f32>();
        n += m.tri.len();
    }
    ((area / n.max(1) as f32).sqrt().max(1e-3), n as f32)
}

/// Boxes around what is in the way of plants as high as `tall`: the trunk of
/// a tree, not its crown, the legs of a table, not what is between them.
fn feet(g: &Group, tall: f32) -> Vec<Aabb> {
    let top = g.bounds().lo.y + tall;
    let mut out = vec![];
    for (p, xf) in g.solids() {
        let m = &p.shape.mesh;
        let around = |t: &[u32; 3]| {
            t.iter().fold(Aabb::EMPTY, |mut b, &i| {
                b.grow(xf.point(m.p[i as usize]));
                b
            })
        };
        let low: Vec<Aabb> = m.tri.iter().map(around).filter(|b| b.lo.y <= top).collect();
        let all = low.iter().fold(Aabb::EMPTY, |a, b| a.union(b)).size();
        part(low, tall.max(all.x.max(all.z) / 16.0), &mut out);
    }
    out
}

/// Cover all of `these` with boxes that are not much wider than `size`, as far
/// as they are smaller themselves.
fn part(these: Vec<Aabb>, size: f32, out: &mut Vec<Aabb>) {
    let whole = these.iter().fold(Aabb::EMPTY, |a, b| a.union(b));
    if whole.is_empty() {
        return;
    }
    let (s, mid) = (whole.size(), whole.center());
    if s.x.max(s.z) > size {
        let (a, b): (Vec<_>, Vec<_>) = these.into_iter().partition(|b| {
            let c = b.center();
            if s.x > s.z { c.x < mid.x } else { c.z < mid.z }
        });
        if !a.is_empty() && !b.is_empty() {
            part(a, size, out);
            return part(b, size, out);
        }
    }
    out.push(whole);
}

/// The largest power of two up to `x`, at least 1.
fn power_below(x: f32) -> usize {
    1 << (x.max(1.0).log2() + 1e-3) as u32
}

impl Builder<'_> {
    /// `sow NAME [settings of it] every 6 where EXPR`.
    pub(super) fn sow(&mut self, c: &Cmd, at: Span, names: &Names) -> Result<(Sown, Place)> {
        let own = [("every", Want::Named), ("where", Want::Field), ("to", Want::Named), ("sway", Want::Named), ("vary", Want::Named)];
        let split = c.args.iter().position(|a| matches!(&a.e, Expr::Name(n) if self.is_object(n)));
        let Some(first) = split else { return err(at, "sow what? for example: sow tuft every 6") };
        // The settings of `sow` may stand before or after the thing sown.
        let (mut mine, mut its) = (c.args[..first].to_vec(), vec![]);
        let mut k = first + 1;
        while k < c.args.len() {
            let hit = matches!(&c.args[k].e, Expr::Name(n) if own.iter().any(|o| o.0 == n));
            let to = if hit { &mut mine } else { &mut its };
            to.extend_from_slice(&c.args[k..(k + 1 + hit as usize).min(c.args.len())]);
            k += 1 + hit as usize;
        }
        let Expr::Name(head) = &c.args[first].e else { unreachable!("found by name") };
        let got = self.arguments("sow", &own.map(|(n, w)| (n.to_string(), w)), false, &mine, names)?;
        let num = |n: &str| got.vals.get(n).and_then(|v| v.num());
        let Some(every) = num("every").filter(|v| *v > 0.0) else { return err(at, "sow needs a spacing: every 6") };
        let keep = match got.fields.get("where") {
            Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
            None => None,
        };
        let takes = |p: &str| self.lib.defs.get(head).is_some_and(|d| d.params.iter().any(|q| q.name == p));
        let sown = Sown {
            every,
            keep,
            far: num("to"),
            sway: num("sway"),
            vary: num("vary").unwrap_or(0.2).clamp(0.0, 0.95),
            crowds: takes(CROWD),
            coarsens: takes(COARSE),
            item: Cmd { head: head.clone(), args: its, body: c.body.clone(), bind: None },
            at,
            scopes: self.env.scopes.clone(),
            skin: self.skin.clone(),
        };
        Ok((sown, got.place))
    }

    /// Copy number `kind` of the sown thing, built from parts `coarse` times
    /// larger and standing for `crowd` copies in a row.
    fn specimen(&mut self, s: &Sown, seed: u64, (coarse, crowd): (f32, f32), kind: u64) -> Result<Rc<Group>> {
        let mut c = s.item.clone();
        for (p, on, v) in [(CROWD, s.crowds, crowd), (COARSE, s.coarsens, coarse)] {
            if on {
                c.args.extend([Expr::Name(p.into()), Expr::Num(v, Unit::None)].map(|e| Arg { e, span: s.at }));
            }
        }
        let scopes = std::mem::replace(&mut self.env.scopes, s.scopes.clone());
        let skin = std::mem::replace(&mut self.skin, s.skin.clone());
        let was = (self.env.seed, self.env.draws);
        (self.env.seed, self.env.draws) = (hash::combine64(seed, kind + 1), 0);
        self.depth += 1;
        let made = self.placed(&c, s.at, None, &Names::new());
        self.depth -= 1;
        (self.env.seed, self.env.draws) = was;
        self.skin = skin;
        self.env.scopes = scopes;
        Ok(Rc::new(fuse(made?.all, kind)))
    }

    pub(super) fn raise_sown(
        &mut self,
        s: &Sown,
        v: &Vista,
        soil: &Soil,
        now: &Conditions,
        out: &mut Group,
    ) -> Result<()> {
        let crop = match self.cache.crops.get(&v.id) {
            Some(c) => c.clone(),
            None => {
                let c = Rc::new(self.plant(s, v, soil, now.view, now.names)?);
                self.cache.crops.insert(v.id, c.clone());
                c
            }
        };
        let t = self.env.clock.t;
        for spot in &crop.spots {
            let mut xf = spot.xf;
            if crop.sway > 0.0 {
                let w = now.wind.lean(xf.o, t, spot.id) * crop.sway;
                xf.y = v3(w.x, 1.0 - 0.4 * w.len2(), w.z) * xf.y.len();
            }
            for p in &crop.beds[spot.bed].pieces {
                let id = hash::combine64(spot.id, p.id);
                out.pieces.push(Piece { xf: xf * p.xf, id, ..p.clone() });
            }
        }
        Ok(())
    }

    /// Decide what grows where, seen from `view`.
    fn plant(&mut self, s: &Sown, v: &Vista, soil: &Soil, view: &Viewpoint, names: &Names) -> Result<Crop> {
        let seed = v.id;
        let first = self.specimen(s, seed, (1.0, 1.0), 0)?;
        let b = first.bounds();
        if b.is_empty() {
            return err(s.at, format!("{} has nothing to sow", s.item.head));
        }
        let tall = b.hi.y.max(b.size().x).max(0.05);
        let (fine, count) = fineness(&first);
        let far = s.far.unwrap_or(4.0 * tall / view.pixel).min(REACH);
        // Where the parts of level `l` have shrunk to a pixel, unless that
        // makes them as large as the thing itself.
        let from = |l: u32| FINE * fine * (l as f32).exp2() / view.pixel;
        let holds = |&l: &u32| from(l) < far && fine * (l as f32).exp2() < 0.4 * tall;
        let top = if s.crowds || s.coarsens { (0..LEVELS).rev().find(holds).unwrap_or(0) } else { 0 };
        // Only what is small in the picture may be replaced by fewer and
        // wider copies.
        let alone = (1..=top).take_while(|&l| tall > SMALL * view.pixel * from(l)).count() as u32;
        let crowd = |l: u32| if s.crowds { (l.saturating_sub(alone) as f32).exp2() } else { 1.0 };
        let upright = tall > 100.0;

        let mut levels: Vec<Level> = vec![];
        let mut kinds = 0;
        for l in 0..=top {
            let n = if count > HEAVY { KINDS / 2 } else { KINDS };
            let copies = (0..n).map(|k| self.specimen(s, seed, ((l as f32).exp2(), crowd(l)), k)).collect::<Result<Vec<_>>>()?;
            let tris = copies.iter().map(|c| fineness(c).1).sum::<f32>() / n as f32;
            let gap = s.every * crowd(l);
            let most = power_below((BED / tris.max(1.0)).sqrt()).min(WIDEST);
            let cell = match levels.first() {
                Some(l0) => l0.cell * (l as f32).exp2(),
                // Cells small enough that detail follows distance closely.
                None => gap * (power_below(from(1) / (5.0 * gap)) * 2).max(most) as f32,
            };
            let n = most.min((cell / gap + 0.5) as usize);
            let lv = Level { gap, n, beds: (cell / (gap * n as f32) + 0.5) as usize, cell, copies, first: kinds };
            kinds = lv.bed(lv.halvings(), 0);
            levels.push(lv);
        }

        let things: Vec<Aabb> = names.values().filter(|n| !n.solid.group.set).flat_map(|n| feet(&n.whole.group, tall)).collect();
        let hit = |x: f32, z: f32, r: f32| {
            things.iter().any(|b| x + r > b.lo.x && x - r < b.hi.x && z + r > b.lo.z && z - r < b.hi.z)
        };
        // Share of the places taken around some points; none under water.
        let keep = |p: &[V3]| {
            let p = soil.on(p);
            let mut k = s.keep.as_ref().map_or(vec![1.0; p.len()], |f| f.eval_points(&p, 0.0));
            k.iter_mut().zip(&p).filter(|(_, p)| p.y < soil.water).for_each(|(k, _)| *k = 0.0);
            k
        };
        let mut spots = vec![];
        let mut stack = vec![];
        let side = levels[top as usize].cell;
        let c = view.middle();
        let reach = (far / side).ceil() as i32;
        let (i0, j0) = ((c.x / side).floor() as i32, (c.z / side).floor() as i32);
        for j in -reach..=reach {
            for i in -reach..=reach {
                stack.push((top, (i + i0) as f32 * side, (j + j0) as f32 * side));
            }
        }
        while let Some((l, x0, z0)) = stack.pop() {
            let lv = &levels[l as usize];
            let half = lv.cell * 0.5;
            let (x, z) = (x0 + half, z0 + half);
            let (y, ..) = soil.lie(x, z, half);
            let p = v3(x, y, z);
            let r = half * 1.5 + tall;
            let near = (view.distance(p) - r).max(0.0);
            // Out of the picture only what throws shadows into it counts.
            let seen = view.sees(p, r + 2.0 * tall);
            if near > far || (!seen && near > 6.0 * tall) {
                continue;
            }
            if l > 0 && near < from(l) {
                let h = half;
                stack.extend([(0.0, 0.0), (h, 0.0), (0.0, h), (h, h)].map(|(a, b)| (l - 1, x0 + a, z0 + b)));
                continue;
            }
            let w = lv.gap * lv.n as f32;
            let mut squares: Vec<(f32, f32, usize)> = (0..lv.beds * lv.beds)
                .map(|k| (x0 + ((k % lv.beds) as f32 + 0.5) * w, z0 + ((k / lv.beds) as f32 + 0.5) * w, 0))
                .collect();
            while let Some((bx, bz, half)) = squares.pop() {
                let n = lv.n >> half;
                let h = lv.gap * n as f32 * 0.5;
                // Thinning out towards the end hides where it is.
                let fade = (2.0 - 2.0 * view.distance(v3(bx, y, bz)) / far).clamp(0.0, 1.0);
                let share = keep(&[(0.0, 0.0), (-h, -h), (h, -h), (-h, h), (h, h)].map(|(a, b)| v3(bx + a, 0.0, bz + b)));
                let (lo, hi) = share.iter().fold((1.0f32, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
                if hi * fade <= 0.0 {
                    continue;
                }
                let near = |v: f32| (v / s.every).round() as i64 as u64;
                let id = hash::combine64(hash::combine64(seed, half as u64), hash::combine64(near(bx), near(bz)));
                let mut dice = Dice(id);
                // Whole beds within patches; at their edges one by one, or
                // from afar by the smallest beds.
                let whole = lo > 0.9 || (l > 0 && half + 1 >= lv.halvings());
                if half < lv.halvings() && whole && !hit(bx, bz, h) {
                    if dice.f() < share[0] * fade {
                        let (y, a, b) = soil.lie(bx, bz, h);
                        let quarter = (dice.next() % 4) as f32 * std::f32::consts::FRAC_PI_2;
                        let tilt = Xf { x: v3(1.0, a, 0.0), y: V3::Y, z: v3(0.0, b, 1.0), o: v3(bx, y, bz) };
                        let bed = lv.bed(half, (dice.next() % BEDS) as usize);
                        spots.push(Spot { bed, xf: tilt * Xf::rotate(V3::Y, quarter), id });
                    }
                    continue;
                }
                if n > 1 {
                    let q = h * 0.5;
                    squares.extend([(-q, -q), (q, -q), (-q, q), (q, q)].map(|(a, b)| (bx + a, bz + b, half + 1)));
                    continue;
                }
                let (which, m) = within(id, 0, 1, lv.gap, s.vary, upright);
                let p = v3(bx + m.o.x, 0.0, bz + m.o.z);
                if dice.f() >= keep(&[p])[0] * fade || hit(p.x, p.z, 0.3 * lv.gap.min(tall)) {
                    continue;
                }
                let (y, a, b) = soil.lie(p.x, p.z, lv.gap * 0.5);
                let (a, b) = if upright { (0.0, 0.0) } else { (a, b) };
                let tilt = Xf { x: v3(1.0, a, 0.0), y: V3::Y, z: v3(0.0, b, 1.0), o: v3(p.x, y, p.z) };
                let bed = lv.first + which as usize % lv.copies.len();
                spots.push(Spot { bed, xf: tilt * Xf { o: V3::ZERO, ..m }, id });
            }
        }
        // Only what found a place is built.
        let mut beds = vec![Rc::new(Group::default()); kinds];
        let mut wanted = vec![false; kinds];
        spots.iter().for_each(|s| wanted[s.bed] = true);
        for lv in &levels {
            for (k, c) in lv.copies.iter().enumerate().filter(|(k, _)| wanted[lv.first + k]) {
                beds[lv.first + k] = c.clone();
            }
            for (half, k) in (0..lv.halvings()).flat_map(|h| (0..BEDS as usize).map(move |k| (h, k))) {
                if wanted[lv.bed(half, k)] {
                    beds[lv.bed(half, k)] = Rc::new(lv.plant(seed, half, k, s.vary, upright));
                }
            }
        }
        let sway = s.sway.unwrap_or(if upright { (100.0f32 / tall).powi(2) } else { 1.0 });
        Ok(Crop { beds, spots, sway })
    }
}
