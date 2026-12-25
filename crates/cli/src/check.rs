//! `em check`: what each shot shows, as text, so that most mistakes are found
//! without looking at a picture. Written to be read by a language model:
//! short, one line per fact, complaints marked with `!`.

use crate::args::Args;
use crate::film::report;
use em_lang::{Cache, Film, Sight, Survey};

/// Objects listed per shot; the rest is counted.
const LINES: usize = 10;

pub fn check(args: &Args) -> Result<(), String> {
    let film = Film::compile(&args.source()?).map_err(|e| report(&args.file, e))?;
    let mut cache = Cache::default();
    for s in 0..film.shots.len() {
        let mut stage = film.stage(s, std::mem::take(&mut cache)).map_err(|e| report(&args.file, e))?;
        let v = stage.survey().map_err(|e| report(&args.file, e))?;
        let tris: usize = v.scene.items.iter().map(|i| i.shape.mesh.tri.len()).sum();
        let c = &v.scene.camera;
        say!(
            "shot {} {}s: {}mm f{} focus {:.0} cm; {} pieces, {}k triangles, {} lights",
            s + 1,
            film.shots[s].dur,
            c.focal,
            c.fstop,
            c.focus[0],
            v.scene.items.len(),
            tris / 1000,
            v.scene.lights.len()
        );
        for o in v.sights.iter().take(LINES) {
            say!("  {}", line(o, v.later.iter().find(|l| l.name == o.name)));
        }
        if v.sights.len() > LINES {
            say!("  and {} smaller", v.sights.len() - LINES);
        }
        for c in complaints(&v) {
            say!("! {c}");
        }
        cache = std::mem::take(&mut stage.cache);
    }
    Ok(())
}

/// What is probably not meant.
pub fn complaints(v: &Survey) -> Vec<String> {
    let cuts = v.collisions.iter().map(|(a, b)| format!("{a} and {b} cut through each other"));
    let under = v.buried_in.iter().map(|o| format!("the camera is in or under {o}"));
    let blurred = !v.sights.is_empty() && v.sights.iter().all(|o| o.blur > 3.0);
    cuts.chain(under).chain(blurred.then(|| "nothing named is in focus".into())).collect()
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
    let film = Film::compile("").map_err(|e| report("std", e))?;
    for (kind, names) in ["objects", "materials", "treatments", "looks", "places"].iter().zip(film.vocabulary()) {
        say!("{kind}: {}", names.join(" "));
    }
    Ok(())
}
