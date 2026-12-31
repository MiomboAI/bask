//! The faces of a body as it was meant: a mesh has only triangles, but those on top
//! of a plate are one flat face, and those around a hole are one round one.
//!
//! What is flat has been put together. Where the surface goes on from piece to piece
//! without an edge, one that is round is looked for that all of them are on. If
//! there is none, it is looked for on a few that lie side by side, and then all
//! others that lie on it are added [Schnabel and others 2007]. Before that all is set
//! apart that lies in a grid and is smooth, but nothing simpler: that is one face as a
//! net. Whatever is on no such surface stays flat pieces.

use super::ends::agree;
use super::grid::Steps;
use super::net::{fields, nets, Field, Found, Net};
use super::pieces::{next, Piece, Skin, FLAT};
use super::surface::{about, across, Outline, Round, Surface};
use crate::curve::P2;
use crate::sides::LONE;
use crate::wide::{dot, W3};
use em_base::par;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::TAU;

/// Along each way that it bends something round has so many corners, or it is so
/// by chance.
const ROWS: usize = 5;
/// Those that are no farther apart than this part of all of it are in one row.
const ROW: f64 = 20.0;
/// And it turns so far, 20 degrees, if it is not all of a patch: a few pieces of
/// anything smooth are all but round.
const TURN: f64 = 0.35;
/// So few triangles may be round by chance: the edges of what was meant are no farther than
/// this from what is beside it.
const BY_CHANCE: usize = 24;
const LEAVES: f64 = 10.0;
/// So many corners are enough to tell a surface by, or to begin with.
const TOLD: usize = 100;
const FEW: usize = 40;
/// After so many pieces one after the other around which there is nothing round
/// nothing more is looked for in a patch.
const TRIES: usize = 200;

/// What a face lies in.
#[derive(Debug)]
pub enum Sheet {
    /// A surface that a few numbers tell.
    Told(Surface),
    Net(Net),
}

/// The faces of a skin.
pub struct Faces {
    pub sheets: Vec<Sheet>,
    /// Which of them each triangle belongs to.
    pub of: Vec<u32>,
    /// Which of its four sides a net has along a side of a triangle, and at which step.
    pub along: HashMap<u32, [usize; 2]>,
    /// Those that lie as their edges want: a triangle, or a step, that is on nothing which
    /// could be told, and beside something with an edge that leaves its plane.
    pub loose: Vec<bool>,
}

impl Faces {
    pub fn of(skin: &Skin) -> Faces {
        let steps = Steps::of(skin);
        let mut fields = fields(&steps);
        let mut taken = vec![false; skin.tri.len()];
        fields.iter().flat_map(Field::tri).for_each(|t| taken[t as usize] = true);
        let (pieces, piece) = skin.pieces(&taken);
        let (patches, at) = patches(&pieces);
        let found = par::map(patches.len(), |k| Patch::new(&pieces, &patches[k], &at, skin.near).faces());
        let mut round = vec![LONE; pieces.len()];
        let mut rounds = vec![];
        for (patch, (s, all)) in patches.iter().zip(found).flat_map(|(patch, found)| found.into_iter().map(move |f| (patch, f))) {
            all.iter().for_each(|&k| round[patch[k as usize] as usize] = rounds.len() as u32);
            rounds.push(s);
        }
        // What is round tells which way it looks, and so does what is flat right to its end.
        agree(&steps, &mut fields, |s, last| {
            let (at, own) = (if last { next(s) } else { s }, piece[s as usize / 3]);
            let (up, own_round) = (pieces[own as usize].up, round[own as usize]);
            match rounds.get(own_round as usize) {
                Some(r) => Some((own_round, r.seen(skin.at(at)).up)),
                None => Some((rounds.len() as u32 + own, up)).filter(|_| dot(up, skin.up(at)) > FLAT),
            }
        });
        let mut faces = Faces { sheets: vec![], of: vec![LONE; piece.len()], along: HashMap::new(), loose: vec![] };
        for Found { net, tri, sides } in nets(&fields) {
            faces.along.extend(sides.iter().enumerate().flat_map(|(k, side)| side.iter().enumerate().map(move |(i, &s)| (s, [k, i]))));
            faces.take(tri.into_iter(), Sheet::Net(net), false);
        }
        let mut own: Vec<(Vec<u32>, Surface)> = rounds.into_iter().map(|s| (vec![], Surface::Round(s))).collect();
        for (t, &k) in piece.iter().enumerate().filter(|(_, k)| **k != LONE) {
            if let Some((tri, _)) = own.get_mut(round[k as usize] as usize) {
                tri.push(t as u32);
            }
        }
        // Where a few are so by chance the edges of what is beside them do not go along them.
        let of = |t: u32| Some(piece[t as usize]).filter(|k| *k != LONE).map(|k| round[k as usize]);
        let (many, few): (Vec<_>, Vec<_>) = own.into_iter().partition(|(tri, _)| tri.len() > BY_CHANCE);
        many.into_iter().for_each(|(tri, s)| faces.take(tri.into_iter(), Sheet::Told(s), false));
        for (tri, s) in few {
            if tri.iter().flat_map(|&t| 3 * t..3 * t + 3).all(|side| faces.leaves(skin, &s, side, |t| of(t) == of(tri[0])) < LEAVES * skin.near) {
                faces.take(tri.into_iter(), Sheet::Told(s), false);
            }
        }
        faces.fill(&steps, &pieces, &piece);
        faces
    }

