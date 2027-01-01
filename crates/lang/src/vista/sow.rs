//! `sow`: countless copies of one thing over the land, a meadow or a forest.
//!
//! The land is divided into square cells that double in size with distance.
//! Neighbouring copies of small things are merged into beds, of which a few
//! different ones are repeated turned and tilted, so memory depends on how
//! many levels of detail there are and not on how far the land goes.

use super::land::Footprint;
use super::{Conditions, Soil, Thing, Viewpoint, Vista, REACH};
use crate::args::Want;
use crate::ast::{Cmd, Span};
use crate::build::{fuse, Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece};
use crate::place::Place;
use crate::shape::alone;
use em_base::{hash, par, v3, Aabb, Xf, V3};
use em_field::Program;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Parameter a definition may take to stand for this many copies in a row,
/// so that one clump far away can replace a whole patch.
pub(crate) const CROWD: &str = "crowd";
/// Parameter a definition may take to be built from parts this many times
/// larger, and fewer of them. What does not take it is made coarser from
/// without.
pub(crate) const COARSE: &str = "coarse";

/// Triangles merged into one bed. Larger beds overlap less at their edges and
/// are faster to trace, but there are several per level to keep in memory.
const BED: f32 = 64_000.0;
/// Copies along the side of a bed at most.
const WIDEST: usize = 32;
/// Different copies, and different beds of them, per level of detail.
const KINDS: usize = 6;
const BEDS: usize = 4;
/// Along the edges of patches beds down to an eighth as wide are used.
const HALVINGS: usize = 4;
/// Copies with more triangles than this come in fewer kinds.
const HEAVY: f32 = 20_000.0;
/// A copy made coarser from without keeps at least this many triangles, or its
/// colours would no longer be those of the whole. The rest is done with the
/// bed, where the lot falls on parts of all copies.
const TELLING: f32 = 100.0;
/// Water may reach up to this share of a stone, but no higher than this, cm.
const WADES: f32 = 0.3;
const KNEE: f32 = 25.0;
/// Slope, as rise over run, on which things begin to slip, and from which on
/// none holds on, on a patch of ground of at most this half size, cm.
const SLIPS: f32 = 1.0;
const FALLS: f32 = 1.7;
const FOOTING: f32 = 40.0;
/// Beds lie only where the ground is even up to this share of the height of
/// what is in them. Trunks may stand off the ground by so many cm or pixels.
const EVEN: f32 = 0.15;
const STANDS: (f32, f32) = (12.0, 2.0);

/// Things that would reach the lens if they were so much taller are kept away
/// from it: they lean and grow on humps.
const LEVEL: f32 = 1.4;

/// Beds are not divided into some narrower than this many pixels.
const NARROW: f32 = 8.0;
/// Squares of land that one thread looks at together.
const BATCH: usize = 64;
/// Beds and single copies in one field at most.
const MOST: usize = 500_000;

/// The next level takes over where the finest parts are this much smaller than
/// what shows.
const FINE: f32 = 0.8;
/// One copy may stand for several where it is not this many times as high as
/// its finest parts.
const SMALL: f32 = 21.0;
const LEVELS: u32 = 12;

/// A recorded `sow` statement.
pub struct Sown {
    thing: Thing,
    /// Distance between neighbours.
    every: f32,
    /// Share of the places that are taken, over `p`.
    keep: Option<Program>,
    /// Distance from the camera up to which copies are placed.
    far: Option<f32>,
    /// How much they give way to the wind, relative to what is usual.
    sway: Option<f32>,
    /// How much smaller than usual the smallest copies are.
    vary: f32,
    crowds: bool,
    coarsens: bool,
}

/// A copy to be made: which one, from parts how many times larger than usual,
/// and for how many copies in a row it stands.
#[derive(Copy, Clone)]
struct Single {
    kind: u64,
    coarse: f32,
    crowd: f32,
}

/// How much coarser a copy with `count` triangles is made by itself, and how
/// much the bed it stands in, to be `coarse` times coarser together.
fn divided(coarse: f32, count: f32) -> (f32, f32) {
    let own = coarse.min((count / TELLING).sqrt()).max(1.0);
    (own, coarse / own)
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
    /// Number of single-copy level-0 beds at the start of `beds`.
    singles: usize,
    /// Horizontal base radius of each single-copy bed, cm.
    radii: Vec<f32>,
    /// How much they lean with the wind, relative to what is usual, and how
    /// tall they are.
    sway: f32,
    tall: f32,
}

