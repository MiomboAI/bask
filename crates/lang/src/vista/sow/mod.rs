//! `sow`: countless copies of one thing over the land, a meadow or a forest.
//!
//! The land is divided into square cells that double in size with distance.
//! Neighbouring copies of small things are merged into beds, of which a few
//! different ones are repeated turned and tilted, so memory depends on how
//! many levels of detail there are and not on how far the land goes.

mod plan;

use super::land::Footprint;
use plan::{collect_cells, region_empty, Plan};
use super::{Conditions, Soil, Thing, Viewpoint, Vista, REACH};
use crate::args::Want;
use crate::ast::{Cmd, Span};
use crate::build::{fuse, Builder, Names};
use crate::error::{err, Result};
use crate::group::{Group, Piece};
use crate::place::Place;
use crate::shape::alone;
use em_base::{hash, v3, Aabb, Xf, V3};
use em_field::Program;
use std::collections::HashMap;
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
const BATCH: usize = 256;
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
    /// Compass direction all copies face, degrees (None: turned every which way).
    face: Option<f32>,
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
    /// Distance between copies, copies along the side of the largest bed,
    /// such beds along the side of a cell.
    gap: f32,
    n: usize,
    beds: usize,
    /// How many different copies there are, and where they stand in
    /// `Crop::beds`. Beds follow: first the largest, then those half as wide,
    /// and so on.
    kinds: usize,
    first: usize,
}

