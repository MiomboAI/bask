//! Definitions by name, as a film knows them: those of the library, each read when somebody asks
//! for it first, and its own.

use crate::ast::{Def, Span};
use crate::index;
use crate::lexicon::Kind;
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::ops::Index;
use std::rc::Rc;

/// All definitions of one kind.
pub struct Shelf {
    kind: Kind,
    /// Those of the film. They take the place of what has the same name in the library, for the
    /// library too.
    own: BTreeMap<String, Rc<Def>>,
    /// The whole library by number, as far as it has been read. All shelves share it.
    read: Rc<[OnceCell<Rc<Def>>]>,
}

impl Shelf {
    /// Shelves for these kinds, with what the library has of them.
    pub(crate) fn of<const N: usize>(kinds: [Kind; N]) -> [Shelf; N] {
        let read: Rc<[_]> = (0..index::COUNT).map(|_| OnceCell::new()).collect();
        kinds.map(|kind| Shelf { kind, own: BTreeMap::new(), read: read.clone() })
    }

    pub(crate) fn add(&mut self, d: &Rc<Def>) {
        self.own.insert(d.name.clone(), d.clone());
    }

    /// Those of the film.
    pub(crate) fn own(&self) -> impl Iterator<Item = &Def> {
        self.own.values().map(|d| &**d)
    }

    pub fn get(&self, name: &str) -> Option<&Rc<Def>> {
        self.own.get(name).or_else(|| index::find(self.kind, name).map(|i| self.read[i].get_or_init(|| index::read(i))))
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.own.contains_key(name) || index::find(self.kind, name).is_some()
    }

    /// Every name, and where it is defined. Messages list them, so their order is always the same:
    /// those of the film by the alphabet, then those of the library as they stand in its files.
    pub fn entries(&self) -> impl Iterator<Item = (&str, Span)> {
        let others = index::names(self.kind).filter(|n| !self.own.contains_key(n.0));
        self.own.iter().map(|(n, d)| (n.as_str(), d.span)).chain(others)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries().map(|p| p.0)
    }
}

impl<S: AsRef<str> + ?Sized> Index<&S> for Shelf {
    type Output = Rc<Def>;
    fn index(&self, name: &S) -> &Rc<Def> {
        self.get(name.as_ref()).expect("names are looked up before they are used")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cache, Film};

    #[test]
    fn a_film_reads_what_it_speaks_of_and_no_more() {
        let read = |f: &Film| f.library().defs.read.iter().filter(|d| d.get().is_some()).count();
        assert_eq!(read(&Film::compile("").unwrap()), 0);
        let f = Film::compile("ball 3 brass worn\nvoid").unwrap();
        f.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let n = read(&f);
        assert!((3..20).contains(&n), "{n} definitions for a ball");
    }

    #[test]
    fn what_a_film_defines_takes_the_place_of_what_the_library_has() {
        let f = Film::compile("mat glass : metal\n  rough = .3\nmat frit : glass\nball 3").unwrap();
        let mats = &f.library().mats;
        let at: Vec<u16> = mats.entries().filter(|(name, _)| *name == "glass").map(|(_, at)| at.file).collect();
        assert_eq!((at, mats["glass"].span.file), (vec![0], 0));
        assert!(mats["metal"].span.file > 0 && mats.contains_key("frit") && !f.library().defs.contains_key("frit"));
        assert_eq!(mats.keys().count(), index::names(Kind::Material).count() + 1);
    }

    #[test]
    fn names_have_the_same_order_every_time() {
        let f = Film::compile("def mild\n  look ev 1\ndef dull\n  look ev 1\ndef harsh\n  look ev 1\ndef brisk\n  look ev 1\ndef clear\n  look ev 1").unwrap();
        let first: Vec<&str> = f.library().looks.keys().take(7).collect();
        assert_eq!(first, ["brisk", "clear", "dull", "harsh", "mild", "kodak", "fuji"]);
    }
}