/// How one level of detail is laid out.
struct Level {
    /// Distance from the lens at which it begins.
    from: f32,
    /// Distance between copies, copies along the side of the largest bed,
    /// such beds along the side of a cell, side of a cell.
    gap: f32,
    n: usize,
    beds: usize,
    cell: f32,
    /// How many different copies there are, and where they stand in
    /// `Crop::beds`. Beds follow: first the largest, then those half as wide,
    /// and so on.
    kinds: usize,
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

    /// Half the width of a bed after `half` halvings.
    fn reach(&self, half: usize) -> f32 {
        self.gap * (self.n >> half) as f32 * 0.5
    }

    /// Where bed number `kind` stands in `Crop::beds` after `half` halvings.
    fn bed(&self, half: usize, kind: usize) -> usize {
        self.first + self.kinds + half * BEDS + kind
    }

    /// A bed full of `copies`, as one shape and `coarse` times coarser.
    fn plant(&self, copies: &[Rc<Group>], seed: u64, (half, kind): (usize, usize), vary: f32, upright: bool, coarse: f32) -> Group {
        let (key, n) = (hash::combine64(seed, self.bed(half, kind) as u64), self.n >> half);
        let mut g = Group::default();
        for i in 0..n * n {
            let (which, m) = within(key, i, n, self.gap, vary, upright);
            let mut c = (*copies[which as usize % copies.len()]).clone();
            c.transform(&m);
            g.append(&c, i as u64);
        }
        fuse(g, key, alone).coarser(coarse)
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

/// How far a thing reaches to the sides about `y` above its foot.
fn girth(g: &Group, y: f32, band: f32) -> f32 {
    let far = |(p, xf): (&Piece, Xf)| {
        let near = p.shape.mesh.p.iter().map(|q| xf.point(*q)).filter(|q| (q.y - y).abs() < band);
        near.map(|q| q.x.hypot(q.z)).fold(0.0, f32::max)
    };
    g.solids().map(far).fold(0.0, f32::max)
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
        let (thing, got) = self.thing(c, &own, at, names)?;
        let num = |n: &str| got.vals.get(n).and_then(|v| v.num());
        let Some(every) = num("every").filter(|v| *v > 0.0) else { return err(at, "sow needs a spacing: every 6") };
        let keep = match got.fields.get("where") {
            Some((e, span)) => Some(self.field(e, *span, 1..=1)?),
            None => None,
        };
        let sown = Sown {
            every,
            keep,
            far: num("to"),
            sway: num("sway"),
            vary: num("vary").unwrap_or(0.2).clamp(0.0, 0.95),
            crowds: self.knows(&thing, CROWD),
            coarsens: self.knows(&thing, COARSE),
            thing,
        };
        Ok((sown, got.place))
    }

    /// Copies of the sown thing, and how much coarser the beds they stand in
    /// are still to be made.
    fn plantlets(&mut self, s: &Sown, seed: u64, fine: f32, these: &[Single]) -> Result<Vec<(Rc<Group>, f32)>> {
        let mut ones = Vec::with_capacity(these.len());
        // Those of a thing that is told nothing: they are the same for near and far.
        let mut known: HashMap<u64, Rc<Group>> = HashMap::new();
        for c in these {
            let told = [(CROWD, s.crowds, c.crowd), (COARSE, s.coarsens, c.coarse)];
            let told: Vec<_> = told.into_iter().filter(|t| t.1).map(|t| (t.0, t.2)).collect();
            let one = match known.get(&c.kind) {
                Some(one) => one.clone(),
                None => self.specimen(&s.thing, seed, &told, c.kind)?,
            };
            if told.is_empty() {
                known.insert(c.kind, one.clone());
            }
            // One that stands for many may have larger parts already.
            let (now, count) = fineness(&one);
            let rest = c.coarse * fine / now;
            let (own, bed) = if s.coarsens || c.coarse <= 1.0 || rest <= 1.0 { (1.0, 1.0) } else { divided(rest, count) };
            ones.push((one, own, bed));
        }
        // Few are built anew at every level, but most are made coarser there,
        // which takes far longer.
        let todo: Vec<(&Group, f32)> = ones.iter().map(|o| (&*o.0, o.1)).collect();
        Ok(Group::all_coarser(&todo).into_iter().zip(&ones).map(|(g, o)| (Rc::new(g), o.2)).collect())
    }

    pub(super) fn raise_sown(
        &mut self,
        s: &Sown,
        v: &Vista,
        soil: &Soil,
        now: &Conditions,
        out: &mut Group,
        feet: &mut Vec<Footprint>,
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
            if spot.bed < crop.singles {
                let scale = xf.mean_scale();
                let r = crop.radii[spot.bed] * scale;
                let tall = crop.tall * scale;
                if tall >= 16.0 && r >= 14.0 && r <= 320.0 && now.view.distance(xf.o) < 6500.0 {
                    feet.push(Footprint { x: xf.o.x, z: xf.o.z, r, tall, seed: spot.id as u32 });
                }
            }
            if crop.sway > 0.0 {
                let w = now.wind.lean(xf.o, t, crop.tall, spot.id) * crop.sway;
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
        let first = self.plantlets(s, seed, 0.0, &[Single { kind: 0, coarse: 1.0, crowd: 1.0 }])?.swap_remove(0).0;
        let b = first.bounds();
        let tall = b.hi.y.max(b.size().x).max(0.05);
        let (fine, count) = fineness(&first);
        let far = s.far.unwrap_or(4.0 * tall / view.pixel).min(REACH).min(view.reach() + 4.0 * tall);
        // Where the parts of level `l` no longer show, unless that makes them
        // as large as the thing itself.
        let parts = |l: u32| fine * (l as f32).exp2();
        let from = |l: u32| view.loses(FINE * parts(l));
        let holds = |&l: &u32| from(l) < far && parts(l) < 0.4 * tall;
        let top = (0..LEVELS).rev().find(holds).unwrap_or(0);
        // Only what is small in the picture may be replaced by fewer and
        // wider copies.
        let alone = (1..=top).take_while(|&l| tall > SMALL * parts(l)).count() as u32;
        let crowd = |l: u32| if s.crowds { (l.saturating_sub(alone) as f32).exp2() } else { 1.0 };

        let copy = |l: u32, kind: usize| Single { kind: kind as u64, coarse: (l as f32).exp2(), crowd: crowd(l) };
        let ones = self.plantlets(s, seed, fine, &(0..=top).map(|l| copy(l, 0)).collect::<Vec<_>>())?;

        let mut levels: Vec<Level> = vec![];
        let mut kinds = 0;
        for (l, (one, coarse)) in (0..=top).zip(&ones) {
            let tris = fineness(&one).1 / (coarse * coarse);
            let gap = s.every * crowd(l);
            let most = power_below((BED / tris.max(1.0)).sqrt()).min(WIDEST);
            let cell = match levels.first() {
                Some(l0) => l0.cell * (l as f32).exp2(),
                // Cells small enough that detail follows distance closely.
                None => gap * (power_below(from(1) / (5.0 * gap)) * 2).max(most) as f32,
            };
            let n = most.min((cell / gap + 0.5) as usize);
            let beds = (cell / (gap * n as f32) + 0.5) as usize;
            let lv = Level { from: from(l), gap, n, beds, cell, kinds: if count > HEAVY { KINDS / 2 } else { KINDS }, first: kinds };
            kinds = lv.bed(lv.halvings(), 0);
            levels.push(lv);
        }

        let upright = tall > 100.0;
        // What is tall and has springs bends, everything else leans as a whole.
        let bends = first.gives();
        let sway = match s.sway {
            _ if bends && upright => 0.0,
            Some(k) => k,
            None => if upright { (100.0f32 / tall).powi(2) } else { 1.0 },
        };
        // Nobody films from inside a tree: tall things keep off the lens.
        let above = |e: V3| e.y - soil.lie(e.x, e.z, 0.0).0;
        let off = |e: V3| (e, 1.2 * girth(&first, above(e), 0.1 * tall) + 15.0);
        let plan = Plan {
            seed,
            tall,
            far,
            upright,
            every: s.every,
            vary: s.vary,
            keep: s.keep.as_ref(),
            // Nothing grows in water, but stones, which no wind moves, lie
            // there too.
            wades: if s.sway == Some(0.0) { (WADES * tall).min(KNEE) } else { 0.0 },
            soil,
            view,
            things: names.values().filter(|n| !n.solid.group.set).flat_map(|n| feet(&n.whole.group, tall)).collect(),
            clear: if upright { view.eyes().map(off).collect() } else { view.elbow_room().filter(|q| above(q.0) < LEVEL * tall).collect() },
            levels: &levels,
        };
        let Some(spots) = plan.spots() else {
            return err(s.thing.at, format!("too many of {} for one field: sow them farther apart (every {}), or less far (to 50m)", s.thing.name(), 2.0 * s.every));
        };
        // Only what found a place is built.
        let mut wanted = vec![false; kinds];
        spots.iter().for_each(|s| wanted[s.bed] = true);
        let mut beds = vec![Rc::new(Group::default()); kinds];
        let mixed = |lv: &Level| {
            let all = (0..lv.halvings()).flat_map(|h| (0..BEDS).map(move |k| (h, k)));
            all.filter(|&(h, k)| wanted[lv.bed(h, k)]).collect::<Vec<_>>()
        };
        let mixed: Vec<_> = levels.iter().map(mixed).collect();
        let mut singles = vec![];
        for ((l, lv), mixed) in levels.iter().enumerate().zip(&mixed) {
            singles.extend((1..lv.kinds).filter(|k| wanted[lv.first + k] || !mixed.is_empty()).map(|k| (l, k)));
        }
        let made = self.plantlets(s, seed, fine, &singles.iter().map(|&(l, k)| copy(l as u32, k)).collect::<Vec<_>>())?;
        let first = (0..).zip(ones).map(|(l, one)| ((l, 0), one));
        let mut coarse = vec![1.0; levels.len()];
        for ((l, k), (one, bed)) in first.chain(singles.into_iter().zip(made)) {
            (beds[levels[l].first + k], coarse[l]) = (one, bed);
        }
        for ((lv, mixed), coarse) in levels.iter().zip(mixed).zip(coarse) {
            for bed in mixed {
                beds[lv.bed(bed.0, bed.1)] = Rc::new(lv.plant(&beds[lv.first..][..lv.kinds], seed, bed, s.vary, upright, coarse));
            }
        }
        if let (true, Some(k)) = (bends, s.sway) {
            beds.iter_mut().for_each(|b| *b = Rc::new(b.softer(k)));
        }
        let held = beds.iter().flat_map(|b| &b.pieces).map(|p| p.shape.mesh.tri.len()).sum();
        self.room_to_sow(held).or_else(|e| err(s.thing.at, e))?;
        let singles = levels[0].kinds;
        let radii = (0..singles)
            .map(|k| {
                let g = &beds[k];
                if tall >= 120.0 {
                    girth(g, 28.0, 26.0)
                } else {
                    girth(g, (tall * 0.22).max(2.0), (tall * 0.35).max(4.0))
                }
            })
            .collect();
        Ok(Crop { beds, spots, singles, radii, sway, tall })
    }
}

/// All that decides what grows at a place.
struct Plan<'a> {
    seed: u64,
    /// Size of the thing, and how far away it may still stand.
    tall: f32,
    far: f32,
    /// Trees do not lean with the slope.
    upright: bool,
    every: f32,
    vary: f32,
    keep: Option<&'a Program>,
    /// Nothing grows deeper in water than this.
    wades: f32,
    soil: &'a Soil<'a>,
    view: &'a Viewpoint,
    /// What stands in the way, and places to keep clear around the lens.
    things: Vec<Aabb>,
    clear: Vec<(V3, f32)>,
    levels: &'a [Level],
}

/// A square of land that is still to be planted: its middle and height, level
/// of detail, and how often it has been halved.
#[derive(Copy, Clone)]
struct Square {
    x: f32,
    z: f32,
    y: f32,
    level: usize,
    half: usize,
}

/// Give those another number that share one with a spot before them: it is made
/// of where they are and what they are, and of so many some come out the same.
fn number(spots: &mut [Spot]) {
    let mut taken = HashSet::with_capacity(spots.len());
    for s in spots {
        while !taken.insert(s.id) {
            s.id = hash::combine64(s.id, 1);
        }
    }
}

/// What has become of some squares.
#[derive(Default)]
struct Planted {
    spots: Vec<Spot>,
    /// Those that had to be halved.
    left: Vec<Square>,
}

impl Plan<'_> {
    /// Everything there is to see, unless that is more than can be held.
    fn spots(&self) -> Option<Vec<Spot>> {
        let (mut land, mut spots) = (self.squares()?, vec![]);
        while !land.is_empty() {
            if land.len() + spots.len() > MOST {
                return None;
            }
            let done = par::map(land.len().div_ceil(BATCH), |k| self.look_at(&land[k * BATCH..((k + 1) * BATCH).min(land.len())]));
            land.clear();
            for d in done {
                spots.extend(d.spots);
                land.extend(d.left);
            }
        }
        number(&mut spots);
        Some(spots)
    }

