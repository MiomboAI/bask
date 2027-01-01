//! Which solids of a form hold together, and what of it is loose.
//!
//! What has matter in common or all but touches is one. So is what cannot get away: a pin
//! within the barrels of a hinge, a ball between two rings.

use super::cells::{Cells, Marks};
use super::form::Form;
use super::near::are_apart;
use super::spans::{laid, Grid, Spans};
use super::tree::Tree;
use crate::groups::Groups;
use crate::wide::{dot, normal, six_volumes, sub, wide, W3};
use std::array::from_fn;
use std::collections::{BTreeMap, BTreeSet};

/// Closer than this, cm, is as good as touching.
const CLOSE: f64 = 0.02;
/// Something is held one way if so much of what looks that way has another solid before it,
/// and by that solid if so much has.
const HELD: f64 = 0.15;
const PART: f64 = 0.1;

#[derive(Clone, Debug)]
pub struct Loose {
    /// The number that all solids of it are told by.
    pub own: u32,
    /// How many there are in all that do not hang together.
    pub pieces: usize,
    /// The largest of them but one: its size, where its middle is, and how far it is from
    /// others, if one looks at another.
    pub size: W3,
    pub at: W3,
    pub off: Option<f64>,
}

/// A few lines, so many each way, tell of most solids whether they have matter in common, and
/// some whether one is held by others, if at least so many of these meet it.
const FEW: usize = 6;
const SOME: usize = 32;
const MET: u32 = 200;

/// Boxes around some of the solids of a form, by the first of each.
type Boxes = Vec<(u32, [W3; 2])>;

/// By the number of a solid, the first of those that it has matter in common with. Of some it is
/// `known` by then that they are together, by the first of them, and nobody asks again.
pub fn joined(tree: &Tree, grids: &[Grid; 3], known: &[u32]) -> Vec<u32> {
    let form = tree.form;
    let mut groups = groups(known);
    if form.solids > 1 {
        let boxes = form.boxes();
        let mut near = meeting(&(0..).zip(boxes.iter().copied()).collect(), form.touch);
        near.retain(|(a, b, _)| groups.first(*a) != groups.first(*b));
        let mut unite = |near: &[(u32, u32, [W3; 2])], some: usize| {
            let mut marks = grids.each_ref().map(|g| Marks::none(g.many));
            for (_, _, both) in near {
                (0..3).for_each(|k| grids[k].through(*both, some, &mut marks[k]));
            }
            laid(form, grids, marks, |spans| spans.joined.clone()).into_iter().flatten().for_each(|[a, b]| groups.unite(a, b));
            near.iter().filter(|(a, b, _)| groups.first(*a) != groups.first(*b)).copied().collect::<Vec<_>>()
        };
        near = unite(&near, FEW);
        if !near.is_empty() {
            // If no face of one is at one of the other they are apart, unless one is within the
            // other.
            let touching = beside(tree, form.touch);
            let may_hold = |a: u32, b: u32| holds(boxes[a as usize], boxes[b as usize]) && is_around(tree, a, b);
            near.retain(|(a, b, _)| touching.contains(&(*a, *b)) || may_hold(*a, *b) || may_hold(*b, *a));
            unite(&near, usize::MAX);
        }
    }
    firsts(&mut groups, form)
}

/// Is a box in another?
fn holds([lo, hi]: [W3; 2], [from, to]: [W3; 2]) -> bool {
    (0..3).all(|k| lo[k] <= from[k] && to[k] <= hi[k])
}

/// Is there any of the first of two solids on one way out from the second? If they are apart
/// and there is none, that is not within the first.
fn is_around(tree: &Tree, around: u32, own: u32) -> bool {
    let form = tree.form;
    let Some(t) = form.solid.iter().position(|s| *s == own) else { return false };
    let from = wide(form.body.p[form.body.tri[t][0] as usize]);
    tree.along(from, [0.577_3, 0.211_7, 0.788_6]).iter().any(|(_, t)| form.solid[*t as usize] == around)
}

/// Which two solids have faces that are as near to each other as this.
fn beside(tree: &Tree, near: f64) -> BTreeSet<(u32, u32)> {
    let mut found = BTreeSet::new();
    let solid = |t: u32| tree.form.solid[t as usize];
    tree.walk(&mut found, |_, a, b| a.meet(b, near as f32) & a.differ(b), |found, two| {
        let [a, b] = two.map(solid);
        let ends = (a.min(b), a.max(b));
        if a != b && !found.contains(&ends) && !are_apart(two.map(|t| tree.form.body.tri[t as usize].map(|i| wide(tree.form.body.p[i as usize]))), near) {
            found.insert(ends);
        }
    });
    found
}

fn groups(first: &[u32]) -> Groups {
    let mut groups = Groups::new(first.len());
    first.iter().zip(0..).for_each(|(first, s)| groups.unite(*first, s));
    groups
}

fn firsts(groups: &mut Groups, form: &Form) -> Vec<u32> {
    (0..form.solids as u32).map(|s| groups.first(s)).collect()
}

