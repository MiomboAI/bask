//! `em check`: what each shot shows, as text, so that most mistakes are found
//! without looking at a picture. Written to be read by a language model:
//! short, one line per fact, complaints marked with `!`, and in the last line
//! how many of these there are, or `ok`.

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use crate::json::{lengths, object, rounded};
use crate::making::making;
use crate::phrase::{few, short};
use crate::report::{complaints, event, hint, light, sight, view};
use crate::source::Source;
use em_lang::{Cache, Film, Sight, What};
use em_render::late::{self, LIGHT};
use em_scene::{Flight, Scene};
use std::collections::HashSet;

/// Objects told per shot, and things that happen; the rest is counted.
const LINES: usize = 10;

pub fn check(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let source = Source::open(args)?;
    let film = &source.film;
    let shots = source.shots(args)?;
    answer.line(title(film));
    answer.fact("seconds", rounded(film.before(film.shots.len())));
    answer.fact("width", film.w);
    answer.fact("height", film.h);
    answer.fact("fps", rounded(film.fps));
    let shot = |s: usize, camera: &str, light: &str| {
        let (from, to) = (rounded(film.before(s)), rounded(film.before(s + 1)));
        answer.item("shots", object([("shot", (s + 1).into()), ("from", from), ("to", to), ("camera", camera.into()), ("light", light.into())]));
    };
    // Of one shot, or of the whole film.
    let note = |list: &'static str, shot: Option<usize>, text: &str| match shot {
        Some(s) => answer.item(list, object([("shot", (s + 1).into()), ("text", text.into())])),
        None => answer.item(list, object([("text", text.into())])),
    };
    let notice = |shot: usize, text: String| {
        answer.line(format!("  {text}"));
        note("notes", Some(shot), &text);
    };
    let problem = |shot: Option<usize>, text: &str| {
        answer.line(format!("! {text}"));
        note("problems", shot, text);
    };
    let mut cache = Cache::default();
    cache.check = true;
    let mut said = HashSet::new();
    // Places of which it was said that their furniture is too small.
    let mut floor = HashSet::new();
    // What none of the shots so far has shown.
    let mut never: Option<Vec<String>> = None;
    let (mut rules_kept, mut rules_broken) = (0usize, 0usize);
    for &s in &shots {
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| source.report(e))?;
        let when = format!("shot {}, {}-{} s", s + 1, short(film.before(s)), short(film.before(s + 1)));
        if film.shots[s].card {
            answer.line(format!("{when}: a title on black"));
            shot(s, "", "");
            note("notes", Some(s), "a title on black");
            cache = std::mem::take(&mut stage.cache);
            continue;
        }
        let v = stage.survey().map_err(|e| source.report(e))?;
        let (camera, light) = (taken(&v.scene), light(&v.lighting));
        answer.line(format!("{when}: {camera}"));
        answer.line(format!("  light: {light}"));
        shot(s, &camera, &light);
        if let Some(p) = v.lighting.place.as_ref().filter(|p| p.narrow && floor.insert(p.name.clone())) {
            notice(s, format!("on the floor: too wide for what there is to stand on in {}", p.name));
        }
        if let Some(flight) = stage.flight().map_err(|e| source.report(e))? {
            notice(s, format!("{}; {}", under_way(&flight), memory((film.w, film.h), film.frames(s))));
            if let Some(c) = never_seen(&flight, &v.scene, film.shots[s].dur) {
                said.insert(format!("{when}: {c}"));
                problem(Some(s), &c);
            }
        }
        // What is dropped is told with its fall.
        let dropped = |o: &Sight| v.events.iter().any(|e| e.name == o.name && matches!(e.what, What::Falls { dropped: true, .. }));
        let later = |o: &Sight| v.later.iter().find(|l| l.name == o.name);
        let there: Vec<&Sight> = v.sights.iter().filter(|o| !dropped(o)).collect();
        for o in &there {
            let at = o.at.to_array().into_iter().map(rounded).collect();
            answer.item("things", object([("shot", (s + 1).into()), ("name", o.name.clone().into()), ("stuff", o.stuff.clone().into()), ("size", lengths(&o.size.to_array())), ("at", at), ("view", view(o, later(o)).into())]));
        }
        let objects: Vec<String> = there.iter().map(|o| sight(o, later(o))).collect();
        let events: Vec<String> = v.events.iter().filter_map(|e| event(e, v.seen(e))).collect();
        events.iter().for_each(|e| note("events", Some(s), e));
        for (all, rest) in [(objects, "smaller"), (events, "events")] {
            all.iter().take(LINES).for_each(|l| answer.line(format!("  {l}")));
            if all.len() > LINES {
                answer.line(format!("  and {} {rest}", all.len() - LINES));
            }
        }
        if let Some(h) = hint(&v) {
            notice(s, h);
        }
        // What stays wrong from shot to shot is told once.
        for c in complaints(&v).into_iter().filter(|c| said.insert(c.clone())) {
            problem(Some(s), &c);
        }
        rules_kept += v.rules_kept;
        for broken in v.rules_broken {
            rules_broken += 1;
            if said.insert(broken.clone()) {
                problem(Some(s), &broken);
            }
        }
        let lost: Vec<String> = v.missed.iter().filter(|m| !m.own).map(|m| m.name.clone()).collect();
        never = Some(match never {
            None => lost,
            Some(so_far) => so_far.into_iter().filter(|n| lost.contains(n)).collect(),
        });
        cache = std::mem::take(&mut stage.cache);
    }
    if args.on("make") {
        let made = making(&source, shots.clone(), cache)?;
        for l in &made.judged {
            answer.line(l);
            note("notes", None, l.trim());
        }
        for c in made.faults {
            problem(None, &c);
            said.insert(c);
        }
    }
    if let Some(names) = never.filter(|n| !n.is_empty() && shots.len() == film.shots.len()) {
        said.insert(String::new());
        problem(None, &format!("in none of the shots: {}", few(&names)));
    }
    if rules_kept > 0 {
        answer.fact("kept", rules_kept);
        answer.line(if rules_broken == 0 { "  kept".into() } else { format!("  {rules_kept}/{}", rules_kept + rules_broken) });
    }
    answer.line(verdict(said.len()));
    Ok(if said.is_empty() { End::Good } else { End::Found })
}

