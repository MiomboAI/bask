//! What things are made of by what is said of them.
//!
//! A line may give a whole thing another material, a setting or a treatment.
//! That holds for all of it that is made of the thing's own material, as though
//! this had been so from the start, and for everything in a thing that has no
//! material of its own. What a part says of itself stays. What is said of a
//! group, or of things in a row, holds for each of them that says nothing else.

use crate::material::MatRef;
use em_base::hash;
use std::collections::{BTreeMap, HashMap};

/// Material used when nothing names one.
pub(crate) const PLAIN: &str = "matte";

/// Materials as they are inside the definition that is being built.
#[derive(Clone, Default)]
pub(crate) struct Skin {
    /// Worn by all that names no material.
    main: Option<MatRef>,
    /// Materials that go by a name of their own here.
    parts: HashMap<String, MatRef>,
    /// What is said of a material wherever it is named, and of all others.
    of: BTreeMap<String, MatRef>,
    others: MatRef,
    /// What the lines above say of the things in their block.
    block: MatRef,
}

impl Skin {
    pub fn main(&self) -> MatRef {
        self.main.clone().unwrap_or_else(|| MatRef::named(PLAIN))
    }

    /// The material that has this name in the definition.
    pub fn part(&self, name: &str) -> Option<&MatRef> {
        self.parts.get(name)
    }

    pub fn set_part(&mut self, name: &str, m: MatRef) {
        self.parts.insert(name.into(), m);
    }

    pub fn parts(&self) -> impl Iterator<Item = (&String, &MatRef)> {
        self.parts.iter()
    }

    /// A material that is named here, with what is said of all that is made
    /// of it.
    pub fn dress(&self, m: MatRef) -> MatRef {
        let said = self.of.get(&m.name).unwrap_or(&self.others);
        m.told(said)
    }

    /// What something is made of that names the material `own`, or none.
    pub fn wear(&self, own: Option<MatRef>) -> MatRef {
        own.map_or_else(|| self.main(), |m| self.block.then(&m))
    }

    /// Is there anything that is said of what is made now?
    pub fn says_more(&self) -> bool {
        !self.others.is_empty() || !self.block.is_empty() || self.of.values().any(|m| !m.is_empty())
    }

    /// In the block of a line that says `told` of all that stands there.
    pub fn under(&self, told: &MatRef) -> Skin {
        Skin { main: Some(self.main().told(told)), block: self.block.then(told), ..self.clone() }
    }

    /// What is said around a thing made of `base`, or of nothing in particular,
    /// that holds for it when its own line says `told`.
    pub fn around(&self, base: Option<&MatRef>, told: &MatRef) -> MatRef {
        // Another material that is named has been dressed where it stood.
        match told.name.is_empty() {
            true => base.and_then(|b| self.of.get(&b.name)).unwrap_or(&self.others).then(&self.block),
            false => self.block.clone(),
        }
    }

    /// Inside that thing, with `around` as it is by now.
    pub fn inside(&self, base: Option<&MatRef>, around: &MatRef, told: &MatRef) -> Skin {
        let all = around.then(told);
        let mut of = self.of.clone();
        let Some(base) = base else {
            // It has no material of its own, so all of it is meant.
            if told.name.is_empty() {
                of.values_mut().for_each(|m| *m = m.then(&self.block).then(told));
            } else {
                of.clear();
            }
            return Skin { main: Some(self.main().told(told)), of, others: all, ..Skin::default() };
        };
        let main = base.clone().told(&all);
        if of.contains_key(&base.name) || !self.others.is_empty() || !all.is_empty() {
            of.insert(base.name.clone(), all);
        }
        // Other materials in there are its own affair: as if it had been said
        // on its line.
        Skin { main: Some(main), of, ..Skin::default() }
    }

    /// Key for what is said beyond the main material and the parts.
    pub fn key(&self) -> Option<u64> {
        let named = |k: u64, (n, m): (&String, &MatRef)| hash::combine64(hash::combine64(k, hash::bytes64(n.as_bytes())), m.key());
        self.says_more().then(|| self.of.iter().fold(self.others.key(), named))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cache, Film};
    use em_scene::Slot;
    use std::collections::BTreeSet;

