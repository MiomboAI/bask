//! What there is to know about a word of the library. It is read from the
//! word's definition and the comment above that, and for a thing also from the
//! thing itself, built as it is when nothing more is said about it.

use crate::ast::{Arg, Def, Expr, Span, OFF};
use crate::build::{Cache, Library, KINDS};
use crate::bunch::CUT;
use crate::eval::{Env, COLORS};
use crate::film::Film;
use crate::meant::closeness;
use crate::shelf::Shelf;
use crate::survey::{hue, matters};
use crate::value::Val;
use crate::vista::{COARSE, CROWD};
use em_base::V3;
use std::rc::Rc;

/// A file of the library: what it is about, and its text.
pub(crate) type File = (&'static str, &'static str);

/// About so many letters of a comment say what something is; the rest is for
/// those who work on it.
const GIST: usize = 170;
/// Words offered in place of one that does not exist.
const LIKE: usize = 6;
/// Parameters by which a definition talks to the program: they are not for an
/// author to set.
const INNER: [&str; 4] = [KINDS, CUT, COARSE, CROWD];

pub(crate) fn is_inner(name: &str) -> bool {
    INNER.contains(&name)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Thing,
    Material,
    Treatment,
    Place,
    Light,
    Look,
    Color,
}

/// One meaning of a word.
pub struct Entry {
    pub kind: Kind,
    /// The first sentences of the comment above its definition.
    pub about: String,
    /// The material that this one is a kind of.
    pub parent: Option<String>,
    pub takes: Vec<Setting>,
    /// Of a thing that stands somewhere.
    pub built: Option<Built>,
}

/// Something that can be said about a thing, a material, a place. Things take
/// numbers and texts without a name too, in this order.
pub struct Setting {
    pub name: String,
    pub takes: Takes,
    /// What holds if it is not given: a value as one would write it, or a
    /// colour in a word.
    pub default: String,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Takes {
    Number,
    Text,
    Color,
    Material,
    /// Nothing: its name alone turns it on.
    Word,
}

/// A thing as it stands there.
pub struct Built {
    /// Width, height and depth, cm.
    pub size: V3,
    /// Its materials, the one that shows most first and with its colour.
    pub of: Vec<String>,
}

/// Every meaning of `word`.
pub(crate) fn explain(lib: &Library, files: &[File], word: &str) -> Vec<Entry> {
    let color = COLORS.iter().find(|c| c.0 == word).map(|c| Entry {
        kind: Kind::Color,
        about: format!("#{:06x}", c.1),
        parent: None,
        takes: vec![],
        built: None,
    });
    let known = defined(lib).into_iter().filter_map(|(kind, all)| Some((kind, all.get(word)?)));
    let entry = |(kind, def): (Kind, &Rc<Def>)| Entry {
        kind,
        about: gist(&comment(files, def.span)),
        parent: if kind == Kind::Material { origin(lib, word).map(str::to_string) } else { None },
        takes: settings(lib, kind, def),
        built: if kind == Kind::Thing { built(word) } else { None },
    };
    known.filter(|_| !private(word)).map(entry).chain(color).collect()
}

/// What a material is a kind of. To explain the word takes longer: a thing may be called so too,
/// and is built then.
pub(crate) fn origin<'a>(lib: &'a Library, material: &str) -> Option<&'a str> {
    let def = lib.mats.get(material).filter(|_| !private(material))?;
    parent(lib, def).map(|p| p.name.as_str()).filter(|n| !private(n))
}

/// Words that may have been meant: spelt nearly like it, a part of it or the
/// other way round, or explained by means of it.
pub(crate) fn like<'a>(lib: &'a Library, files: &[File], word: &str) -> Vec<&'a str> {
    let word = word.to_lowercase();
    let one = |w: &str| w.trim_end_matches('s').to_lowercase();
    let meant = one(&word);
    let rank = |name: &str, at: Span| {
        let within = word.len() > 2 && name.contains(&word) || name.len() > 2 && word.contains(name);
        let said = || !meant.is_empty() && gist(&comment(files, at)).split(|c: char| !c.is_alphanumeric()).any(|w| one(w) == meant);
        closeness(&word, name).or(within.then_some(10)).or_else(|| said().then_some(20))
    };
    let all = defined(lib).into_iter().flat_map(|(_, all)| all.entries()).filter(|(name, _)| !private(name));
    let mut near: Vec<(usize, &str)> = all.filter_map(|(name, at)| Some((rank(name, at)?, name))).collect();
    near.sort();
    near.dedup();
    near.into_iter().map(|n| n.1).take(LIKE).collect()
}

