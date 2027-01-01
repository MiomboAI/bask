//! The objects of a shot as a reader is told of them: each under a name of its
//! own, and many copies of one thing as one.

use crate::build::GROUP;
use crate::group::{Group, Solid};
use crate::names::{Named, Names};
use std::collections::HashMap;

/// Up to this many objects of one name are told one by one.
pub(crate) const APART: usize = 3;

/// An object, or all copies of one.
#[derive(Clone)]
pub(crate) struct Listed {
    /// `box 2`, or `box x19` for many.
    pub name: String,
    pub it: Named,
    /// The names of all that it stands for by themselves.
    pub all: Vec<String>,
    /// Whether this entry stands for several copies gathered together.
    pub heap: bool,
}

/// Is this object there to be looked at? Scenery is not, and neither is a group
/// without a name.
pub(crate) fn shows_named(n: &Named) -> bool {
    let solid = &n.solid;
    !solid.group.set && !solid.bounds.is_empty() && *n.name != *GROUP
}

impl Listed {
    /// Is it there to be looked at? Scenery is not, and neither is a group
    /// without a name.
    pub fn shows(&self) -> bool {
        shows_named(&self.it)
    }

    /// Is there nothing of it, for now?
    pub fn is_absent(&self) -> bool {
        self.it.solid.group.is_empty()
    }

    /// Whether it is what it is `later`, and still in the same place.
    pub fn rests(&self, later: &Listed) -> bool {
        self.name == later.name && self.it.kind == later.it.kind && self.it.solid.rests(&later.it.solid)
    }

    /// Does it stand for many?
    pub fn is_heap(&self) -> bool {
        self.heap
    }
}

/// Every object there is, by itself.
pub(crate) fn numbered(names: &Names) -> Vec<Listed> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    let mut all = vec![];
    for n in names.values() {
        let k = count.entry(&n.name).or_default();
        *k += 1;
        let name = if *k == 1 { n.name.to_string() } else { format!("{} {k}", n.name) };
        all.push(Listed { all: vec![name.clone()], name, it: n.clone(), heap: false });
    }
    all
}

/// Every object there is to be looked at, by itself.
pub(crate) fn shown(names: &Names) -> Vec<Listed> {
    numbered(names).into_iter().filter(Listed::shows).collect()
}

/// Every object to be looked at, with many copies of one name gathered together
/// without numbering every copy first.
pub(crate) fn gathered_shown(names: &Names, with_all: bool) -> Vec<Listed> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    let mut kinds: Vec<Vec<(usize, &Named)>> = vec![];
    let mut index: HashMap<&str, usize> = HashMap::new();
    for n in names.values() {
        let k = count.entry(&n.name).or_default();
        *k += 1;
        if !shows_named(n) {
            continue;
        }
        let slot = *index.entry(&n.name).or_insert_with(|| {
            kinds.push(vec![]);
            kinds.len() - 1
        });
        kinds[slot].push((*k, n));
    }
    let named = |k: usize, n: &Named| if k == 1 { n.name.to_string() } else { format!("{} {k}", n.name) };
    let mut out = Vec::with_capacity(kinds.len());
    for group in kinds {
        if group.len() <= APART {
            for (k, n) in group {
                let name = named(k, n);
                let all = if with_all { vec![name.clone()] } else { vec![] };
                out.push(Listed { name, it: n.clone(), all, heap: false });
            }
        } else {
            let mut g = Group::default();
            for &(_, n) in &group {
                if !n.solid.group.is_empty() {
                    g.append(&n.solid.group, 0);
                    g.copies += n.count();
                }
            }
            let solid = Solid::new(g);
            let timed = group.iter().any(|(_, n)| n.timed);
            let it = Named { whole: solid.clone(), solid, timed, ..group[0].1.clone() };
            let all = if with_all { group.iter().map(|&(k, n)| named(k, n)).collect() } else { vec![] };
            out.push(Listed { name: format!("{} x{}", it.name, group.len()), it, all, heap: true });
        }
    }
    out
}

/// The same objects, with the many copies of one thing taken together.
pub(crate) fn gathered(things: &[Listed]) -> Vec<Listed> {
    let mut kinds: Vec<Vec<&Listed>> = vec![];
    for l in things {
        match kinds.iter_mut().find(|k| k[0].it.name == l.it.name) {
            Some(k) => k.push(l),
            None => kinds.push(vec![l]),
        }
    }
    let told = |k: Vec<&Listed>| if k.len() > APART { vec![heap(&k)] } else { k.into_iter().cloned().collect() };
    kinds.into_iter().flat_map(told).collect()
}

fn heap(copies: &[&Listed]) -> Listed {
    let mut g = Group::default();
    for l in copies.iter().filter(|l| !l.is_absent()) {
        g.append(&l.it.solid.group, 0);
        g.copies += l.it.count();
    }
    let solid = Solid::new(g);
    let timed = copies.iter().any(|l| l.it.timed);
    let it = Named { whole: solid.clone(), solid, timed, ..copies[0].it.clone() };
    Listed { name: format!("{} x{}", it.name, copies.len()), it, all: copies.iter().flat_map(|l| l.all.clone()).collect(), heap: true }
}
