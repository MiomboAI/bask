//! `sow`: countless copies of one thing over the land, a meadow or a forest.
//!
//! The land is divided into square cells that double in size with distance.
//! Neighbouring copies of small things are merged into beds, of which a few
//! different ones are repeated turned and tilted, so memory depends on how
//! many levels of detail there are and not on how far the land goes.

use super::{Land, Viewpoint, Vista, Wind};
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
/// Different copies, and different beds of them, per level of detail.
const KINDS: u64 = 6;
const BEDS: u64 = 4;
/// Size of the finest parts in pixels at which the next level takes over.
const FINE: f32 = 0.8;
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
    /// Distance between copies, copies along the side of a bed, beds along
    /// the side of a cell, side of a cell.
    gap: f32,
    n: usize,
    beds: usize,
    cell: f32,
    /// The different copies, and where they and the beds made of them stand
    /// in `Crop::beds`.
    copies: Vec<Rc<Group>>,
    single: usize,
    bed: usize,
}

/// Place of copy `i` within bed `kind`: which copy it is and where it stands.
fn within(seed: u64, i: usize, n: usize, gap: f32, upright: bool) -> (u64, Xf) {
    let mut r = Dice(hash::combine64(seed, i as u64));
    let at = |k: usize, j: f32| (k as f32 + j - n as f32 * 0.5) * gap;
    let (x, z) = (at(i % n, r.f()), at(i / n, r.f()));
    let size = 0.8 + 0.4 * r.f();
    let lean = if upright { 0.0 } else { 0.12 * (r.f() - 0.5) };
    let turn = Xf::rotate(V3::Y, r.f() * std::f32::consts::TAU) * Xf::rotate(V3::X, lean);
    (r.next() % KINDS, Xf::translate(v3(x, 0.0, z)) * turn * Xf::scale(V3::splat(size)))
}