    /// A new one, to which these triangles belong.
    pub fn take(&mut self, tri: impl Iterator<Item = u32>, sheet: Sheet, loose: bool) {
        tri.for_each(|t| self.of[t as usize] = self.sheets.len() as u32);
        self.sheets.push(sheet);
        self.loose.push(loose);
    }
}

/// All small pieces, by which hang together without an edge, and the place of each
/// among those.
fn patches(pieces: &[Piece]) -> (Vec<Vec<u32>>, Vec<u32>) {
    let mut at = vec![LONE; pieces.len()];
    let mut all = vec![];
    for first in 0..pieces.len() {
        if !pieces[first].small || at[first] != LONE {
            continue;
        }
        at[first] = 0;
        let mut patch = vec![first as u32];
        let mut k = 0;
        while let Some(&p) = patch.get(k) {
            for &o in pieces[p as usize].beside.iter().filter(|o| pieces[**o as usize].small) {
                if at[o as usize] == LONE {
                    at[o as usize] = patch.len() as u32;
                    patch.push(o);
                }
            }
            k += 1;
        }
        all.push(patch);
    }
    (all, at)
}

/// Finds that are not worth it.
#[derive(Default)]
struct Vain {
    many: usize,
    /// On which of them each piece is: apart those with a part of a circle for their
    /// outline and those with a line.
    on: [HashMap<u32, Vec<usize>>; 2],
}

impl Vain {
    fn add(&mut self, (s, all): &Find) {
        self.many += 1;
        let on = &mut self.on[matches!(s.outline, Outline::Line { .. }) as usize];
        all.iter().for_each(|&p| on.entry(p).or_default().push(self.many));
    }

    /// Is all of `set` on one of them? Three pieces that are on a ring may be on a cone
    /// as well.
    fn has(&self, set: &[u32]) -> bool {
        self.on[(set.len() == 3) as usize..].iter().any(|on| {
            let known = |p: &u32| on.get(p).map_or(&[][..], |v| &v[..]);
            known(&set[0]).iter().any(|f| set[1..].iter().all(|p| known(p).contains(f)))
        })
    }
}

/// A surface and pieces on it that hang together.
type Find = (Round, Vec<u32>);

/// Pieces that hang together, by their places among these.
struct Patch<'a> {
    pieces: Vec<&'a Piece>,
    beside: Vec<Vec<u32>>,
    /// How far a corner may be from a surface that it is on.
    near: f64,
    /// Which of the ways from piece to piece came last by each, and how many there
    /// were.
    walks: RefCell<(Vec<u32>, u32)>,
}