/// The number of the file in which a word is defined, 0 for the film.
pub(crate) fn file(lib: &Library, kind: Kind, word: &str) -> Option<usize> {
    let shelf = defined(lib).into_iter().find(|(k, _)| *k == kind)?.1;
    let at = shelf.entries().find(|e| e.0 == word)?.1;
    Some(at.file as usize)
}

/// Names of use only within the library.
fn private(name: &str) -> bool {
    name.starts_with('_')
}

fn defined(lib: &Library) -> [(Kind, &Shelf); 6] {
    [
        (Kind::Thing, &lib.defs),
        (Kind::Material, &lib.mats),
        (Kind::Treatment, &lib.mods),
        (Kind::Place, &lib.sets),
        (Kind::Light, &lib.fixtures),
        (Kind::Look, &lib.looks),
    ]
}

fn parent<'a>(lib: &'a Library, def: &Def) -> Option<&'a Rc<Def>> {
    match &def.base.first()?.e {
        Expr::Name(n) => lib.mats.get(n),
        _ => None,
    }
}

fn settings(lib: &Library, kind: Kind, def: &Rc<Def>) -> Vec<Setting> {
    let mut all: Vec<(&str, Option<&Expr>)> = own(def).collect();
    match kind {
        // All that can follow a treatment is one amount.
        Kind::Treatment => all.truncate(1),
        // A material hands on what it does not know itself to its parent,
        // which it has given some values of its own.
        Kind::Material => {
            let mut given = vec![];
            let mut next = Some(def);
            while let Some(child) = next {
                given.extend(child.base.windows(2).filter_map(|w| match w {
                    [Arg { e: Expr::Name(n), .. }, value] => Some((n.as_str(), &value.e)),
                    _ => None,
                }));
                next = parent(lib, child);
                for (name, default) in next.into_iter().flat_map(|p| own(p)) {
                    if !all.iter().any(|a| a.0 == name) {
                        all.push((name, given.iter().find(|g| g.0 == name).map(|g| g.1).or(default)));
                    }
                }
            }
        }
        _ => {}
    }
    let told = |(name, default): (&str, Option<&Expr>)| {
        let (takes, default) = default.map_or((Takes::Number, String::new()), |e| judged(lib, e));
        Setting { name: name.into(), takes, default }
    };
    all.into_iter().map(told).collect()
}

/// The parameters of a definition that mean something to an author.
fn own(def: &Def) -> impl Iterator<Item = (&str, Option<&Expr>)> {
    def.params.iter().filter(|p| !is_inner(&p.name)).map(|p| (p.name.as_str(), p.default.as_ref()))
}

/// Is this the default of something that is not there until it is named?
pub(crate) fn may_be_off(default: &Expr) -> bool {
    matches!(default, Expr::Name(n) if n == OFF) || default.usual().is_some()
}