    /// The materials of everything in a film, with `!` if it is all red.
    fn worn(src: &str) -> BTreeSet<String> {
        let film = Film::compile(src).unwrap_or_else(|e| panic!("{src}\n{e:?}"));
        let faults = film.proofread();
        assert!(faults.is_empty(), "{src}\n{faults:?}");
        let scene = film.stage(0, Cache::default()).unwrap().scene(0).unwrap();
        let red = |m: &em_scene::Material| {
            let c = m.program.eval(1, |_, _| 0.4);
            let first = m.slots.iter().position(|s| *s == Slot::ColorR);
            first.is_some_and(|i| c[i][0] > 0.3 && c[i + 1][0] < 0.02 && c[i + 2][0] < 0.02)
        };
        let name = |m: &std::sync::Arc<em_scene::Material>| format!("{}{}", m.name, if red(m) { "!" } else { "" });
        scene.items.iter().flat_map(|i| i.materials.iter().map(name)).collect()
    }

    fn told(src: &str) -> Vec<String> {
        Film::compile(src).map_or_else(|e| e, |f| f.proofread()).into_iter().map(|e| e.to_string()).collect()
    }

    /// A chest of which the lid names its material, the lock another, and the
    /// handle has a colour of its own.
    const CHEST: &str = "def lock : steel clean\n  box 1\ndef chest : steel clean\n  box 4\n  ball 1 steel clean\n  ball 1 gold clean\n  lock\n  box 1 color #00f\n";

    fn check(def: &str, lines: &[(&str, &str)]) {
        for (line, answer) in lines {
            let all = worn(&format!("{def}{line}\nvoid"));
            assert_eq!(all.into_iter().collect::<Vec<_>>().join(" "), *answer, "{line}");
        }
    }

    #[test]
    fn what_is_said_of_a_thing_holds_for_all_that_is_made_of_its_material() {
        check(CHEST, &[
            ("chest", "gold steel"),
            ("chest #f00", "gold steel steel!"),
            ("chest copper", "copper gold"),
            ("chest copper #f00", "copper copper! gold"),
        ]);
        // The handle is blue in all of them.
        assert!(worn(&format!("{CHEST}chest #f00\nvoid")).contains("steel"));
    }

    #[test]
    fn what_is_said_of_a_thing_without_a_material_holds_for_all_of_it() {
        let def = "def pair\n  ball 1 steel clean\n  ball 1 gold clean\n  box 1\n";
        check(def, &[("pair #f00", "gold! matte! steel!"), ("pair copper", "copper")]);
        // A thing inside of a thing that has none either.
        check(&format!("{def}def two\n  pair\n  ball 2 copper clean\n"), &[("two #f00", "copper! gold! matte! steel!"), ("two", "copper gold matte steel")]);
        // What it says of its parts itself is not to be changed from outside.
        assert!(told(&format!("{def}def two\n  pair #00f\ntwo #f00"))[0].contains("'#f00' would change nothing of two"));
    }

    #[test]
    fn what_is_said_of_a_group_holds_for_what_says_nothing_else() {
        check(CHEST, &[
            ("group #f00\n  box 1\n  lock", "matte! steel!"),
            ("group #f00\n  box 1\n  lock gold\n  ball 1 copper clean", "copper gold matte!"),
            ("group gold clean\n  box 1\n  lock", "gold"),
        ]);
        check("def slab : steel clean\n  box 1\n", &[("row 3 #f00 slab", "steel!"), ("row 3 slab #f00", "steel!"), ("row 3 #f00\n  slab", "steel!")]);
    }

    #[test]
    fn what_would_change_nothing_is_refused() {
        let all = told(&format!("{CHEST}def plain\n  chest\ngroup dusty\n  ball 1 gold\ngroup #f00\n  ball 1 gold\nchest copper board 40\nflame wet"));
        assert_eq!(all.len(), 3, "{all:?}");
        assert!(all[0].starts_with("13:7") && all[0].contains("'#f00' would change nothing"), "{all:?}");
        assert!(all[1].starts_with("15:14") && all[1].contains("chest does not know 'board'"), "{all:?}");
        assert!(all[2].starts_with("16:7") && all[2].contains("'wet' would change nothing of flame (it takes h draught lean)"), "{all:?}");
    }
}
