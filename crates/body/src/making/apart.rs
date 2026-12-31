//! Which solids of a form hold together, and what of it is loose.
//!
//! What has matter in common or all but touches is one. So is what cannot get away: a pin
//! within the barrels of a hinge, a ball between two rings.

use super::form::Form;
use super::spans::Spans;
use crate::groups::Groups;
use crate::wide::W3;
use std::array::from_fn;
use std::collections::BTreeMap;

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

/// By the number of a solid, the first of those that it has matter in common with.
pub fn joined(form: &Form, all: &[Spans; 3]) -> Vec<u32> {
    let mut groups = Groups::new(form.solids);
    for [a, b] in all.iter().flat_map(|s| &s.joined) {
        groups.unite(*a, *b);
    }
    (0..form.solids as u32).map(|s| groups.first(s)).collect()
}

/// The same for those that it cannot get away from, by what is `joined`.
pub fn together(form: &Form, all: &[Spans; 3], joined: &[u32]) -> Vec<u32> {
    let mut groups = Groups::new(form.solids);
    joined.iter().zip(0..).for_each(|(first, s)| groups.unite(*first, s));
    for (a, b, wide) in all.iter().flat_map(|s| between(form, s)) {
        if wide < CLOSE {
            groups.unite(a, b);
        }
    }
    let own: Vec<u32> = (0..form.solids as u32).map(|s| groups.first(s)).collect();
    // How much of each looks each way, and how much of that has which other one before it.
    let mut looks = vec![[0u32; 6]; form.solids];
    let mut before: BTreeMap<(u32, u32), [u32; 6]> = BTreeMap::new();
    for (axis, spans) in all.iter().enumerate() {
        for (k, at) in spans.places().enumerate() {
            let line = spans.line(at);
            let of = |t: u32| own[form.solid[t as usize] as usize];
            let s = spans.all[k];
            let mut look = |own: u32, other: Option<u32>, way: usize| {
                looks[own as usize][way] += 1;
                if let Some(other) = other.filter(|o| *o != own) {
                    before.entry((own, other)).or_default()[way] += 1;
                }
            };
            look(of(s.from), (k > line.start).then(|| of(spans.all[k - 1].to)), 2 * axis);
            look(of(s.to), (k + 1 < line.end).then(|| of(spans.all[k + 1].from)), 2 * axis + 1);
        }
    }
    for held in 0..form.solids as u32 {
        let others = || before.range((held, 0)..=(held, u32::MAX));
        let sum: [u32; 6] = others().fold([0; 6], |s, (_, n)| from_fn(|k| s[k] + n[k]));
        let share = |n: &[u32; 6], way: usize| n[way] as f64 / looks[held as usize][way].max(1) as f64;
        let ways = (0..3).filter(|a| share(&sum, 2 * a) > HELD && share(&sum, 2 * a + 1) > HELD).count();
        if ways > 1 {
            for ((_, other), _) in others().filter(|(_, n)| (0..6).any(|way| share(n, way) > PART)) {
                groups.unite(held, *other);
            }
        }
    }
    (0..form.solids as u32).map(|s| groups.first(s)).collect()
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
pub fn loose(form: &Form, all: &[Spans; 3], together: &[u32]) -> Option<Loose> {
    // Lines of the first way through each, and its box.
    let mut sizes: BTreeMap<u32, (f64, W3, W3)> = BTreeMap::new();
    for s in &all[0].all {
        sizes.entry(together[form.solid[s.from as usize] as usize]).or_insert((0.0, [f64::INFINITY; 3], [f64::NEG_INFINITY; 3])).0 += s.hi - s.lo;
    }
    for (t, corners) in form.body.tri.iter().enumerate().filter(|(t, _)| form.craft[*t].is_some()) {
        if let Some((_, lo, hi)) = sizes.get_mut(&together[form.solid[t] as usize]) {
            for p in corners.map(|i| crate::wide::wide(form.body.p[i as usize])) {
                (*lo, *hi) = (from_fn(|k| lo[k].min(p[k])), from_fn(|k| hi[k].max(p[k])));
            }
        }
    }
    let mut pieces: Vec<(u32, (f64, W3, W3))> = sizes.into_iter().filter(|(_, s)| s.1[0] <= s.2[0]).collect();
    pieces.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
    let (own, (_, lo, hi)) = *pieces.get(1)?;
    let sides = all.iter().flat_map(|s| between(form, s)).map(|(a, b, wide)| (together[a as usize], together[b as usize], wide));
    let off = sides.filter(|(a, b, _)| a != b && (*a == own || *b == own)).map(|s| s.2).reduce(f64::min);
    Some(Loose { own, pieces: pieces.len(), size: from_fn(|k| hi[k] - lo[k]), at: from_fn(|k| 0.5 * (lo[k] + hi[k])), off })
}