/// The box around all solids that have the same first one.
fn boxes(form: &Form, first: &[u32]) -> Boxes {
    let own = |s: u32| first[s as usize] == s;
    let mut all: Vec<[W3; 2]> = form.boxes();
    for s in (0..all.len()).filter(|s| !own(*s as u32)) {
        let [lo, hi] = all[s];
        let to = &mut all[first[s] as usize];
        *to = [from_fn(|k| to[0][k].min(lo[k])), from_fn(|k| to[1][k].max(hi[k]))];
    }
    (0..).zip(all).filter(|(s, _)| own(*s)).collect()
}

/// Those that come as near to each other as this, and the box that they have in common then.
fn meeting(all: &Boxes, near: f64) -> Vec<(u32, u32, [W3; 2])> {
    let mut order: Vec<&(u32, [W3; 2])> = all.iter().collect();
    order.sort_by(|a, b| a.1[0][0].total_cmp(&b.1[0][0]));
    let mut found = vec![];
    for (k, (a, [lo, hi])) in order.iter().enumerate() {
        for (b, [from, to]) in order[k + 1..].iter().take_while(|b| b.1[0][0] <= hi[0] + near) {
            if (1..3).all(|k| lo[k] <= to[k] + near && from[k] <= hi[k] + near) {
                // Where they are apart it is what lies between them.
                let both = [from_fn(|k| lo[k].max(from[k]).min(hi[k].min(to[k]))), from_fn(|k| hi[k].min(to[k]).max(lo[k].max(from[k])))];
                found.push((*a.min(b), *a.max(b), both));
            }
        }
    }
    found
}

/// The same for those that it cannot get away from, by what is `joined`.
pub fn together(tree: &Tree, grids: &[Grid; 3], joined: &[u32]) -> Vec<u32> {
    let form = tree.form;
    let mut groups = groups(joined);
    let mut marks = grids.each_ref().map(|g| Marks::none(g.many));
    let near: BTreeSet<(u32, u32)> = beside(tree, CLOSE).into_iter().map(|(a, b)| [a, b].map(|s| joined[s as usize])).map(|[a, b]| (a.min(b), a.max(b))).collect();
    for (_, _, both) in meeting(&boxes(form, joined), CLOSE).into_iter().filter(|(a, b, _)| near.contains(&(*a, *b))) {
        (0..3).for_each(|k| grids[k].through(both, usize::MAX, &mut marks[k]));
    }
    let close = |spans: &Spans| between(form, spans).filter(|(a, b, wide)| *wide < CLOSE && joined[*a as usize] != joined[*b as usize]).map(|(a, b, _)| (a, b)).collect::<Vec<_>>();
    laid(form, grids, marks, close).into_iter().flatten().for_each(|(a, b)| groups.unite(a, b));
    let own = firsts(&mut groups, form);
    // What has nothing before it on both sides of two axes at least is not held.
    let all = boxes(form, &own);
    let sides = |(s, [lo, hi]): &(u32, [W3; 2])| -> [bool; 3] {
        from_fn(|a| {
            let over = all.iter().filter(|(o, b)| o != s && (0..3).all(|k| k == a || b[0][k] <= hi[k] && lo[k] <= b[1][k]));
            over.fold([false; 2], |[below, above], (_, b)| [below || b[0][a] < hi[a], above || b[1][a] > lo[a]]) == [true; 2]
        })
    };
    let mut asked: Vec<_> = all.iter().map(|b| (*b, sides(b))).filter(|(_, sides)| is_two(sides)).collect();
    // Of most a few lines tell that they are not, and only of what is has one to know who it is
    // that holds it.
    for (some, much, met) in [(SOME, 0.5 * HELD, MET), (usize::MAX, HELD, 0)] {
        let before = Before::of(form, grids, &own, &asked, some);
        asked.retain(|((s, _), _)| before.holds(*s, much, met));
    }
    asked.iter_mut().for_each(|a| a.1 = [true; 3]);
    let before = Before::of(form, grids, &own, &asked, usize::MAX);
    for ((s, _), _) in asked {
        before.others(s).filter(|(_, n)| (0..6).any(|way| before.share(s, n, way) > PART)).for_each(|(other, _)| groups.unite(s, other));
    }
    firsts(&mut groups, form)
}

fn is_two(axes: &[bool; 3]) -> bool {
    axes.iter().filter(|a| **a).count() > 1
}

/// How much of a thing looks each way, below and above along each axis, and how much of that has
/// which other one before it, both in lines.
struct Before {
    looks: Vec<[u32; 6]>,
    of: BTreeMap<(u32, u32), [u32; 6]>,
}