    /// The land that is in view, in squares as large as the largest beds of
    /// their level, unless there are too many of them.
    fn squares(&self) -> Option<Vec<Square>> {
        let (mut out, mut stack) = (vec![], vec![]);
        let top = self.levels.len() - 1;
        let side = self.levels[top].cell;
        let c = self.view.middle();
        let reach = (self.far / side).ceil() as i32;
        if reach as f32 > 0.5 * (MOST as f32).sqrt() {
            return None;
        }
        let (i0, j0) = ((c.x / side).floor() as i32, (c.z / side).floor() as i32);
        for j in -reach..=reach {
            for i in -reach..=reach {
                stack.push((top, (i + i0) as f32 * side, (j + j0) as f32 * side));
            }
        }
        while let Some((level, x0, z0)) = stack.pop() {
            let lv = &self.levels[level];
            let half = lv.cell * 0.5;
            let (x, z) = (x0 + half, z0 + half);
            let (low, high) = self.soil.span(x, z, half);
            let y = 0.5 * (low + high);
            let r = half * 1.5 + 0.5 * (high - low) + self.tall;
            let near = (self.view.distance(v3(x, y, z)) - r).max(0.0);
            // Out of the picture only what throws shadows into it counts.
            let seen = self.view.sees(v3(x, y, z), r + 2.0 * self.tall);
            if near > self.far || (!seen && near > 6.0 * self.tall) {
                continue;
            }
            if level > 0 && near < lv.from {
                stack.extend([(0.0, 0.0), (half, 0.0), (0.0, half), (half, half)].map(|(a, b)| (level - 1, x0 + a, z0 + b)));
                continue;
            }
            if out.len() + lv.beds * lv.beds > MOST {
                return None;
            }
            let at = |k: usize| (k as f32 + 0.5) * lv.gap * lv.n as f32;
            out.extend((0..lv.beds * lv.beds).map(|k| Square { x: x0 + at(k % lv.beds), z: z0 + at(k / lv.beds), y, level, half: 0 }));
        }
        Some(out)
    }

