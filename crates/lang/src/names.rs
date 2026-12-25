//! The objects a statement can speak of, and all that were ever placed.

use crate::group::{Group, Solid};
use em_base::{Aabb, Xf};
use std::collections::HashMap;
use std::ops::Index;
use std::rc::Rc;

/// A placed object that later statements can refer to.
#[derive(Clone)]
pub struct Named {
    /// What the author calls it: its given name, else its kind.
    pub name: Rc<str>,
    /// Its own body, without what stands on it.
    pub solid: Rc<Solid>,
    /// The same with everything that stands on it.
    pub whole: Rc<Solid>,
    pub timed: bool,
    /// Reaches into other things by nature: a cover, or a group, whose parts
    /// have names of their own.
    pub blends: bool,
}

impl Named {
    /// Stands for an object that could not be made.
    pub fn missing(name: &str) -> Named {
        let nothing = Solid::new(Group::default());
        Named { name: name.into(), solid: nothing.clone(), whole: nothing, timed: false, blends: true }
    }

    /// Extent including what stands on it.
    pub fn bounds(&self) -> Aabb {
        self.whole.bounds
    }

    /// Put something else in its place, made from what it is.
    pub fn change(&mut self, f: impl Fn(&Solid) -> Rc<Solid>) {
        let bare = Rc::ptr_eq(&self.solid, &self.whole);
        self.solid = f(&self.solid);
        self.whole = if bare { self.solid.clone() } else { f(&self.whole) };
    }
}

/// Every object of a block in the order they were made. A word stands for the
/// latest object it was used for: `mug` is the last mug.
#[derive(Clone, Default)]
pub struct Names {
    all: Vec<Named>,
    by_word: HashMap<String, usize>,
}

impl Names {
    pub fn new() -> Names {
        Names::default()
    }

    /// Enter an object under all the `words` it goes by.
    pub fn enter(&mut self, words: &[&str], n: Named) {
        self.by_word.extend(words.iter().map(|w| (w.to_string(), self.all.len())));
        self.all.push(n);
    }

    /// Add what another block made; its words win.
    pub fn extend(&mut self, o: &Names) {
        let base = self.all.len();
        self.all.extend(o.all.iter().cloned());
        self.by_word.extend(o.by_word.iter().map(|(w, i)| (w.clone(), base + i)));
    }

    /// No longer let anything be called by `word`.
    pub fn forget(&mut self, word: &str) {
        self.by_word.remove(word);
    }

    pub fn get(&self, word: &str) -> Option<&Named> {
        self.by_word.get(word).map(|&i| &self.all[i])
    }
    pub fn contains_key(&self, word: &str) -> bool {
        self.by_word.contains_key(word)
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.by_word.keys()
    }
    pub fn values(&self) -> impl Iterator<Item = &Named> {
        self.all.iter()
    }
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Named> {
        self.all.iter_mut()
    }

    pub fn transform(&mut self, m: &Xf) {
        for n in &mut self.all {
            n.change(|s| s.moved(m));
        }
    }
}

impl Index<&str> for Names {
    type Output = Named;
    fn index(&self, word: &str) -> &Named {
        &self.all[self.by_word[word]]
    }
}

impl Index<&String> for Names {
    type Output = Named;
    fn index(&self, word: &String) -> &Named {
        &self[word.as_str()]
    }
}