/// Place of copy `i` within bed `kind`: which copy it is and where it stands.
fn within(seed: u64, i: usize, n: usize, gap: f32, vary: f32, upright: bool, face: Option<f32>) -> (u64, Xf) {
    let mut r = Dice(hash::combine64(seed, i as u64));
    let at = |k: usize, j: f32| (k as f32 + j - n as f32 * 0.5) * gap;
    let (x, z) = (at(i % n, r.f()), at(i / n, r.f()));
    let size = 1.0 - vary + (vary + vary.min(0.2)) * r.f();
    let lean = if upright { 0.0 } else { 0.12 * (r.f() - 0.5) };
    let yaw = match face {
        Some(deg) => (deg + (r.f() - 0.5) * 20.0).to_radians(),
        None => r.f() * std::f32::consts::TAU,
    };
    let turn = Xf::rotate(V3::Y, yaw) * Xf::rotate(V3::X, lean);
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

    /// A bed full of `copies`, fused into one shape before coarsening.
    fn fuse_bed(&self, copies: &[Rc<Group>], seed: u64, (half, kind): (usize, usize), vary: f32, upright: bool, face: Option<f32>) -> Group {
        let (key, n) = (hash::combine64(seed, self.bed(half, kind) as u64), self.n >> half);
        let count = n * n;
        let per = copies.first().map_or(1, |c| c.pieces.len());
        let mut g = Group { pieces: Vec::with_capacity(count * per), ..Group::default() };
        for i in 0..count {
            let (which, m) = within(key, i, n, self.gap, vary, upright, face);
            let mut one = (*copies[which as usize % copies.len()]).clone();
            one.transform(&m);
            g.append(&one, i as u64);
        }
        fuse(g, key, alone)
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
        if p.shape.bounds().transformed(&xf).lo.y > top {
            continue;
        }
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
        let own = [("every", Want::Named), ("where", Want::Field), ("to", Want::Named), ("sway", Want::Named), ("vary", Want::Named), ("face", Want::Named)];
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
            face: num("face"),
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
            let (own, bed) = if s.coarsens || c.coarse <= 1.0 {
                (1.0, 1.0)
            } else {
                let (now, count) = fineness(&one);
                let rest = c.coarse * fine / now;
                if rest <= 1.0 { (1.0, 1.0) } else { divided(rest, count) }
            };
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
        // Skip building specimens altogether when conservative bounds over the
        // widest possible planting reach prove no spot can survive.
        if s.keep.is_some() || soil.water.is_some() {
            let far_cap = s.far.unwrap_or(REACH).min(REACH);
            let max_crowd = if s.crowds { ((LEVELS - 1) as f32).exp2() } else { 1.0 };
            let pad = s.every * max_crowd * (WIDEST as f32 * 0.5);
            let reach_cap = far_cap + pad;
            let (mut ex0, mut ex1, mut ez0, mut ez1) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
            for e in view.eyes() {
                ex0 = ex0.min(e.x);
                ex1 = ex1.max(e.x);
                ez0 = ez0.min(e.z);
                ez1 = ez1.max(e.z);
            }
            let max_wades = if s.sway == Some(0.0) { KNEE } else { 0.0 };
            if ex0 <= ex1 && region_empty(soil, s.keep.as_ref(), max_wades, [ex0 - reach_cap, ex1 + reach_cap], [ez0 - reach_cap, ez1 + reach_cap]) {
                return Ok(Crop { beds: vec![], spots: vec![], singles: 0, radii: vec![], sway: 0.0, tall: 0.05 });
            }
        }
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
        let wades = if s.sway == Some(0.0) { (WADES * tall).min(KNEE) } else { 0.0 };

        // Cell sizes double from level 0, which depends only on `first`, so
        // descend the cell tree before building or coarsening higher levels.
        let tri0: usize = first.pieces.iter().map(|p| p.shape.mesh.tri.len()).sum();
        let most0 = power_below((BED / (tri0 as f32).max(1.0)).sqrt()).min(WIDEST);
        let gap0 = s.every * crowd(0);
        let cell0 = gap0 * (power_below(from(1) / (5.0 * gap0)) * 2).max(most0) as f32;
        let Some(cells) = collect_cells(
            top as usize,
            |l| cell0 * (l as f32).exp2(),
            |l| from(l as u32),
            far,
            tall,
            wades,
            soil,
            view,
            s.keep.as_ref(),
        ) else {
            return err(s.thing.at, format!("too many of {} for one field: sow them farther apart (every {}), or less far (to 50m)", s.thing.name(), 2.0 * s.every));
        };
        if cells.is_empty() {
            return Ok(Crop { beds: vec![], spots: vec![], singles: 0, radii: vec![], sway: 0.0, tall });
        }
        let mut reached = vec![false; top as usize + 1];
        let mut max_reached = 0usize;
        for &(level, _, _, _) in &cells {
            reached[level] = true;
            max_reached = max_reached.max(level);
        }

        let copy = |l: u32, kind: usize| Single { kind: kind as u64, coarse: (l as f32).exp2(), crowd: crowd(l) };
        let mut need_levels: Vec<usize> = Vec::new();
        let mut fixed_n: Vec<Option<usize>> = vec![None; max_reached + 1];
        for l in 1..=max_reached {
            if reached[l] {
                need_levels.push(l);
                continue;
            }
            let gap = s.every * crowd(l as u32);
            let cap_n = ((cell0 * (l as f32).exp2()) / gap + 0.5) as usize;
            if cap_n <= 1 {
                fixed_n[l] = Some(1);
                continue;
            }
            if !s.coarsens && !s.crowds {
                let (_, bed) = divided((l as f32).exp2(), count);
                let tris_hi = (tri0 as f32) / (bed * bed);
                let n_lo = power_below((BED / tris_hi.max(1.0)).sqrt()).min(WIDEST).min(cap_n);
                let n_hi = WIDEST.min(cap_n);
                if (n_lo.ilog2() as usize).min(HALVINGS) == (n_hi.ilog2() as usize).min(HALVINGS) {
                    fixed_n[l] = Some(n_lo);
                    continue;
                }
            }
            need_levels.push(l);
        }
        let mut ones: Vec<Option<(Rc<Group>, f32)>> = vec![None; max_reached + 1];
        ones[0] = Some((first.clone(), 1.0));
        if !need_levels.is_empty() {
            let todo: Vec<Single> = need_levels.iter().map(|&l| copy(l as u32, 0)).collect();
            for (l, made) in need_levels.into_iter().zip(self.plantlets(s, seed, fine, &todo)?) {
                ones[l] = Some(made);
            }
        }

        let mut levels: Vec<Level> = Vec::with_capacity(max_reached + 1);
        let mut kinds = 0;
        for l in 0..=max_reached {
            let gap = s.every * crowd(l as u32);
            let cell = cell0 * (l as f32).exp2();
            let (n, beds, lv_tris) = if let Some((one, coarse)) = &ones[l] {
                let tri_count: usize = one.pieces.iter().map(|p| p.shape.mesh.tri.len()).sum();
                let tris = tri_count as f32 / (coarse * coarse);
                let most = power_below((BED / tris.max(1.0)).sqrt()).min(WIDEST);
                let n = most.min((cell / gap + 0.5) as usize);
                let beds = (cell / (gap * n as f32) + 0.5) as usize;
                (n, beds, tri_count as f32)
            } else {
                let n = fixed_n[l].expect("unreached skipped level has fixed halvings");
                (n, 0, count)
            };
            let lv = Level { gap, n, beds, kinds: if lv_tris > HEAVY && l == 0 && s.face.is_none() { KINDS / 2 } else { KINDS }, first: kinds };
            kinds = lv.bed(lv.halvings(), 0);
            levels.push(lv);
        }

        let upright = tall > 100.0;
        // What is tall and has springs bends, everything else leans as a whole
        // unless `sway` explicitly asks for whole-stem sway as well.
        let bends = first.gives();
        let sway = match s.sway {
            Some(k) => k,
            None if bends && upright => 0.0,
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
            face: s.face,
            keep: s.keep.as_ref(),
            // Nothing grows in water, but stones, which no wind moves, lie
            // there too.
            wades,
            soil,
            view,
            things: names.values().filter(|n| !n.solid.group.set).flat_map(|n| feet(&n.whole.group, tall)).collect(),
            clear: if upright { view.eyes().map(off).collect() } else { view.elbow_room().filter(|q| above(q.0) < LEVEL * tall).collect() },
            levels: &levels,
        };
        let Some(spots) = plan.spots(&cells) else {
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
        let first_ones = ones.into_iter().enumerate().filter_map(|(l, one)| one.map(|o| ((l, 0), o)));
        let mut coarse = vec![1.0; levels.len()];
        for ((l, k), (one, bed)) in first_ones.chain(singles.into_iter().zip(made)) {
            (beds[levels[l].first + k], coarse[l]) = (one, bed);
        }
        let mut bed_slots: Vec<usize> = vec![];
        let mut bed_fused: Vec<(Group, f32)> = vec![];
        for ((lv, mixed), coarse) in levels.iter().zip(mixed).zip(coarse) {
            let copies = &beds[lv.first..][..lv.kinds];
            for bed in mixed {
                bed_slots.push(lv.bed(bed.0, bed.1));
                bed_fused.push((lv.fuse_bed(copies, seed, bed, s.vary, upright, s.face), coarse));
            }
        }
        let todo: Vec<(&Group, f32)> = bed_fused.iter().map(|(g, c)| (g, *c)).collect();
        for (slot, built) in bed_slots.into_iter().zip(Group::all_coarser(&todo)) {
            beds[slot] = Rc::new(built);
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
