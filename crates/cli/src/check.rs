//! `em check`: what each shot shows, as text, so that most mistakes are found
//! without looking at a picture. Written to be read by a language model:
//! short, one line per fact, complaints marked with `!`, and in the last line
//! how many of these there are, or `ok`.

use crate::args::Args;
use crate::phrase::{few, short};
use crate::report::{complaints, event, hint, light, sight};
use crate::source::Source;
use em_lang::{Cache, Film, Sight, What};
use em_render::late::LIGHT;
use em_scene::{Flight, Scene};
use std::collections::HashSet;

/// Objects told per shot, and things that happen; the rest is counted.
const LINES: usize = 10;

pub fn check(args: &Args) -> Result<(), String> {
    let source = Source::open(args)?;
    let film = &source.film;
    let shots = source.shots(args)?;
    say!("{}", title(film));
    let mut cache = Cache::default();
    let mut said = HashSet::new();
    // What none of the shots so far has shown.
    let mut never: Option<Vec<String>> = None;
    for &s in &shots {
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| source.report(e))?;
        let when = format!("shot {}, {}-{} s", s + 1, short(film.before(s)), short(film.before(s + 1)));
        if film.shots[s].card {
            say!("{when}: a title on black");
            cache = std::mem::take(&mut stage.cache);
            continue;
        }
        let v = stage.survey().map_err(|e| source.report(e))?;
        say!("{when}: {}", taken(&v.scene));
        say!("  light: {}", light(&v.lighting));
        if let Some(flight) = stage.flight().map_err(|e| source.report(e))? {
            say!("  {}", under_way(&flight));
        }
        // What is dropped is told with its fall.
        let dropped = |o: &Sight| v.events.iter().any(|e| e.name == o.name && matches!(e.what, What::Falls { dropped: true, .. }));
        let there = v.sights.iter().filter(|o| !dropped(o));
        let objects: Vec<String> = there.map(|o| sight(o, v.later.iter().find(|l| l.name == o.name))).collect();
        let events: Vec<String> = v.events.iter().filter_map(|e| event(e, v.seen(e))).collect();
        for (all, rest) in [(objects, "smaller"), (events, "events")] {
            all.iter().take(LINES).for_each(|l| say!("  {l}"));
            if all.len() > LINES {
                say!("  and {} {rest}", all.len() - LINES);
            }
        }
        if let Some(h) = hint(&v) {
            say!("  {h}");
        }
        // What stays wrong from shot to shot is told once.
        for c in complaints(&v).into_iter().filter(|c| said.insert(c.clone())) {
            say!("! {c}");
        }
        let lost: Vec<String> = v.missed.iter().filter(|m| !m.own).map(|m| m.name.clone()).collect();
        never = Some(match never {
            None => lost,
            Some(so_far) => so_far.into_iter().filter(|n| lost.contains(n)).collect(),
        });
        cache = std::mem::take(&mut stage.cache);
    }
    if let Some(names) = never.filter(|n| !n.is_empty() && shots.len() == film.shots.len()) {
        said.insert(String::new());
        say!("! in none of the shots: {}", few(&names));
    }
    say!("{}", verdict(said.len()));
    // What is wrong has been said.
    if said.is_empty() { Ok(()) } else { Err(String::new()) }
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

    #[test]
    fn a_film_is_as_long_as_its_shots() {
        let of = |src: &str| title(&Film::compile(src).unwrap());
        assert_eq!(of("void\nshot 2.5s\nshot 3s"), "film 5.5 s, 2 shots, 1920x1080, 24 fps");
        assert_eq!(of("void\nshot 4s"), "film 4 s, 1 shot, 1920x1080, 24 fps");
    }
}