    /// Share of the places that are taken around some points on the land.
    fn share(&self, p: &[V3]) -> Vec<f32> {
        let mut k = self.keep.map_or(vec![1.0; p.len()], |f| f.eval_points(p, 0.0));
        k.iter_mut().zip(p).filter(|(_, p)| self.soil.depth(**p) > self.wades).for_each(|(k, _)| *k = 0.0);
        k
    }

    fn is_blocked(&self, x: f32, z: f32, r: f32) -> bool {
        self.things.iter().any(|b| x + r > b.lo.x && x - r < b.hi.x && z + r > b.lo.z && z - r < b.hi.z)
    }

    /// Does anything within `r` of here stand too close to the lens?
    fn in_the_lens(&self, x: f32, z: f32, r: f32) -> bool {
        self.clear.iter().any(|(e, room)| (e.x - x).hypot(e.z - z) < room + r)
    }

    fn look_at(&self, these: &[Square]) -> Planted {
        let corners = |q: &Square| {
            let h = self.levels[q.level].reach(q.half);
            [(0.0, 0.0), (-h, -h), (h, -h), (-h, h), (h, h)].map(|(a, b)| v3(q.x + a, 0.0, q.z + b))
        };
        let looks = self.soil.on(&these.iter().flat_map(corners).collect::<Vec<V3>>());
        let shares = self.share(&looks);
        let mut out = Planted::default();
        for (q, (looks, share)) in these.iter().zip(looks.chunks(5).zip(shares.chunks(5))) {
            self.settle(q, looks, share, &mut out);
        }
        out
    }

