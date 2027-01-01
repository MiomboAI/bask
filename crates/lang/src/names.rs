//! The objects a statement can speak of, and all that were ever placed.

use crate::group::{Group, Solid};
use em_base::{Aabb, Xf, V3};
use std::collections::HashMap;
use std::ops::Index;
use std::rc::Rc;

/// A placed object that later statements can refer to.
#[derive(Clone)]
pub struct Named {
    /// What the author calls it: its given name, else its kind.
    pub name: Rc<str>,
    /// What it is, whatever it is called: `apple` for `a = apple` and for
    /// `row 3 apple`, and for what is poured the liquid.
    pub kind: Rc<str>,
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
        Named { name: name.into(), kind: name.into(), solid: nothing.clone(), whole: nothing, timed: false, blends: true }
    }

    /// Extent including what stands on it.
    pub fn bounds(&self) -> Aabb {
        self.whole.bounds
    }

    /// A part of this object, seen as `outline`. Rays still meet the object
    /// as a whole.
    fn part(&self, name: &str, outline: &[V3]) -> Named {
        let solid = Solid::part(&self.whole, outline.to_vec());
        Named { name: name.into(), kind: name.into(), solid: solid.clone(), whole: solid, timed: self.timed, blends: true }
    }

    /// How many of its kind it stands for.
    pub fn count(&self) -> usize {
        self.solid.group.copies.max(1)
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
    /// What can be spoken of here but is not of this block: parts of objects,
    /// as `watch.balance`, and the thing the block stands on.
    parts: HashMap<String, Named>,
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

    /// Enter many objects that all go by the same `words`; the last one wins each word.
    pub fn enter_many(&mut self, words: &[&str], items: impl ExactSizeIterator<Item = Named>) {
        if items.len() == 0 {
            return;
        }
        self.all.reserve(items.len());
        self.all.extend(items);
        let last = self.all.len() - 1;
        self.by_word.extend(words.iter().map(|w| (w.to_string(), last)));
    }

    /// Let the thing this block stands on be spoken of as one of `words`.
    pub fn stand_on(&mut self, words: &[&str], n: &Named) {
        self.parts.extend(words.iter().map(|w| (w.to_string(), n.clone())));
    }

    /// Whether what `solid` is the body of depends on the clock.
    pub fn is_timed(&self, solid: &Rc<Solid>) -> bool {
        self.all.iter().chain(self.parts.values()).any(|n| n.timed && Rc::ptr_eq(&n.solid, solid))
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

    /// Now that everything is in place, let the parts that objects have marked
    /// be spoken of.
    pub fn name_parts(&mut self) {
        for (word, &i) in &self.by_word {
            let n = &self.all[i];
            for (part, outline) in &n.whole.group.parts {
                let name = format!("{word}.{part}");
                self.parts.insert(name.clone(), n.part(&name, outline));
            }
        }
    }

    pub fn get(&self, word: &str) -> Option<&Named> {
        self.by_word.get(word).map(|&i| &self.all[i]).or_else(|| self.parts.get(word))
    }
    pub fn contains_key(&self, word: &str) -> bool {
        self.get(word).is_some()
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.by_word.keys().chain(self.parts.keys()).map(String::as_str)
    }
    /// Every object, but not the parts.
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
        self.get(word).expect("names are looked up before they are used")
    }
}

impl Index<&String> for Names {
    type Output = Named;
    fn index(&self, word: &String) -> &Named {
        &self[word.as_str()]
    }
}