fn verdict(problems: usize) -> String {
    match problems {
        0 => "ok".into(),
        1 => "1 problem".into(),
        n => format!("{n} problems"),
    }
}

/// `50mm f2.8 focus 120 cm, ev -1`
fn taken(s: &Scene) -> String {
    let c = &s.camera;
    let film = match s.look.ev100 {
        Some(v) => format!(", ev100 {}", short(v)),
        None if s.look.ev != 0.0 => format!(", ev {}", short(s.look.ev)),
        None => String::new(),
    };
    format!("{:.0}mm f{} focus {:.0} cm{film}", c.focal, (c.fstop * 10.0).round() / 10.0, c.focus[0])
}

/// `light on its way: a second is 1 ns, in which it goes 30 cm; the lamps go on at 0 s`
fn under_way(f: &Flight) -> String {
    let far = f.pace * LIGHT;
    let far = if far < 1000.0 { format!("{} cm", few_digits(far)) } else { format!("{} m", few_digits(far * 0.01)) };
    let turn = if f.off { "out" } else { "on" };
    format!("light on its way: a second is {} ns, in which it goes {far}; the lamps go {turn} at {} s", short(f.pace), short(f.after))
}

/// `up to 1.2 GB of memory at 960x540`: all pictures of such a shot are made at once.
fn memory((w, h): (usize, usize), frames: usize) -> String {
    format!("up to {} GB of memory at {w}x{h}", few_digits(late::bytes(w * h, frames) as f32 * 1e-9))
}

/// Why nobody sees light on its way in a shot of `dur` seconds.
fn never_seen(f: &Flight, scene: &Scene, dur: f32) -> Option<String> {
    let turn = if f.off { "out" } else { "on" };
    if late::first_light(scene).is_none() {
        Some(format!("flight: there is no lamp that could go {turn}; the light of sun and sky has always been there"))
    } else if f.after >= dur {
        Some(format!("flight: the lamps go {turn} at {} s, and by then the shot of {} s is over", short(f.after), short(dur)))
    } else {
        None
    }
}

/// Two digits that count.
fn few_digits(v: f32) -> String {
    let k = 10f32.powf(v.log10().floor() - 1.0);
    short((v / k).round() * k)
}

/// `film 7 s, 2 shots, 1920x1080, 24 fps`
fn title(film: &Film) -> String {
    let count = film.shots.len();
    let shots = if count == 1 { "1 shot".into() } else { format!("{count} shots") };
    format!("film {} s, {shots}, {}x{}, {} fps", short(film.before(count)), film.w, film.h, short(film.fps))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_far_light_gets() {
        let of = |pace, off| under_way(&Flight { pace, after: 0.0, off });
        assert_eq!(of(1.0, false), "light on its way: a second is 1 ns, in which it goes 30 cm; the lamps go on at 0 s");
        assert_eq!(of(100.0, true), "light on its way: a second is 100 ns, in which it goes 30 m; the lamps go out at 0 s");
    }

    /// A shot in which no light can be seen coming is a mistake.
    #[test]
    fn says_why_nothing_comes() {
        let of = |src: &str| {
            let film = Film::compile(src).unwrap();
            let mut stage = film.stage(0, Cache::default()).unwrap();
            let flight = stage.flight().unwrap().unwrap();
            never_seen(&flight, &stage.survey().unwrap().scene, film.shots[0].dur)
        };
        let lamp = "void\nball 3\nbulb 1 lumens 500 at 0,20,5\nshot 1s 50mm on ball";
        assert_eq!(of(&format!("{lamp}\n  flight 1ns off after .5s")), None);
        assert!(of(&format!("{lamp}\n  flight 1ns off after 9s")).unwrap().contains("the lamps go out at 9 s, and by then the shot of 1 s is over"));
        assert!(of("void\nball 3\nsun up 40 left\nshot 1s 50mm on ball\n  flight 1ns").unwrap().contains("no lamp"));
        assert_eq!(memory((960, 540), 1080), "up to 7.9 GB of memory at 960x540");
    }

    #[test]
    fn a_film_is_as_long_as_its_shots() {
        let of = |src: &str| title(&Film::compile(src).unwrap());
        assert_eq!(of("void\nshot 2.5s\nshot 3s"), "film 5.5 s, 2 shots, 1920x1080, 24 fps");
        assert_eq!(of("void\nshot 4s"), "film 4 s, 1 shot, 1920x1080, 24 fps");
    }
}