    /// Plant a square, or halve it. `looks` are its middle and its corners on
    /// the land, `share` tells how many of the places there are taken.
    fn settle(&self, q: &Square, looks: &[V3], share: &[f32], out: &mut Planted) {
        let lv = &self.levels[q.level];
        let h = lv.reach(q.half);
        // Thinning out towards the end hides where it is.
        let away = self.view.distance(v3(q.x, q.y, q.z));
        let fade = (2.0 - 2.0 * away / self.far).clamp(0.0, 1.0);
        let (lo, hi) = share.iter().fold((1.0f32, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
        if hi * fade <= 0.0 {
            return;
        }
        let near = |v: f32| (v / self.every).round() as i64 as u64;
        let id = hash::combine64(hash::combine64(self.seed, q.half as u64), hash::combine64(near(q.x), near(q.z)));
        let mut dice = Dice(id);
        // Where the ground is steep only those hold on that drew their place
        // with some `luck`, best at 0.
        let mut plant = |bed, own: Xf, (x, z): (f32, f32), r: f32, upright: bool, luck: f32| {
            let (y, a, b) = self.soil.lie(x, z, r);
            if luck * (FALLS - SLIPS) >= FALLS - a.hypot(b) {
                return;
            }
            let (a, b) = if upright { (0.0, 0.0) } else { (a, b) };
            let tilt = Xf { x: v3(1.0, a, 0.0), y: V3::Y, z: v3(0.0, b, 1.0), o: v3(x, y, z) };
            out.spots.push(Spot { bed, xf: tilt * own, id });
        };
        // Whole beds within patches on even ground; at their edges one by one,
        // or from afar by small beds.
        let small = q.half + 1 >= lv.halvings() || h < NARROW * self.view.pixel * away;
        let bulge = looks[1..].iter().map(|p| p.y).sum::<f32>() / 4.0 - looks[0].y;
        let even = if self.upright { STANDS.0.max(STANDS.1 * self.view.pixel * away) } else { EVEN * self.tall };
        let whole = (lo > 0.9 && bulge.abs() < even) || (q.level > 0 && small && (!self.upright || bulge.abs() < even));
        if q.half < lv.halvings() && whole && !self.is_blocked(q.x, q.z, h) && !self.in_the_lens(q.x, q.z, h) {
            let (roll, chance) = (dice.f(), share[0] * fade);
            if roll < chance {
                let quarter = (dice.next() % 4) as f32 * std::f32::consts::FRAC_PI_2;
                plant(lv.bed(q.half, dice.next() as usize % BEDS), Xf::rotate(V3::Y, quarter), (q.x, q.z), h, false, roll / chance);
            }
            return;
        }
        if lv.n >> q.half > 1 {
            let r = h * 0.5;
            out.left.extend([(-r, -r), (r, -r), (-r, r), (r, r)].map(|(a, b)| Square { x: q.x + a, z: q.z + b, half: q.half + 1, ..*q }));
            return;
        }
        let (which, m) = within(id, 0, 1, lv.gap, self.vary, self.upright);
        let (x, z) = (q.x + m.o.x, q.z + m.o.z);
        let (roll, chance) = (dice.f(), self.share(&self.soil.on(&[v3(x, 0.0, z)]))[0] * fade);
        if roll < chance && !self.in_the_lens(x, z, 0.0) && !self.is_blocked(x, z, 0.3 * lv.gap.min(self.tall)) {
            plant(lv.first + which as usize % lv.kinds, Xf { o: V3::ZERO, ..m }, (x, z), (lv.gap * 0.5).min(FOOTING), self.upright, roll / chance);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vista::Wish;
    use crate::{Cache, Film};
    use std::sync::Arc;

    /// To make a plant takes longer than to look one up: near and far have the very same
    /// one, unless it wants to know how far away it is.
    #[test]
    fn a_thing_that_is_told_nothing_is_made_once_for_near_and_far() {
        let same = |setting: &str| {
            // With something on it: equal stalks alone have one shape between them anyway.
            let film = Film::compile(&format!("def stalk{setting}\n  cyl .2 9\nland\nsow stalk every 30\n  ball 1")).unwrap();
            let sown = film.things().vistas.iter().find_map(|v| if let Wish::Sown(s) = &v.wish { Some(s.clone()) } else { None }).unwrap();
            let single = |kind: u64, crowd: f32| Single { kind, coarse: 1.0, crowd };
            let made = Builder::new(film.library(), &mut Cache::default()).plantlets(&sown, 5, 0.0, &[single(0, 1.0), single(0, 8.0), single(1, 1.0)]).unwrap();
            let [near, far, other] = [0, 1, 2].map(|k: usize| &made[k].0.pieces[0].shape);
            assert!(!Arc::ptr_eq(near, other), "each kind is a thing of its own");
            Arc::ptr_eq(near, far)
        };
        assert!(same(""));
        assert!(!same(" crowd=1"));
    }
}