/// What a setting takes, judged by its default, and how to tell that.
fn judged(lib: &Library, default: &Expr) -> (Takes, String) {
    let value = |e: &Expr, seed: u64| {
        let mut env = Env::default();
        env.seed = seed;
        env.value(e, Span::default()).ok()
    };
    let plain = |v: &Val| v.nums().map_or(String::new(), |n| n.iter().map(f32::to_string).collect::<Vec<_>>().join(","));
    match default {
        Expr::Name(n) if n == OFF => return (Takes::Word, String::new()),
        e if e.usual().is_some() => return (Takes::Number, format!("{OFF}|{}", e.usual().map_or(String::new(), |e| judged(lib, e).1))),
        Expr::Name(n) if lib.mats.contains_key(n) => return (Takes::Material, n.clone()),
        Expr::Range(a, b) => {
            let ends = [a, b].map(|e| value(e, 0).map_or(String::new(), |v| plain(&v)));
            return (Takes::Number, ends.join(".."));
        }
        _ => {}
    }
    match (value(default, 1), value(default, 2)) {
        (Some(Val::Text(s)), _) => (Takes::Text, format!("\"{s}\"")),
        (Some(v @ Val::Color(_)), _) => (Takes::Color, v.v3().map_or("", hue).into()),
        (Some(a), Some(b)) if plain(&a) == plain(&b) => (Takes::Number, plain(&a)),
        (Some(_), Some(_)) => (Takes::Number, "by chance".into()),
        // It follows from the others, as is written there.
        _ => (Takes::Number, default.to_string()),
    }
}

/// The thing `name` by itself.
fn built(name: &str) -> Option<Built> {
    let film = Film::compile(&format!("void\n{name} at 0,0 turn 0\nshot 1s")).ok()?;
    let shot = film.stage(0, Cache::default()).ok()?.survey().ok()?;
    let seen = shot.sights.first()?;
    let more = matters(&shot.scene).into_iter().filter(|m| seen.stuff.rsplit(' ').next() != Some(m));
    Some(Built { size: seen.size, of: std::iter::once(seen.stuff.clone()).chain(more).collect() })
}

/// The comment right above a definition; the heading of a section is none.
fn comment(files: &[File], at: Span) -> String {
    let Some((_, text)) = (at.file as usize).checked_sub(1).and_then(|i| files.get(i)) else { return String::new() };
    let above: Vec<&str> = text.lines().take(at.line as usize - 1).collect();
    let own = above.iter().rev().map_while(|l| l.strip_prefix("//")).take_while(|l| !l.starts_with(" ---"));
    let mut own: Vec<&str> = own.map(str::trim).collect();
    own.reverse();
    own.join(" ")
}

