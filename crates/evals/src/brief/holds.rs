//! Whether a film does what is required of it, and if not, what it does
//! instead.

use super::shown::{Seen, Shot, Shown};
use super::wants::{Fact, Look, Range, Thing, Want, When, Which};
use em_base::V3;
use em_lang::{Glimpse, Sight, What};
use std::f32::consts::TAU;

/// A blur of less than so many thousandths of the width still looks sharp; it
/// is where `em check` begins to speak of one.
const SHARP: f32 = 1.2;

type Held = Result<(), String>;

impl Want {
    /// Fails with what is found instead.
    pub fn holds(&self, film: &Shown) -> Held {
        match self {
            Want::Shots(n) => within(n, film.shots.len() as f32, |v| format!("{v}")),
            Want::Seconds(s) => within(s, film.seconds, |v| format!("{v:.1}")),
            Want::Shot(which, fact) => which.hold(film, |s| fact.holds(s)),
        }
    }
}

impl Which {
    fn hold(&self, film: &Shown, fact: impl Fn(&Shot) -> Held) -> Held {
        let one = |(i, s): (usize, &Shot)| fact(s).map_err(|e| format!("shot {}: {e}", i + 1));
        let mut shots = film.shots.iter().enumerate();
        match self {
            Which::Number(n) => fact(shots.nth(n.wrapping_sub(1)).ok_or(format!("there is no shot {n}"))?.1),
            Which::Every => shots.try_for_each(one),
            Which::Many(many) => {
                let misses: Vec<String> = shots.filter_map(|s| one(s).err()).collect();
                let found = film.shots.len() - misses.len();
                let why = if misses.is_empty() { String::new() } else { format!("; {}", misses.join("; ")) };
                if many.takes(found as f32) { Ok(()) } else { Err(format!("{found}{why}")) }
            }
        }
    }
}

impl Fact {
    fn holds(&self, shot: &Shot) -> Held {
        if let Fact::Says(text) = self {
            let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            let says = shot.says.join(" / ");
            let instead = if says.is_empty() { "nothing".into() } else { format!("\"{says}\"") };
            return if plain(&shot.says.join(" ")).contains(&plain(text)) { Ok(()) } else { Err(instead) };
        }
        let seen = shot.scene.as_ref().ok_or("only lettering on black")?;
        match self {
            Fact::Shows { when, many, thing, looks } => when.shows(seen, thing, many, looks),
            Fact::Round(thing, by) => {
                let bearings = thing.ways(seen)?.map(|w| w.x.atan2(w.z));
                let turn = |a: f32, b: f32| (b - a).rem_euclid(TAU).min((a - b).rem_euclid(TAU));
                let all = turn(bearings[0], bearings[1]) + turn(bearings[1], bearings[2]);
                within(by, all.to_degrees(), |v| format!("by {v:.0}"))
            }
            Fact::Closer(thing, by) => {
                let far = thing.ways(seen)?.map(|w| w.len());
                within(by, (1.0 - far[2] / far[0]).max(0.0) * 100.0, |v| format!("by {v:.0}"))
            }
            Fact::Outdoors if !seen.looks[0].outdoors => Err("it is a place with walls or a backdrop".into()),
            Fact::Night if seen.looks[0].daylight => Err("the sun is up".into()),
            _ => Ok(()),
        }
    }
}

/// Is a number as asked for? If not, `told` says it.
fn within(asked: &Range, v: f32, told: impl Fn(f32) -> String) -> Held {
    // What is measured is not exact.
    let near = (v * 100.0).round() / 100.0;
    if asked.takes(near) { Ok(()) } else { Err(told(v)) }
}

