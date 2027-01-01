//! `em check --make`: what about the things of a film cannot be made or will break, for
//! whom that is so, where, and what would mend it.

mod told;

use crate::answer::Wrong;
use crate::phrase::few;
use crate::save::moment;
use crate::source::Source;
use em_base::{Aabb, V3};
use em_body::making::{between, faults, holds, Craft, Form, Piece};
use em_body::Overlap;
use em_files::{Model, Stuff};
use em_lang::{told, Cache, Film, Kind};
use std::collections::HashSet;
use told::{fault, word};

/// Plain stuff, of which a thing may be printed: a colour alone is matte.
const PLAIN: &[&str] = &["matte", "plastic", "paint"];
/// What is larger than this, cm, no machine makes in one piece: it is a room, or a street. And
/// so many triangles are looked through at most for one thing.
const LARGE: f32 = 200.0;
const MOST: usize = 4_000_000;
/// So many pairs of things that are too close to each other are told one by one.
const PAIRS: usize = 5;

pub struct Making {
    /// What was looked at, and what was not.
    pub judged: Vec<String>,
    pub faults: Vec<String>,
}

/// Something that stands there.
struct Own<'a> {
    name: &'a str,
    origin: V3,
    pieces: Vec<Piece<'a>>,
    bounds: Aabb,
    /// What tells it from others.
    like: Vec<(Option<usize>, i64, &'a [usize])>,
    judged: bool,
}

/// Judge what stands in the middle of the first of these `shots`. Of what the library has only
/// the details for things that are made and the wheels are: the rest one buys, and here are
/// pictures of it.
pub fn making(source: &Source, shots: Vec<usize>, cache: Cache) -> Result<Making, Wrong> {
    let film = &source.film;
    let mut made = Making { judged: vec![], faults: vec![] };
    let Some((shot, t)) = moment(film, shots, None) else { return Ok(made) };
    let mut stage = film.stage(shot, cache).map_err(|e| source.report(e))?;
    let (things, _) = stage.things(t).map_err(|e| source.report(e))?.all(0);
    let model = Model::new("made", &things, film.shots[shot].start + t);
    let crafts: Vec<Option<Craft>> = model.stuffs.iter().map(|s| craft(film, s)).collect();
    let is_ready = |n: &str| n != "gear" && film.subject(&[Kind::Thing, Kind::Light], n).is_some_and(|s| s != "making");
    let mut all: Vec<Own> = vec![];
    let (mut ready, mut others, mut large) = (vec![], vec![], vec![]);
    for (name, parts) in model.things() {
        if is_ready(unnumbered(name)) {
            ready.push(unnumbered(name).to_string());
            continue;
        }
        let pieces: Vec<Piece> = parts.iter().filter_map(|p| Some(Piece { body: &model.bodies[p.body?], xf: p.xf, crafts: p.stuffs.iter().map(|s| crafts[*s]).collect() })).collect();
        let bounds = pieces.iter().fold(Aabb::EMPTY, |b, p| b.union(&p.body.bounds(&p.xf)));
        let made = is_made(&pieces);
        let judged = made && bounds.size().max_comp() <= LARGE && pieces.iter().map(|p| p.body.tri.len()).sum::<usize>() <= MOST;
        if made && !judged {
            large.push(unnumbered(name).to_string());
        } else if !made {
            others.push(format!("{} ({})", unnumbered(name), unnumbered(&model.stuffs[parts[0].stuffs[0]].name)));
        }
        let origin = things.iter().find(|t| t.name == name).map_or(V3::ZERO, |t| t.origin);
        let like = parts.iter().map(|p| (p.body, (p.xf.det().abs().ln() * 1e3).round() as i64, &*p.stuffs)).collect();
        all.push(Own { name, origin, pieces, bounds, like, judged });
    }
    let mut close = vec![];
    for (k, own) in all.iter().enumerate().filter(|(_, o)| o.judged) {
        let beside: Vec<(usize, &Own)> = all.iter().enumerate().filter(|(j, o)| *j != k && touch(&own.bounds, &o.bounds)).collect();
        let form = Form::of(&own.pieces, own.origin);
        // Another of the same is no news.
        if !all[..k].iter().any(|o| o.judged && o.like == own.like) {
            made.judged.push(format!("  {}", summary(own)));
            // Letters are held by the plate that they are on.
            let held = || {
                let others = beside.iter().flat_map(|b| &b.1.pieces).map(|p| Piece { crafts: vec![None; p.crafts.len()], ..p.clone() });
                holds(&Form::of(&own.pieces.iter().cloned().chain(others).collect::<Vec<_>>(), own.origin))
            };
            made.faults.extend(faults(&form, held).iter().map(|f| fault(own.name, f)));
        }
        for (_, other) in beside.iter().filter(|(j, o)| *j > k && o.judged) {
            let both = Form::of(&own.pieces.iter().chain(&other.pieces).cloned().collect::<Vec<_>>(), own.origin);
            close.extend(between(both, form.solids).map(|f| fault(&format!("{} and {}", own.name, other.name), &f)));
        }
    }
    let more = close.len().saturating_sub(PAIRS);
    made.faults.extend(close.into_iter().take(PAIRS));
    if more > 0 {
        made.faults.push(format!("{more} more pairs of things neither touch nor stand clear"));
    }
    made.judged.insert(0, if made.judged.is_empty() { "to be made: nothing of metal, plastic or plain colour".into() } else { "to be made:".into() });
    for (why, mut names) in [("what the library has ready", ready), ("other stuff", others), ("over 2m or 4 million triangles", large)] {
        let mut told = HashSet::new();
        names.retain(|n| told.insert(n.clone()));
        if !names.is_empty() {
            made.judged.push(format!("  not judged, {why}: {}", few(&names)));
        }
    }
    Ok(made)
}