/// Whole sentences from the start of a comment, one at least.
fn gist(comment: &str) -> String {
    let ends = |mark: &'static str| comment.match_indices(mark).map(|(i, _)| i + 1);
    let end = ends(". ").chain(ends("? ")).chain([comment.len()]).fold((usize::MAX, 0), |(first, last), i| {
        (first.min(i), if i <= GIST { last.max(i) } else { last })
    });
    comment[..end.1.max(end.0)].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> Film {
        Film::compile("").unwrap()
    }

    #[test]
    fn a_word_is_explained_in_every_meaning_it_has() {
        let f = film();
        let all = f.explain("bottle");
        assert_eq!(all.iter().map(|e| e.kind).collect::<Vec<_>>(), [Kind::Thing, Kind::Material]);
        assert_eq!((all[0].parent.as_deref(), all[1].parent.as_deref()), (None, Some("glass")));
        let built = all[0].built.as_ref().unwrap();
        assert!((built.size.y - 30.0).abs() < 1.5 && built.of.len() > 1, "{:?} {:?}", built.size, built.of);
        assert!(all[1].built.is_none());
        assert_eq!(["bottle", "glass", "mustard", "_ivory"].map(|word| f.origin(word)), [Some("glass"), None, None, None]);
        assert_eq!((f.explain("mustard")[0].kind, f.explain("mustard")[0].about.as_str()), (Kind::Color, "#c29a2c"));
        assert!(f.explain("_ivory").is_empty() && f.explain("qwrtz").is_empty());
    }

    #[test]
    fn what_a_word_takes_is_judged_by_the_defaults() {
        let f = film();
        let of = |word: &str, name: &str| {
            let s = f.explain(word).remove(0).takes.into_iter().find(|s| s.name == name);
            s.map(|s| (s.takes, s.default))
        };
        let is = |t: Takes, d: &str| Some((t, d.to_string()));
        assert_eq!(of("bottle", "say"), is(Takes::Text, "\"Beaumont\""));
        assert_eq!(of("book", "h"), is(Takes::Number, "2.2..3.6"));
        assert_eq!(of("book", "cover"), is(Takes::Material, "bookcloth"));
        assert_eq!(of("tree", "birch"), is(Takes::Word, ""));
        assert_eq!(of("ground", "woods"), is(Takes::Number, "off|24000"));
        assert_eq!(of("tulip", "stage"), is(Takes::Number, "by chance"));
        assert_eq!(of("lug", "h"), is(Takes::Number, "1.6*d"));
        assert_eq!(of("nut", "pitch"), is(Takes::Number, "0.3*bore"));
        assert_eq!(of("tulip", KINDS), None);
        // From the parent, which was given another value.
        assert_eq!(of("pine", "knot"), is(Takes::Number, "0.3"));
        assert_eq!(of("denim", "color"), is(Takes::Color, "navy"));
        // `misted 9`, but not `misted k .2`.
        let misted = f.explain("misted").remove(0).takes;
        assert_eq!((misted.len(), misted[0].name.as_str()), (1, "high"));
    }

    #[test]
    fn a_number_without_a_name_is_about_the_first_that_is_told() {
        let f = film();
        let mut tried = 0;
        // Those in which something stands before it that is not told.
        let defs = &f.library().defs;
        for d in defs.keys().filter_map(|n| defs.get(n)).filter(|d| !private(&d.name) && d.params.first().is_some_and(|p| is_inner(&p.name))) {
            let told = f.explain(&d.name).remove(0).takes;
            let Some(Setting { name, default, .. }) = told.first().filter(|s| s.takes == Takes::Number) else { continue };
            let more = 1.4 * default.split("..").next().unwrap().parse::<f32>().unwrap();
            let size = |words: &str| built(&format!("{} {words}{more}", d.name)).unwrap().size;
            assert_eq!(size(""), size(&format!("{name} ")), "{}", d.name);
            tried += 1;
        }
        assert!(tried > 9, "{tried}");
    }

    #[test]
    fn a_comment_is_told_by_whole_sentences() {
        assert_eq!(gist("Short. And the rest."), "Short. And the rest.");
        let long = format!("{}. More.", "a".repeat(200));
        assert_eq!(gist(&long), long[..201]);
        assert_eq!(gist(&format!("One. {long}")), "One.");
        assert_eq!((gist("No end, 2.5 cm"), gist("")), ("No end, 2.5 cm".into(), String::new()));
    }

    #[test]
    fn unknown_words_lead_to_known_ones() {
        let f = film();
        assert_eq!(f.like("mugg")[0], "mug");
        assert_eq!(f.like("Apples")[0], "apple");
        assert!(f.like("glas").contains(&"glass") && f.like("glassware").contains(&"glass"));
        assert!(f.like("qwrtz").is_empty() && f.like("").is_empty());
    }

    #[test]
    fn what_a_film_says_itself_is_not_the_library_s() {
        let f = Film::compile("def mug : steel\n  ball 3\nmat sad : oak\nmug").unwrap();
        let things = |w| f.subject(&[Kind::Thing, Kind::Light], w);
        assert_eq!((things("mug"), things("jug"), things("strip"), things("oak")), (None, Some("table"), Some("light"), None));
        assert!(f.subject(&[Kind::Material], "oak").is_some() && f.subject(&[Kind::Material], "sad").is_none());
        assert_eq!(f.explain("sad")[0].parent.as_deref(), Some("oak"));
    }

    /// What `em words` lists it can also explain.
    #[test]
    fn every_word_has_a_comment() {
        let f = film();
        let bare = |(kind, (name, at)): (Kind, (&str, Span))| (!private(name) && comment(crate::film::STD, at).is_empty()).then(|| format!("{name} ({kind:?})"));
        let common = |at: Span| crate::film::STD[at.file as usize - 1].0 == crate::film::MATERIALS;
        let all = defined(f.library()).into_iter().flat_map(|(kind, all)| all.entries().map(move |e| (kind, e)));
        let mut bare: Vec<String> = all.filter(|(kind, (_, at))| *kind != Kind::Material || common(*at)).filter_map(bare).collect();
        bare.sort();
        assert!(bare.is_empty(), "{} words without a comment above them: {}", bare.len(), bare.join(", "));
    }
}