impl Before {
    /// For those that are `asked` for, by their first solids and the boxes around them, only along
    /// the axes that are said there, and by about `some` lines each way.
    fn of(form: &Form, grids: &[Grid; 3], first: &[u32], asked: &[((u32, [W3; 2]), [bool; 3])], some: usize) -> Before {
        let mut before = Before { looks: vec![[0; 6]; form.solids], of: BTreeMap::new() };
        for (axis, grid) in grids.iter().enumerate() {
            let mut marks = Marks::none(grid.many);
            asked.iter().filter(|(_, axes)| axes[axis]).for_each(|((_, own), _)| grid.through(*own, some, &mut marks));
            let cells = Cells::from(marks);
            let spans = Spans::of(form, grid, &cells);
            for (k, at) in spans.places().enumerate() {
                let line = spans.line(at);
                let of = |t: u32| first[form.solid[t as usize] as usize];
                let s = spans.all[k];
                let mut look = |own: u32, other: Option<u32>, way: usize| {
                    before.looks[own as usize][way] += 1;
                    if let Some(other) = other.filter(|o| *o != own) {
                        before.of.entry((own, other)).or_default()[way] += 1;
                    }
                };
                look(of(s.from), (k > line.start).then(|| of(spans.all[k - 1].to)), 2 * axis);
                look(of(s.to), (k + 1 < line.end).then(|| of(spans.all[k + 1].from)), 2 * axis + 1);
            }
        }
        before
    }

    fn others(&self, own: u32) -> impl Iterator<Item = (u32, &[u32; 6])> {
        self.of.range((own, 0)..=(own, u32::MAX)).map(|((_, other), n)| (*other, n))
    }

    /// Which part of what of it looks one way `n` lines are.
    fn share(&self, own: u32, n: &[u32; 6], way: usize) -> f64 {
        n[way] as f64 / self.looks[own as usize][way].max(1) as f64
    }

    /// Has more than so much of it another before it both ways along two axes at least? It may
    /// have along those where less than `met` of it was seen.
    fn holds(&self, own: u32, much: f64, met: u32) -> bool {
        let sum: [u32; 6] = self.others(own).fold([0; 6], |s, (_, n)| from_fn(|k| s[k] + n[k]));
        let may = |way: &usize| self.looks[own as usize][*way] < met || self.share(own, &sum, *way) > much;
        is_two(&from_fn(|a| [2 * a, 2 * a + 1].iter().all(may)))
    }
}

/// The solids on both sides of every gap that is there along the lines, and how wide it is.
fn between<'a>(form: &'a Form, spans: &'a Spans) -> impl Iterator<Item = (u32, u32, f64)> + 'a {
    let solid = |t: u32| form.solid[t as usize];
    spans.places().enumerate().filter(|(k, at)| k + 1 < spans.line(*at).end).map(move |(k, _)| {
        let (a, b) = (spans.all[k], spans.all[k + 1]);
        (solid(a.to), solid(b.from), b.lo - a.hi)
    })
}

/// What does not hang together with the largest piece, if somebody makes it.
pub fn loose(form: &Form, grids: &[Grid; 3], together: &[u32]) -> Option<Loose> {
    // How large each is, inside and outside, and the box around what of it is made.
    let mut sizes = vec![(0.0, 0.0, [f64::INFINITY; 3], [f64::NEG_INFINITY; 3]); form.solids];
    for ((t, solid), craft) in form.body.tri.iter().zip(&form.solid).zip(&form.craft) {
        let (volume, area, lo, hi) = &mut sizes[together[*solid as usize] as usize];
        let corners = t.map(|i| wide(form.body.p[i as usize]));
        let across = normal(corners);
        *volume += six_volumes(corners.map(|p| sub(p, form.lo))) / 6.0;
        *area += 0.5 * dot(across, across).sqrt();
        for p in corners.iter().filter(|_| craft.is_some()) {
            (*lo, *hi) = (from_fn(|k| lo[k].min(p[k])), from_fn(|k| hi[k].max(p[k])));
        }
    }
    // Crumbs with nothing in them are no pieces.
    let mut pieces: Vec<_> = (0..).zip(sizes).filter(|(_, (volume, area, lo, hi))| lo[0] <= hi[0] && *volume > form.touch * area).collect();
    pieces.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
    let (own, (_, _, lo, hi)) = *pieces.get(1)?;
    // It is seen from others only where these are before it.
    let mut marks = grids.each_ref().map(|g| Marks::none(g.many));
    let all = boxes(form, together);
    let (_, [lo_own, hi_own]) = all[all.partition_point(|b| b.0 < own)];
    for (_, [from, to]) in all.iter().filter(|(s, _)| *s != own) {
        for a in (0..3).filter(|a| (0..3).all(|k| k == *a || from[k] <= hi_own[k] && lo_own[k] <= to[k])) {
            grids[a].through([from_fn(|k| lo_own[k].max(from[k])), from_fn(|k| hi_own[k].min(to[k]))], usize::MAX, &mut marks[a]);
        }
    }
    let off = |spans: &Spans| between(form, spans).map(|(a, b, wide)| (together[a as usize], together[b as usize], wide)).filter(|(a, b, _)| a != b && (*a == own || *b == own)).map(|s| s.2).reduce(f64::min);
    let off = laid(form, grids, marks, off).into_iter().flatten().reduce(f64::min);
    Some(Loose { own, pieces: pieces.len(), size: from_fn(|k| hi[k] - lo[k]), at: from_fn(|k| 0.5 * (lo[k] + hi[k])), off })
}