impl Level {
    /// All copies within bed number `kind`, as one shape.
    fn bed(&self, seed: u64, kind: usize, upright: bool) -> Group {
        let key = hash::combine64(seed, (self.bed + kind) as u64);
        let mut g = Group::default();
        for i in 0..self.n * self.n {
            let (which, m) = within(key, i, self.n, self.gap, upright);
            let mut c = (*self.copies[which as usize]).clone();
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

/// The largest power of two up to `x`, at least 1.
fn power_below(x: f32) -> usize {
    1 << (x.max(1.0).log2() + 1e-3) as u32
}

impl Builder<'_> {
    /// `sow NAME [settings of it] every 6 where EXPR`.
    pub(super) fn sow(&mut self, c: &Cmd, at: Span, names: &Names) -> Result<(Sown, Place)> {
        let own = [("every", Want::Named), ("where", Want::Field), ("to", Want::Named), ("sway", Want::Named)];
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
            crowds: takes(CROWD),
            coarsens: takes(COARSE),
            item: Cmd { head: head.clone(), args: its, body: c.body.clone(), bind: None },
            at,
            scopes: self.env.scopes.clone(),
            skin: self.skin.clone(),
        };
        Ok((sown, got.place))
    }

    /// Copy number `kind` of the sown thing at a level of detail.
    fn specimen(&mut self, s: &Sown, seed: u64, level: u32, kind: u64) -> Result<Rc<Group>> {
        let mut c = s.item.clone();
        for (p, on) in [(CROWD, s.crowds), (COARSE, s.coarsens)] {
            if on {
                let factor = Expr::Num((level as f32).exp2(), Unit::None);
                c.args.extend([Expr::Name(p.into()), factor].map(|e| Arg { e, span: s.at }));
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
        Ok(Rc::new(made?.all))
    }

    pub(super) fn raise_sown(
        &mut self,
        s: &Sown,
        v: &Vista,
        land: Option<&(Rc<Land>, V3)>,
        view: &Viewpoint,
        wind: &Wind,
        names: &Names,
        out: &mut Group,
    ) -> Result<()> {
        let crop = match self.cache.crops.get(&v.id) {
            Some(c) => c.clone(),
            None => {
                let c = Rc::new(self.plant(s, v, land, view, names)?);
                self.cache.crops.insert(v.id, c.clone());
                c
            }
        };
        let t = self.env.clock.t;
        for spot in &crop.spots {
            let mut xf = spot.xf;
            if crop.sway > 0.0 {
                let w = wind.lean(xf.o, t, spot.id) * crop.sway;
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
    fn plant(&mut self, s: &Sown, v: &Vista, land: Option<&(Rc<Land>, V3)>, view: &Viewpoint, names: &Names) -> Result<Crop> {
        let seed = v.id;
        let first = self.specimen(s, seed, 0, 0)?;
        let b = first.bounds();
        if b.is_empty() {
            return err(s.at, format!("{} has nothing to sow", s.item.head));
        }
        let tall = b.hi.y.max(b.size().x).max(0.05);
        let (fine, _) = fineness(&first);
        let far = s.far.unwrap_or(4.0 * tall / view.pixel);
        // Where the parts of level `l` have shrunk to a pixel, unless that
        // makes them as large as the thing itself.
        let from = |l: u32| FINE * fine * (l as f32).exp2() / view.pixel;
        let holds = |&l: &u32| from(l) < far && fine * (l as f32).exp2() < 0.4 * tall;
        let top = if s.crowds || s.coarsens { (0..LEVELS).rev().find(holds).unwrap_or(0) } else { 0 };
        let upright = tall > 100.0;

        let mut levels: Vec<Level> = vec![];
        let mut kinds = 0;
        for l in 0..=top {
            let copies = (0..KINDS).map(|k| self.specimen(s, seed, l, k)).collect::<Result<Vec<_>>>()?;
            let tris = copies.iter().map(|c| fineness(c).1).sum::<f32>() / KINDS as f32;
            let gap = s.every * if s.crowds { (l as f32).exp2() } else { 1.0 };
            let most = power_below((BED / tris.max(1.0)).sqrt()).min(16);
            let cell = match levels.first() {
                Some(l0) => l0.cell * (l as f32).exp2(),
                // Cells small enough that detail follows distance closely.
                None => gap * (power_below(from(1) / (5.0 * gap)) * 2).max(most) as f32,
            };
            let n = most.min((cell / gap + 0.5) as usize);
            let (single, bed) = (kinds, kinds + KINDS as usize);
            kinds = bed + BEDS as usize;
            levels.push(Level { gap, n, beds: (cell / (gap * n as f32) + 0.5) as usize, cell, copies, single, bed });
        }

        let things: Vec<Aabb> = names.values().filter(|n| !n.solid.group.set).map(|n| n.bounds()).collect();
        let height = |x: f32, z: f32, r: f32| match land {
            Some((l, o)) => {
                let (y, a, b) = l.lie(x - o.x, z - o.z, r);
                (y + o.y, a, b)
            }
            None => (v.at.y, 0.0, 0.0),
        };
        let keep = |p: &[V3]| s.keep.as_ref().map_or(vec![1.0; p.len()], |f| f.eval_points(p, 0.0));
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
            let (y, ..) = height(x, z, half);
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
            for k in 0..lv.beds * lv.beds {
                let (bx, bz) = (x0 + ((k % lv.beds) as f32 + 0.5) * w, z0 + ((k / lv.beds) as f32 + 0.5) * w);
                let id = hash::combine64(seed, hash::combine64((bx / s.every).round() as i64 as u64, (bz / s.every).round() as i64 as u64));
                let mut dice = Dice(id);
                let h = w * 0.5;
                let around = [(0.0, 0.0), (-h, -h), (h, -h), (-h, h), (h, h)].map(|(a, b)| v3(bx + a, 0.0, bz + b));
                let share = keep(&around);
                let (lo, hi) = share.iter().fold((1.0f32, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
                let q = view.distance(v3(bx, y, bz));
                // Thinning out towards the end hides where it is.
                let fade = (2.0 - 2.0 * q / far).clamp(0.0, 1.0);
                if hi <= 0.0 || fade <= 0.0 {
                    continue;
                }
                let kind = (dice.next() % BEDS) as usize;
                let hit = |x: f32, z: f32, r: f32| {
                    things.iter().any(|b| x + r > b.lo.x && x - r < b.hi.x && z + r > b.lo.z && z - r < b.hi.z)
                };
                let whole = lv.n > 1 && hi - lo < 0.3 && !hit(bx, bz, h);
                if whole {
                    if dice.f() < share[0] * fade {
                        let (y, a, b) = height(bx, bz, h);
                        let quarter = (dice.next() % 4) as f32 * std::f32::consts::FRAC_PI_2;
                        let tilt = Xf { x: v3(1.0, a, 0.0), y: V3::Y, z: v3(0.0, b, 1.0), o: v3(bx, y, bz) };
                        spots.push(Spot { bed: lv.bed + kind, xf: tilt * Xf::rotate(V3::Y, quarter), id });
                    }
                    continue;
                }
                // One by one, around things and along the edges of patches.
                let key = hash::combine64(id, 0x51);
                let places: Vec<(u64, Xf)> = (0..lv.n * lv.n).map(|i| within(key, i, lv.n, lv.gap, upright)).collect();
                let at: Vec<V3> = places.iter().map(|(_, m)| v3(bx + m.o.x, 0.0, bz + m.o.z)).collect();
                for ((i, ((which, m), p)), share) in places.iter().zip(&at).enumerate().zip(keep(&at)) {
                    if dice.f() >= share * fade || hit(p.x, p.z, 0.3 * lv.gap.min(tall)) {
                        continue;
                    }
                    let (y, a, b) = height(p.x, p.z, lv.gap * 0.5);
                    let (a, b) = if upright { (0.0, 0.0) } else { (a, b) };
                    let tilt = Xf { x: v3(1.0, a, 0.0), y: V3::Y, z: v3(0.0, b, 1.0), o: v3(p.x, y, p.z) };
                    let m = Xf { o: V3::ZERO, ..*m };
                    spots.push(Spot { bed: lv.single + *which as usize, xf: tilt * m, id: hash::combine64(id, i as u64) });
                }
            }
        }
        // Only what found a place is built.
        let mut beds = vec![Rc::new(Group::default()); kinds];
        let mut wanted = vec![false; kinds];
        spots.iter().for_each(|s| wanted[s.bed] = true);
        for lv in &levels {
            for (k, c) in lv.copies.iter().enumerate() {
                beds[lv.single + k] = c.clone();
            }
            for k in (0..BEDS as usize).filter(|k| wanted[lv.bed + k]) {
                beds[lv.bed + k] = Rc::new(lv.bed(seed, k, upright));
            }
        }
        let sway = s.sway.unwrap_or(if upright { (100.0f32 / tall).powi(2) } else { 1.0 });
        Ok(Crop { beds, spots, sway })
    }
}