/// How something of this stuff is made: of metal by a cutter, of plastic and what is only a
/// colour by a printer. Nobody makes stone, glass or a flame so.
fn craft(film: &Film, stuff: &Stuff) -> Option<Craft> {
    if stuff.glow.max_comp() > 0.0 {
        return None;
    }
    if stuff.metal > 0.5 {
        return Some(Craft::Milled);
    }
    let mut name = unnumbered(&stuff.name).to_string();
    while !PLAIN.contains(&&*name) {
        match film.explain(&name).into_iter().find(|e| e.kind == Kind::Material).and_then(|e| e.parent) {
            Some(parent) => name = parent,
            // One that is the film's own and no kind of another is plain.
            None if film.subject(&[Kind::Material], &name).is_none() => break,
            None => return None,
        }
    }
    (stuff.clear < 0.5).then_some(Craft::Printed)
}

/// The second of one name has a number.
fn unnumbered(name: &str) -> &str {
    name.rsplit_once(' ').filter(|(_, n)| n.parse::<u32>().is_ok()).map_or(name, |n| n.0)
}

/// Is most of what one sees of it made by a craft?
fn is_made(pieces: &[Piece]) -> bool {
    let (mut made, mut all) = (0.0, 0.0);
    for p in pieces {
        for ((_, run), craft) in p.body.runs.iter().zip(&p.crafts) {
            let area = |t: &[u32; 3]| {
                let [a, b, c] = t.map(|i| p.xf.point(p.body.p[i as usize]));
                (b - a).cross(c - a).len() as f64
            };
            let area: f64 = p.body.tri[run.clone()].iter().map(area).sum();
            all += area;
            made += if craft.is_some() { area } else { 0.0 };
        }
    }
    made > 0.5 * all
}

fn touch(a: &Aabb, b: &Aabb) -> bool {
    let near = Craft::Printed.limits().fit as f32;
    (0..3).all(|k| a.lo[k] <= b.hi[k] + near && b.lo[k] <= a.hi[k] + near)
}