impl Patch<'_> {
    fn new<'a>(pieces: &'a [Piece], all: &[u32], at: &[u32], near: f64) -> Patch<'a> {
        let own: Vec<&Piece> = all.iter().map(|&k| &pieces[k as usize]).collect();
        let beside = own.iter().map(|p| p.beside.iter().filter(|o| pieces[**o as usize].small).map(|&o| at[o as usize]).collect()).collect();
        Patch { beside, near, walks: RefCell::new((vec![0; own.len()], 0)), pieces: own }
    }

    fn area(&self, all: &[u32]) -> f64 {
        all.iter().map(|&k| self.pieces[k as usize].area).sum()
    }

    /// Pieces from `first` on that hang together, of which `with` is true.
    fn grown(&self, first: u32, with: impl Fn(u32) -> bool) -> Vec<u32> {
        let (last, walk) = &mut *self.walks.borrow_mut();
        *walk += 1;
        last[first as usize] = *walk;
        let mut all: Vec<u32> = Some(first).into_iter().filter(|k| with(*k)).collect();
        let mut k = 0;
        while let Some(&p) = all.get(k) {
            for &o in &self.beside[p as usize] {
                if std::mem::replace(&mut last[o as usize], *walk) != *walk && with(o) {
                    all.push(o);
                }
            }
            k += 1;
        }
        all
    }

    /// Corners of `all`, each once, and which way the surface looks there: about `most`
    /// of them, or all if they are fewer.
    fn told(&self, all: &[u32], most: usize) -> Vec<(W3, W3)> {
        let corners = || all.iter().flat_map(|&k| &self.pieces[k as usize].corners);
        // One belongs to about three of them.
        let step = corners().count().div_ceil(3 * most);
        let mut some: Vec<_> = corners().step_by(step).collect();
        some.sort_by_key(|c| c.place);
        some.dedup_by_key(|c| c.place);
        some.iter().map(|c| (c.at, c.up)).collect()
    }

    /// Surfaces through all of `set`, or `None` if anything could go through it.
    fn through(&self, set: &[u32], most: usize) -> Option<Vec<Round>> {
        let sides: Vec<(W3, W3)> = set.iter().step_by(set.len().div_ceil(most)).map(|&k| self.pieces[k as usize]).map(|p| (p.middle, p.up)).collect();
        Round::through(&self.told(set, most), &sides, self.near)
    }

    /// Is piece `k` on `s`, with all of its corners `near` it, and as one of many steps
    /// around it?
    fn is_on(&self, k: u32, s: &Round, near: f64) -> bool {
        let p = self.pieces[k as usize];
        let middle = s.seen(p.middle);
        let on = |at: W3, up: W3| {
            let c = s.seen(at);
            c.off.abs() <= near && s.is_step(&middle, &c) && s.looks(&c, up, near)
        };
        p.corners.iter().all(|c| on(c.at, c.up)) && (dot(middle.up, p.up) > 0.9 || p.thin)
    }

    /// Its round faces.
    fn faces(&self) -> Vec<Find> {
        let whole: Vec<u32> = (0..self.pieces.len() as u32).collect();
        let has_all = |s: &Round| whole.iter().all(|&k| self.is_on(k, s, self.near)) && self.bends(s, &whole, 0.0);
        if let Some(s) = self.through(&whole, TOLD).into_iter().flatten().find(has_all) {
            let best = Some(s.settled(&self.told(&whole, TOLD), self.near)).filter(has_all);
            return vec![(best.unwrap_or(s), whole)];
        }
        let mut free = vec![true; whole.len()];
        // Those around which nothing has been looked for yet, or not since others took
        // a part of that.
        let mut fresh = free.clone();
        let mut left = vec![false; whole.len()];
        let mut faces: Vec<Find> = vec![];
        loop {
            // The larger ones have the first word: a part of a ball may be on a cone.
            let mut found = self.parts(&free, &mut fresh);
            found.sort_by(|a, b| self.area(&b.1).total_cmp(&self.area(&a.1)));
            let before = faces.len();
            for (s, all) in found {
                all.iter().for_each(|&k| left[k as usize] = free[k as usize]);
                // What another has taken may have cut it in two.
                for k in all {
                    let own = self.grown(k, |o| left[o as usize]);
                    own.iter().for_each(|&o| left[o as usize] = false);
                    if self.bends(&s, &own, TURN) {
                        own.iter().for_each(|&o| free[o as usize] = false);
                        faces.push((s, own));
                    }
                }
            }
            if faces.len() == before {
                return faces;
            }
            for &k in faces[before..].iter().flat_map(|f| &f.1).flat_map(|k| &self.beside[*k as usize]) {
                fresh[k as usize] = true;
                self.beside[k as usize].iter().for_each(|&o| fresh[o as usize] = true);
            }
        }
    }

    /// Surfaces that parts of what is still `free` are on, and those parts, which may
    /// overlap. They are looked for around those pieces that are `fresh`.
    fn parts(&self, free: &[bool], fresh: &mut [bool]) -> Vec<Find> {
        let mut found: Vec<Find> = vec![];
        let mut done = vec![false; free.len()];
        let mut vain = Vain::default();
        let mut missed = 0;
        // From all over the patch, one far from the next: so what has most pieces is
        // found soon.
        let mut order: Vec<(u32, usize)> = (0..free.len()).filter(|&k| free[k] && fresh[k]).map(|k| ((k as u32).wrapping_mul(0x9e37_79b9), k)).collect();
        order.sort_unstable();
        for (_, k) in order {
            if missed == TRIES {
                break;
            }
            if done[k] {
                continue;
            }
            fresh[k] = false;
            let mut find = None;
            for set in self.sets(k as u32, free) {
                if vain.has(&set) {
                    // It has another chance once others have been taken.
                    fresh[k] = true;
                    continue;
                }
                find = self.around(k as u32, &set, free).filter(|f| {
                    let bends = self.bends(&f.0, &f.1, TURN);
                    if !bends {
                        vain.add(f);
                    }
                    bends
                });
                if find.is_some() {
                    break;
                }
            }
            if let Some(first) = find {
                missed = 0;
                found.extend(self.turned(first, free, &mut done));
            } else if !fresh[k] {
                missed += 1;
            }
        }
        found
    }

    /// `first`, and all that goes on from there round about the same axis, as
    /// everything does that was turned.
    fn turned(&self, first: Find, free: &[bool], done: &mut [bool]) -> Vec<Find> {
        first.1.iter().for_each(|&k| done[k as usize] = true);
        let s = first.0;
        let mut found = vec![first];
        let mut at = 0;
        while let Some((_, all)) = found.get(at) {
            let mut border: Vec<u32> = all.iter().flat_map(|&k| &self.beside[k as usize]).copied().filter(|&k| free[k as usize] && !done[k as usize]).collect();
            border.sort_unstable();
            border.dedup();
            let mut more = vec![];
            for k in border {
                // The one before it may have taken it along.
                if done[k as usize] {
                    continue;
                }
                if let Some(f) = self.going_on(&s, k, free) {
                    f.1.iter().for_each(|&k| done[k as usize] = true);
                    more.push(f);
                }
            }
            found.extend(more);
            at += 1;
        }
        // All of them together tell best where the axis is.
        let rings: Vec<&mut Find> = found.iter_mut().filter(|f| !f.0.is_ball()).collect();
        if rings.len() > 1 {
            let better = Round::about_one(rings.iter().map(|(s, all)| (*s, self.told(all, TOLD))).collect(), self.near);
            for ((s, _), b) in rings.into_iter().zip(better).filter(|((_, all), b)| all.iter().all(|&k| self.is_on(k, b, self.near))) {
                *s = b;
            }
        }
        found
    }

    /// What goes farthest from piece `k` on of all that is round about the axis of `s`.
    fn going_on(&self, s: &Round, k: u32, free: &[bool]) -> Option<Find> {
        // What was turned is made of rings: a side of every piece is along one.
        let places: Vec<P2> = self.pieces[k as usize].corners.iter().map(|c| about(s.at, s.axis, c.at).0).collect();
        let same = |p: &P2, q: &P2| (0..2).all(|i| (p[i] - q[i]).abs() <= self.near);
        if !places.iter().enumerate().any(|(i, p)| places[..i].iter().any(|q| same(p, q))) {
            return None;
        }
        let through = |s: &Round, set: &[u32]| -> Vec<Find> {
            let all = s.others(&self.told(set, TOLD), self.near).into_iter();
            all.map(|s| (s, self.reached(k, &s, self.near, free))).collect()
        };
        let beside = self.beside[k as usize].iter().copied().filter(|o| free[*o as usize]);
        let mut best: Option<Find> = None;
        for set in [vec![k], [k].into_iter().chain(beside).collect()] {
            for mut f in through(s, &set).into_iter().filter(|f| f.1.len() > set.len()) {
                // Those that are not quite on it may tell better where its outline is.
                let about = |f: &Find| self.reached(k, &f.0, 3.0 * self.near, free);
                while let Some(more) = through(&f.0, &about(&f)).into_iter().find(|m| m.0.is_like(&f.0) && m.1.len() > f.1.len()) {
                    f = more;
                }
                if best.as_ref().is_none_or(|b| f.1.len() > b.1.len()) && self.bends(&f.0, &f.1, TURN) {
                    best = Some(f);
                }
            }
        }
        best
    }

    /// The surface through all of `set` that goes farthest from piece `k` on. One that
    /// goes no farther than they do is there by chance.
    fn around(&self, k: u32, set: &[u32], free: &[bool]) -> Option<Find> {
        let mut first: Vec<Find> = vec![];
        for s in self.through(set, FEW)? {
            let all = self.reached(k, &s, self.near, free);
            // Two of a kind that reach the same are one.
            if all.len() > set.len() && !first.iter().any(|(t, a)| t.is_like(&s) && *a == all) {
                first.push((s, all));
            }
        }
        let again = |f: Find| Some(self.settled(k, &f.0, &f.1, free)).filter(|b| b.1.len() >= f.1.len()).unwrap_or(f);
        let mut best = first.into_iter().map(again).reduce(|a, b| if b.1.len() > a.1.len() { b } else { a })?;
        loop {
            let before = best.1.len();
            // Those that are not quite on it may tell better where it is.
            let about = self.reached(k, &best.0, 3.0 * self.near, free);
            best = Some(self.settled(k, &best.0, &about, free)).filter(|b| b.1.len() > before).unwrap_or(best);
            if best.1.len() == before {
                return Some(best);
            }
            best = again(best);
        }
    }

    /// All that is on `s` from piece `k` on.
    fn reached(&self, k: u32, s: &Round, near: f64, free: &[bool]) -> Vec<u32> {
        self.grown(k, |o| free[o as usize] && self.is_on(o, s, near))
    }

    /// The same surface where all of `about` has it, which tells better where it is than
    /// those that it was made from, and what is on it then from piece `k` on.
    fn settled(&self, k: u32, s: &Round, about: &[u32], free: &[bool]) -> Find {
        let s = s.settled(&self.told(about, TOLD), self.near);
        (s, self.reached(k, &s, self.near, free))
    }

    /// Piece `k` with those beside it that may be on a surface with it: with all that
    /// are up to two steps away, with all that are one step away, and with one on each
    /// side that do not touch.
    fn sets(&self, k: u32, free: &[bool]) -> Vec<Vec<u32>> {
        let around = |k: u32| self.beside[k as usize].iter().copied().filter(|o| free[*o as usize]);
        let beside: Vec<u32> = around(k).collect();
        let apart = |a: u32, b: u32| {
            let [a, b] = [a, b].map(|k| &self.pieces[k as usize].corners);
            !a.iter().any(|c| b.iter().any(|d| c.place == d.place))
        };
        let pairs = (0..beside.len()).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| [beside[j], beside[i]]).filter(|[a, b]| apart(*a, *b));
        // Where nothing goes through these nothing goes through more of them.
        let may = |all: &Vec<u32>| self.through(all, FEW).is_none_or(|s| !s.is_empty());
        let all = Some([&[k], &beside[..]].concat()).filter(|all| beside.len() > 1 && may(all));
        let far = all.iter().map(|all| all.iter().copied().chain(all.iter().flat_map(|&o| around(o))).collect::<Vec<u32>>());
        let mut sets: Vec<Vec<u32>> = far.chain(all.clone()).chain(pairs.take(6).map(|[a, b]| vec![a, k, b])).collect();
        for s in &mut sets {
            s.sort_unstable();
            s.dedup();
        }
        sets
    }

    /// Whether these bend with it in more than a few steps and at least so far, and
    /// it is no surface that crosses itself.
    fn bends(&self, s: &Round, all: &[u32], least: f64) -> bool {
        let [x, y] = across(s.axis);
        let corners = || all.iter().flat_map(|&k| &self.pieces[k as usize].corners).map(|c| about(s.at, s.axis, c.at));
        let turns = |mut angles: Vec<f64>| {
            angles.sort_by(f64::total_cmp);
            // The widest gap is what it does not go around.
            let round = angles.iter().zip(angles.iter().cycle().skip(1)).map(|(a, b)| (b - a).rem_euclid(TAU));
            let far = TAU - round.fold(0.0, f64::max);
            // About an axis that leans a little those of one row are not all at one angle.
            angles.dedup_by(|a, b| *a - *b < far / ROW);
            angles.len() >= ROWS && far >= least
        };
        let around = || turns(corners().filter(|c| c.0[0] > self.near).map(|(_, way)| dot(way, y).atan2(dot(way, x))).collect());
        match s.outline {
            Outline::Line { .. } => around(),
            Outline::Arc { out: o, along: a, radius } => {
                let simple = o.abs() <= self.near || o > radius;
                simple && turns(corners().map(|([out, along], _)| (along - a).atan2(out - o)).collect()) && around()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::Body;
    use crate::wide::{normal, unit, wide};
    use em_base::{v3, Xf, V3};
    use em_geo::{shapes, Mesh};
    use std::f32::consts::TAU;

    /// How many faces are flat, upright, leaning, of a ball and of a ring, and how many are
    /// nets.
    fn kinds(mesh: &Mesh) -> [usize; 6] {
        let body = Body::new(mesh);
        assert!(body.is_solid());
        let skin = Skin::of(&body);
        let faces = Faces::of(&skin);
        let mut out = [0; 6];
        for s in &faces.sheets {
            out[match s {
                Sheet::Told(Surface::Flat { .. }) => 0,
                Sheet::Told(Surface::Round(Round { outline: Outline::Line { up, .. }, .. })) => 1 + (up[1].abs() > 1e-4) as usize,
                Sheet::Told(Surface::Round(Round { outline: Outline::Arc { out, .. }, .. })) => 3 + (out.abs() > 1e-4) as usize,
                Sheet::Net(_) => 5,
            }] += 1;
        }
        // Every triangle lies on its face and looks the same way.
        for (t, &f) in (0..).zip(&faces.of) {
            let Sheet::Told(s) = &faces.sheets[f as usize] else { continue };
            let c = skin.corners(t);
            assert!(c.iter().all(|c| s.off(*c).abs() <= skin.near));
            let up = normal(c);
            assert!(dot(up, up) < 1e-11 || dot(unit(up), s.up(c[0])) > 0.8, "{s:?}");
        }
        out
    }

    fn round(r: f32, n: usize) -> Vec<(f32, f32)> {
        (0..n).map(|k| (TAU * k as f32 / n as f32).sin_cos()).map(|(s, c)| (r * c, r * s)).collect()
    }

    /// A quarter of a circle in a profile.
    fn bow(x: f32, y: f32, r: f32, from: f32) -> impl Iterator<Item = (f32, f32)> {
        (0..=6).map(move |k| (from + TAU / 24.0 * k as f32).sin_cos()).map(move |(s, c)| (x + r * c, y + r * s))
    }

    #[test]
    fn a_box_with_soft_edges_has_twelve_round_ones_and_eight_corners() {
        assert_eq!(kinds(&shapes::rounded_box(v3(8.0, 4.0, 6.0), 0.5, 4)), [6, 12, 0, 8, 0, 0]);
        assert_eq!(kinds(&shapes::rounded_box(v3(8.0, 4.0, 6.0), 0.0, 1)), [6, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_plate_with_holes_has_a_round_face_in_each() {
        let hole = |x: f32| round(0.6, 24).iter().map(|p| (p.0 + x, p.1)).collect::<Vec<_>>();
        let plate = [(-5.0, -2.0), (5.0, -2.0), (5.0, 2.0), (-5.0, 2.0)];
        assert_eq!(kinds(&shapes::extrude(&plate, &[hole(-3.0), hole(0.0), hole(3.0)], 1.0, 0.0)), [6, 3, 0, 0, 0, 0]);
        // A nut has only the hole.
        assert_eq!(kinds(&shapes::extrude(&round(2.0, 6), &[round(1.0, 32)], 1.0, 0.0)), [8, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn a_bent_wire_is_two_smooth_halves_between_two_balls() {
        let turn = |k: usize| 0.05 * k as f32;
        let path: Vec<(V3, f32)> = (0..100).map(|k| (v3(turn(k).cos(), 0.1 * turn(k), turn(k).sin()), 0.12)).collect();
        assert_eq!(kinds(&shapes::tube(&path, 1.0, 24, 0.0)), [0, 0, 0, 2, 0, 2]);
    }

    #[test]
    fn what_is_turned_has_the_faces_of_its_profile() {
        assert_eq!(kinds(&shapes::sphere(2.0, 32)), [0, 0, 0, 1, 0, 0]);
        // Three triangles at the end of a small one are flat, as far as that can be told.
        assert_eq!(kinds(&shapes::sphere(0.066, 64)), [0, 0, 0, 1, 0, 0]);
        assert_eq!(kinds(&shapes::lathe(&[(0.0, 0.0), (3.0, 0.0), (2.0, 4.0), (0.0, 4.0)], 48)), [2, 0, 1, 0, 0, 0]);
        let soft: Vec<(f32, f32)> = Some((0.0, 0.0)).into_iter().chain(bow(2.5, 0.5, 0.5, -TAU / 4.0)).chain(bow(2.5, 3.5, 0.5, 0.0)).chain([(0.0, 4.0)]).collect();
        assert_eq!(kinds(&shapes::lathe(&soft, 48)), [2, 1, 0, 0, 2, 0]);
    }

    /// A few pieces of the ground of a dish hardly tell where its axis is, but those
    /// around them do.
    #[test]
    fn what_is_turned_has_one_axis_all_along() {
        let ground = (4..=40).rev().map(|k| 0.25 * k as f32).map(|r| (r, 1.0 + 0.01 * r * r));
        let outline: Vec<(f32, f32)> = [(1.0, 0.0), (10.0, 0.0)].into_iter().chain(ground).chain([(1.0, 0.0)]).collect();
        let (mut dish, lean) = (shapes::lathe(&outline, 96), Xf::rotate(v3(0.6, 0.0, 0.8), 0.7));
        dish.transform(&lean);
        assert_eq!(kinds(&dish), [1, 2, 36, 0, 0, 0]);
        // And that is the one about which it was turned.
        for s in Faces::of(&Skin::of(&Body::new(&dish))).sheets {
            let Sheet::Told(Surface::Round(r)) = s else { continue };
            let off = [0.0, 10.0].map(|y| about(r.at, r.axis, wide(lean.point(v3(0.0, y, 0.0)))).0[0]);
            assert!(off.iter().all(|o| *o < 2e-6), "{off:?}");
        }
    }

    /// Around the middle of a dome several steps are in one plane, as far as that can be told,
    /// and half way up a band the mesh looks as that does.
    #[test]
    fn what_is_all_but_level_is_round_as_well() {
        let high = |k: i32| 1.0 - 0.005 * (0.25 * k as f32).powi(2);
        let dome = (0..=12).rev().map(|k| (0.25 * k as f32, 0.5 * (high(k - k % 2) + high(k + k % 2))));
        let outline: Vec<(f32, f32)> = [(0.0, 0.0), (3.0, 0.0)].into_iter().chain(dome).collect();
        assert_eq!(kinds(&shapes::lathe(&outline, 96)), [1, 1, 6, 0, 0, 0]);
    }

    /// Three rows are on a ring by chance. About an axis that leans a little their corners are
    /// at more than three angles.
    #[test]
    fn three_rows_do_not_make_a_ring() {
        let bends = |rows: &[f32]| {
            let outline: Vec<(f32, f32)> = rows.iter().map(|a| (3.0 - a.cos(), a.sin())).collect();
            let skin = Skin::of(&Body::new(&shapes::lathe(&outline, 48)));
            let (pieces, _) = skin.pieces(&vec![false; skin.tri.len()]);
            let (patches, at) = patches(&pieces);
            let patch = Patch::new(&pieces, &patches[0], &at, skin.near);
            let ring = Round { at: [0.0; 3], axis: unit([0.003, 1.0, 0.0]), outline: Outline::Arc { out: 3.0, along: 0.0, radius: 1.0 }, hollow: true };
            patch.bends(&ring, &(0..patch.pieces.len() as u32).collect::<Vec<_>>(), TURN)
        };
        assert!(bends(&[-0.4, -0.2, 0.0, 0.2, 0.4]) && !bends(&[-0.4, 0.3, 0.4]));
    }

    /// Two rings that are all but one leave crumbs between them, which belong to the
    /// steps beside them.
    #[test]
    fn crumbs_do_not_keep_it_from_being_round() {
        let cup = [(0.0, 0.0), (3.0, 0.0), (3.4, 0.4), (3.400005, 0.400007), (3.6, 0.9), (3.7, 2.0), (0.0, 2.0)];
        assert_eq!(kinds(&shapes::lathe(&cup, 96)), [2, 0, 3, 0, 0, 0]);
    }
}