impl When {
    /// Is there at such a moment so much of a thing in the picture, and does it
    /// look like this?
    fn shows(&self, seen: &Seen, thing: &Thing, many: &Range, looks: &[Look]) -> Held {
        let views = self.views(seen, thing);
        let count = |v: &[&Sight]| v.iter().map(|s| s.count).sum::<usize>();
        let right = |v: &Vec<&Sight>| {
            let such: Vec<&Sight> = v.iter().copied().filter(|s| s.shows() && looks.iter().all(|l| l.holds(s))).collect();
            many.takes(count(&such) as f32)
        };
        if views.iter().any(right) {
            return Ok(());
        }
        // The picture that shows the most of it tells why not.
        let most = views.iter().rev().max_by_key(|v| count(v)).filter(|v| !v.is_empty());
        let nothing = || match self {
            When::Falling if views.is_empty() => "nothing like that falls",
            When::Moving if views.is_empty() => "nothing like that moves",
            When::Poured { .. } if views.is_empty() => "nothing like that is poured there",
            _ => "not in the picture",
        };
        Err(most.map_or_else(|| nothing().into(), |v| v.iter().map(|s| told(s)).collect::<Vec<_>>().join("; ")))
    }

    /// What there is of a thing in the pictures that count: one for each moment
    /// of the shot, or for each time that something happens to it. While
    /// something is poured, one looks at what it is poured into.
    fn views<'s>(&self, seen: &'s Seen, thing: &Thing) -> Vec<Vec<&'s Sight>> {
        let happens = |such: &dyn Fn(&What, &Option<Sight>) -> bool| {
            let events = seen.events.iter().filter(|(e, s)| thing.fits(&e.kind, &e.name) && such(&e.what, s));
            events.map(|(_, s)| s.iter().collect()).collect()
        };
        match self {
            When::AnyTime => seen.looks.iter().map(|g| thing.among(g)).collect(),
            When::Start => vec![thing.among(&seen.looks[0])],
            When::End => vec![thing.among(&seen.looks[2])],
            When::Falling => happens(&|w, _| matches!(w, What::Falls { .. })),
            When::Moving => happens(&|w, _| !matches!(w, What::Pours { .. } | What::Rises)),
            When::Poured { into: None } => happens(&|w, _| matches!(w, What::Pours { .. })),
            When::Poured { into: Some(t) } => {
                happens(&|w, s| matches!((w, s), (What::Pours { .. }, Some(s)) if t.fits(&s.kind, &s.name)))
            }
        }
    }
}

impl Look {
    fn holds(&self, s: &Sight) -> bool {
        match self {
            Look::Sharp => s.blur < SHARP,
            Look::Whole => s.cut().is_empty(),
            Look::High(r) => r.takes((s.height() * 100.0).round()),
            Look::Hidden(r) => r.takes((s.hidden * 100.0).round()),
        }
    }
}

/// How a thing looks, in the words of the requirements.
fn told(s: &Sight) -> String {
    let many = if s.count > 1 { format!(" ({})", s.count) } else { String::new() };
    let mut t = format!("{}{many} {:.0} % high, {:.0} % hidden", s.name, s.height() * 100.0, s.hidden * 100.0);
    if !Look::Sharp.holds(s) {
        t += ", not sharp";
    }
    if !Look::Whole.holds(s) {
        t += ", not whole";
    }
    t
}

impl Thing {
    /// Those of the sights that are it: by what they are, or else by the names
    /// that the film gives them.
    fn among<'s>(&self, g: &'s Glimpse) -> Vec<&'s Sight> {
        let such: Vec<&Sight> = g.sights.iter().filter(|s| self.is(&s.kind)).collect();
        if such.is_empty() { g.sights.iter().filter(|s| self.fits(&s.kind, &s.name)).collect() } else { such }
    }

    /// `apple 2` and `apples x5` are apples as well.
    fn fits(&self, kind: &str, name: &str) -> bool {
        self.is(kind) || name.split(' ').next().is_some_and(|w| self.is(w))
    }

    /// One of its words, be it in the plural.
    fn is(&self, word: &str) -> bool {
        self.0.iter().any(|w| w == word || w.strip_suffix('s') == Some(word) || word.strip_suffix('s') == Some(w))
    }

    /// Ways from it to the camera at the start of a shot, halfway and at its
    /// end, if it is in the picture at both ends.
    fn ways(&self, seen: &Seen) -> Result<[V3; 3], String> {
        let at = |g: &Glimpse| self.among(g).into_iter().find(|s| s.shows()).map(|s| s.at);
        let [first, half, last] = &seen.looks;
        let start = at(first).ok_or("not in the picture at the start")?;
        let end = at(last).ok_or("not in the picture at the end")?;
        Ok([first.eye - start, half.eye - (start + end) * 0.5, last.eye - end])
    }
}