/// `bracket: printed, 12.3 cm3`
fn summary(own: &Own) -> String {
    let mut crafts: Vec<Craft> = own.pieces.iter().flat_map(|p| &p.crafts).flatten().copied().collect();
    crafts.sort_unstable();
    crafts.dedup();
    let how: Vec<&str> = crafts.iter().map(|c| word(*c)).collect();
    let solid = own.pieces.iter().all(|p| p.body.is_solid());
    let volume = |p: &Piece| (p.body.measure().0 - Overlap::of(p.body).map_or(0.0, |o| o.more)) * p.xf.det().abs() as f64;
    let much = if solid { format!(", {} cm3", told(own.pieces.iter().map(volume).sum::<f64>() as f32)) } else { String::new() };
    format!("{}: {}{much}", own.name, how.join(" and "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(film: &str) -> Making {
        making(&Source::of(&format!("void\n{film}\nshot 1s")), vec![0], Cache::default()).unwrap()
    }

    #[test]
    fn what_a_thing_is_made_of_tells_how_it_is_made() {
        let made = of("mat old : oak\nmat mine\n  color = #224466\nmat hard : steel\nbox 3 old\nbox 2 mine\ncyl 1 2 hard\nmug\nbolt\ndshaft");
        assert_eq!(made.judged[0], "to be made:");
        let all = made.judged[1..].join("\n");
        assert!(["box 2: printed, 7.", "cyl: milled, 6.", "dshaft: milled", "ready: mug, bolt", "other stuff: box (old)"].iter().all(|w| all.contains(w)), "{all}");
        assert!(made.faults.is_empty(), "{:?}", made.faults);
        assert!(of("def hall : paint\n  box 300,20,300\nhall").judged[1].ends_with("over 2m or 4 million triangles: hall"));
        assert_eq!(of("mug").judged[0], "to be made: nothing of metal, plastic or plain colour");
    }

    #[test]
    fn a_fault_says_for_whom_it_is_one_where_how_much_and_what_mends_it() {
        let told = |things: &str, fault: &str| {
            let all = of(things).faults;
            assert!(all.len() == 1 && all[0] == fault, "{all:?}\n{fault}");
        };
        told("box 4,3,.03 round 0 steel at 0,0,0", "box is only 0.3 mm thick at 0,1.49,0, 12 cm2 of it: milled metal needs 0.5 mm, or 0.3 mm close to something thicker");
        told("box 5,.6,3 steel hole 0,1.17,.3 at 0,0,0", "box has 0.3 mm left beside a hole of 6 mm at -0.04,0.02,1.48: milled metal needs 1 mm, so move the hole or make it narrower");
        told("solid 4,2,2 p.y-2 cut min(.015-abs(p.x),p.y-.8) steel at 0,0,0", "solid: a slot of 0.3 mm at 0,1.4,0.01 is too narrow for a cutter in metal: make it 0.5 mm");
        told("solid 4,2,2 min(p.x+1,1.6-p.y) plastic at 0,0,0", "solid reaches 3 cm out over nothing at 2,1.6,0.01, 5.61 cm2, in printed plastic as it stands: turn it upside down or slope it by 45 degrees");
        told("box 2 red at 0,0,0\nbox 2 red at 0,2.003,0", "box and box 2: a gap of 0.03 mm at -0.01,2,0.01 neither touches nor stands clear in printed plastic: make it 0.1 mm or none");
        // The letters of a sign are held by what they are on.
        assert_eq!(of("text \"HI\" 3 depth 1 steel at 0,0,0").faults.len(), 1);
        assert!(of("text \"HI\" 3 depth 1 steel at 0,0,0\nbox 9,5,1 oak at 0,0,-.9").faults.is_empty());
    }

    /// The details of the library are for things that are made.
    #[test]
    fn what_the_library_has_for_making_is_sound() {
        let words = Film::compile("").unwrap();
        let (_, all) = words.words().into_iter().find(|w| w.0 == "making").unwrap();
        for thing in all.into_iter().chain(["gear", "gear n 12 r 1", "livinghinge fold 90", "hinge fold 60"]) {
            let made = of(thing);
            assert!(made.judged.len() == 2 && made.faults.is_empty(), "{thing}: {:?} {:?}", made.judged, made.faults);
        }
    }
}
