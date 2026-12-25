//! `em check`: what each shot shows, as text, so that most mistakes are found
//! without looking at a picture. Written to be read by a language model:
//! short, one line per fact, complaints marked with `!`.

use crate::args::Args;
use crate::source::{list, Source};
use em_lang::{Cache, Film, Sight, Survey};
use std::collections::HashSet;

/// Objects listed per shot; the rest is counted.
const LINES: usize = 10;
/// Pairs of colliding objects likewise.
const PAIRS: usize = 4;

pub fn check(args: &Args) -> Result<(), String> {
    let source = Source::open(args)?;
    let film = &source.film;
    let mut cache = Cache::default();
    let mut said = HashSet::new();
    for s in source.shots(args) {
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| source.report(e))?;
        if film.shots[s].card {
            say!("shot {} {}s: a title on black", s + 1, film.shots[s].dur);
            cache = std::mem::take(&mut stage.cache);
            continue;
        }
        let v = stage.survey().map_err(|e| source.report(e))?;
        let tris: usize = v.scene.items.iter().map(|i| i.shape.mesh.tri.len()).sum();
        let c = &v.scene.camera;
        say!(
            "shot {} {}s: {:.0}mm f{} focus {:.0} cm; {} pieces, {}k triangles, {} lights",
            s + 1,
            film.shots[s].dur,
            c.focal,
            c.fstop,
            c.focus[0],
            v.scene.items.len(),
            tris / 1000,
            v.scene.lamps().len()
        );
        for o in v.sights.iter().take(LINES) {
            say!("  {}", line(o, v.later.iter().find(|l| l.name == o.name)));
        }
        if v.sights.len() > LINES {
            say!("  and {} smaller", v.sights.len() - LINES);
        }
        // What stays wrong from shot to shot is told once.
        for c in complaints(&v).into_iter().filter(|c| said.insert(c.clone())) {
            say!("! {c}");
        }
        cache = std::mem::take(&mut stage.cache);
    }
    Ok(())
}

/// What is probably not meant.
pub fn complaints(v: &Survey) -> Vec<String> {
    let cuts = match &v.collisions[..] {
        [] => None,
        [(a, b)] => Some(format!("{a} and {b} cut through each other")),
        all => {
            let some: Vec<_> = all.iter().take(PAIRS).map(|(a, b)| format!("{a} + {b}")).collect();
            let more = all.len().checked_sub(PAIRS + 1).map_or(String::new(), |n| format!(" and {} more pairs", n + 1));
            Some(format!("cut through each other: {}{more}", some.join(", ")))
        }
    };
    let cramped = v.cramped.map(|f| format!("no room to step back so far: a {f:.0}mm lens would show as much"));
    let under = v.buried_in.iter().map(|o| format!("the camera is in or under {o}"));
    let blurred = !v.sights.is_empty() && v.sights.iter().all(|o| o.blur > 3.0);
    let unseen = v.things && v.sights.iter().all(|o| o.hidden > 0.995);
    let picture = match (unseen, blurred) {
        (true, _) => Some("nothing you made is in the picture"),
        (_, true) => Some("nothing you made is in focus"),
        _ => None,
    };
    cuts.into_iter().chain(cramped).chain(under).chain(picture.map(String::from)).collect()
}

/// `mug 9x10x11cm centre 62%h sharp, 74%h at the end`
fn line(o: &Sight, end: Option<&Sight>) -> String {
    let n = |v: f32| if v < 9.95 { format!("{v:.1}") } else { format!("{v:.0}") };
    let mut s = format!("{} {}x{}x{}cm {} {:.0}%h", o.name, n(o.size.x), n(o.size.y), n(o.size.z), o.place(), o.height() * 100.0);
    // A point blurred over less than a pixel or two still looks sharp.
    s += &if o.blur < 1.2 { " sharp".into() } else { format!(" blur {}", n(o.blur)) };
    if o.hidden > 0.15 {
        s += &format!(" {:.0}% hidden", o.hidden * 100.0);
    }
    let cut = o.cut();
    if !cut.is_empty() && cut.len() < 4 {
        s += &format!(" cut {}", cut.join(" "));
    }
    match end {
        None => s += ", leaves the frame",
        Some(e) if (e.height() / o.height() - 1.0).abs() > 0.08 || e.place() != o.place() => {
            s += &format!(", at the end {} {:.0}%h", e.place(), e.height() * 100.0)
        }
        _ => {}
    }
    s
}

pub fn words() -> Result<(), String> {
    let film = Film::compile("").map_err(|e| list("std", &e))?;
    for (kind, names) in ["objects", "materials", "treatments", "looks", "places", "fixtures"].iter().zip(film.vocabulary()) {
        say!("{kind}: {}", names.join(" "));
    }
    Ok(())
}
