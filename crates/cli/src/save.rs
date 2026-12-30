//! `em save`: what stands in a film as a model for other programs.

use crate::args::Args;
use crate::phrase::{bytes, few, gauged, many};
use crate::sheet::moments;
use crate::source::Source;
use em_base::V3;
use em_files::{Format, Model, FORMATS};
use em_lang::{Cache, Film};
use std::path::Path;

/// Triangles in a file at most. Of what is sown there is as much as there is room
/// for, and what is nearest comes first.
const MOST: usize = 10_000_000;

/// The format that the name of a file asks for.
fn format(out: &str) -> Result<&'static Format, String> {
    let ending = Path::new(out).extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
    FORMATS.iter().find(|f| f.ending == ending).ok_or_else(|| {
        let all: Vec<String> = FORMATS.iter().map(|f| format!(".{}", f.ending)).collect();
        format!("{out}: a model ends in {}", all.join(" "))
    })
}

/// The shot and the second of it that are asked for: the middle of the first
/// shot in which there is more than letters, unless it is said.
fn moment(film: &Film, shots: Vec<usize>, at: Option<f32>) -> Option<(usize, f32)> {
    let filmed = shots.into_iter().filter(|s| at.is_some() || !film.shots[*s].card).collect();
    let (shot, times) = moments(film, filmed, at.map(|t| vec![t])).into_iter().next()?;
    (!film.shots[shot].card).then(|| (shot, times[0]))
}

pub fn save(args: &Args) -> Result<(), String> {
    let out = &args.words[1];
    let format = format(out)?;
    let source = Source::open(args)?;
    let film = &source.film;
    let nothing = || format!("{}: only letters are there at that moment, and nothing to save", args.file());
    let (shot, t) = moment(film, source.shots(args)?, args.num("at")).ok_or_else(nothing)?;
    let mut stage = film.stage(shot, Cache::default()).map_err(|e| source.report(e))?;
    let mut there = stage.things(t).map_err(|e| source.report(e))?;
    let stem = Path::new(out).file_stem().map_or("model".into(), |s| s.to_string_lossy());
    let of = |things: &[_]| Model::new(&stem, things, film.shots[shot].start + t);
    let mut besides = vec![];
    let model = if let Some(name) = args.get("only") {
        let (things, middle) = there.only(name).ok_or_else(|| format!("{}: there is no {name} then, only {}", args.file(), few(&there.names())))?;
        let model = of(&things);
        let foot = model.bounds().lo.y;
        model.moved(V3::new(-middle.x, -foot, -middle.z))
    } else {
        besides.extend(there.place.iter().map(|p| format!("the {}", p.name)));
        besides.extend(there.besides.drain(..).map(String::from));
        let (things, left) = there.all(MOST);
        if left > 0 {
            besides.push(format!("the {} farthest of what is sown", many(left)));
        }
        of(&things)
    };
    if model.triangles() == 0 {
        return Err(format!("{}: nothing with a body is there at that moment, only {}", args.file(), besides.join(", ")));
    }
    let triangles = format.triangles(&model);
    if triangles > MOST {
        let other = if format.shares { "" } else { "; a .glb has copies only once" };
        return Err(format!("{out}: {} triangles are too many, {} is the most: take one thing with --only NAME{other}", many(triangles), many(MOST)));
    }
    let mut size = 0;
    let mut write = |path: &str, made: Vec<u8>| {
        size += made.len();
        std::fs::write(path, &made).map_err(|e| format!("{path}: {e}"))
    };
    write(out, (format.write)(&model))?;
    if let Some((ending, beside)) = format.beside {
        write(&Path::new(out).with_extension(ending).to_string_lossy(), beside(&model))?;
    }
    let count = model.placed().count();
    let without = if besides.is_empty() { String::new() } else { format!(", without {}", besides.join(", ")) };
    let parts = if count == 1 { "1 part".into() } else { format!("{} parts", many(count)) };
    say!("{out}: {parts}, {} triangles, {}, {}; in {}{without}", many(model.triangles()), gauged(model.bounds().size()), bytes(size), (format.unit)(&model));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_the_first_shot_is_saved_unless_it_is_said() {
        let film = Film::compile("title \"Mugs\" on black 2s\nmug\nshot 2s\nshot 3s").unwrap();
        let all = || (0..film.shots.len()).collect::<Vec<_>>();
        assert_eq!(moment(&film, all(), None), Some((1, 1.0)));
        assert_eq!(moment(&film, all(), Some(4.5)), Some((2, 0.5)));
        assert_eq!(moment(&film, vec![2], Some(0.5)), Some((2, 0.5)));
        assert_eq!(moment(&film, all(), Some(1.0)), None, "only letters are there then");
    }

    #[test]
    fn the_ending_of_the_name_chooses_the_format() {
        assert_eq!(format("a/b.GLB").unwrap().ending, "glb");
        for wrong in ["mug", "mug.blend"] {
            assert!(format(wrong).err().is_some_and(|e| e.contains(".glb .gltf")), "{wrong}");
        }
    }
}
