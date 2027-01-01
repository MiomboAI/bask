//! `em save`: what stands in a film as a model for other programs, by its
//! triangles or by its true faces, or a cut through it as a drawing.

use crate::answer::{Answer, End, Wrong};
use crate::args::Args;
use crate::json::{lengths, Json};
use crate::phrase::{bytes, few, length, many, percent, size};
use crate::sheet::moments;
use crate::source::Source;
use em_base::V3;
use em_files::{step, Curve, Cut, Drawing, Exact, Format, Model, Overlap, DRAWINGS, FORMATS, TRUE_FACES};
use em_lang::{Cache, Film};
use std::path::{Path, PathBuf};

/// Triangles in a file at most. Of what is sown there is as much as there is room
/// for, and what is nearest comes first.
const MOST: usize = 10_000_000;
/// True faces at most: programs that construct things take minutes for so many.
const FACES: usize = 100_000;
/// Of what is to be said about one thing after the other so much is said.
const SAID: usize = 5;

enum Kind {
    Model(&'static Format),
    /// By its true faces.
    Exact,
    Drawing(&'static Drawing),
}

/// What the name of a file asks for.
fn kind(out: &str) -> Result<Kind, String> {
    let ending = Path::new(out).extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
    let model = FORMATS.iter().find(|f| f.ending == ending).map(Kind::Model);
    let exact = (ending == TRUE_FACES).then_some(Kind::Exact);
    model.or(exact).or(DRAWINGS.iter().find(|d| d.ending == ending).map(Kind::Drawing)).ok_or_else(|| {
        let endings = |all: Vec<&str>| all.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ");
        format!("{out}: a model ends in {}, one by its true faces in .{TRUE_FACES}, a cut through it in {}, and a picture of it comes from em look", endings(FORMATS.iter().map(|f| f.ending).collect()), endings(DRAWINGS.iter().map(|d| d.ending).collect()))
    })
}

/// The shot and the second of it that are asked for: the middle of the first
/// shot in which there is more than letters, unless it is said.
pub fn moment(film: &Film, shots: Vec<usize>, at: Option<f32>) -> Option<(usize, f32)> {
    let filmed = shots.into_iter().filter(|s| at.is_some() || !film.shots[*s].card).collect();
    let (shot, times) = moments(film, filmed, at.map(|t| vec![t])).into_iter().next()?;
    // Before a shot begins and after it ends there is nothing that anybody sees.
    (!film.shots[shot].card).then(|| (shot, times[0].clamp(0.0, film.shots[shot].dur)))
}

pub fn save(args: &Args, answer: &Answer) -> Result<End, Wrong> {
    let out = &args.words[1];
    match kind(out)? {
        Kind::Model(_) | Kind::Exact if args.on("cut") => Err(format!("{out}: --cut is for .svg, .dxf and .pdf").into()),
        Kind::Model(format) => whole(args, answer, out, format),
        Kind::Exact => exact(args, answer, out),
        Kind::Drawing(drawing) => cut(args, answer, out, drawing),
    }
}

/// What stands in the film at the moment that is asked for, or the one thing of
/// it, and what of the rest is no body and so left out.
fn stands(args: &Args, out: &str) -> Result<(Model, Vec<String>), Wrong> {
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
        let only = if besides.is_empty() { String::new() } else { format!(", only {}", besides.join(", ")) };
        return Err(format!("{}: nothing with a body is there at that moment{only}", args.file()).into());
    }
    Ok((model, besides))
}

fn whole(args: &Args, answer: &Answer, out: &str, format: &Format) -> Result<End, Wrong> {
    let (mut model, besides) = stands(args, out)?;
    if !format.joins {
        model = model.joined();
    }
    let triangles = format.triangles(&model);
    if triangles > MOST {
        let other = if format.shares { "" } else { "; a .glb has copies only once" };
        return Err(format!("{out}: {} triangles are too many, {} is the most: take one thing with --only NAME{other}", many(triangles), many(MOST)).into());
    }
    let mut written = write(Path::new(out), &(format.write)(&model), answer)?;
    let mut also = String::new();
    if let Some((ending, make)) = format.beside {
        let path = beside(out, &model, ending);
        written += write(&path, &make(&model), answer)?;
        also = format!(" and {}", path.display());
    }
    let count = counted(model.placed().count(), "part");
    answer.line(format!("{out}{also}: {count}, {} triangles, {}, {}; in {}{}", many(model.triangles()), size(&model.bounds().size().to_array()), bytes(written), (format.unit)(&model), without(&besides)));
    facts(answer, &model.bounds().size().to_array(), written, &(format.unit)(&model), model.placed().count(), besides);
    answer.fact("triangles", model.triangles());
    if !format.joins {
        tell_unsound(answer, &model);
    }
    Ok(End::Good)
}

/// By the true faces of everything. Solids that stand in each other stay as they are: joined they
/// would have hundreds of small faces where a few round ones meet, and programs that construct
/// things join them better.
fn exact(args: &Args, answer: &Answer, out: &str) -> Result<End, Wrong> {
    let (model, besides) = stands(args, out)?;
    let exact = Exact::new(&model);
    let [faces, round, smooth] = exact.faces();
    if faces > FACES {
        return Err(format!("{out}: {} faces are too many, {} is the most: take one thing with --only NAME, or a .3mf", many(faces), many(FACES)).into());
    }
    let written = write(Path::new(out), &step(&exact), answer)?;
    let count = counted(model.placed().count(), "part");
    let free = if smooth > 0 { format!(" and {} free-form", many(smooth)) } else { String::new() };
    answer.line(format!("{out}: {count}, {}, {} of them round{free}, {}, {}; in mm{}", counted(faces, "face"), many(round), size(&model.bounds().size().to_array()), bytes(written), without(&besides)));
    facts(answer, &model.bounds().size().to_array(), written, "mm", model.placed().count(), besides);
    for (name, n) in [("faces", faces), ("round", round), ("freeform", smooth)] {
        answer.fact(name, n);
    }
    tell_unsound(answer, &model);
    Ok(End::Good)
}

/// A cut at the height that is asked for, or half way up.
fn cut(args: &Args, answer: &Answer, out: &str, drawing: &Drawing) -> Result<End, Wrong> {
    let (model, besides) = stands(args, out)?;
    let reach = model.bounds();
    let at = args.length("cut").unwrap_or_else(|| reach.center().y);
    let cut = Cut::new(&model, at as f64);
    if cut.parts.is_empty() {
        return Err(format!("{}: nothing to cut at {}, all of it is between {} and {}", args.file(), length(&[at]), length(&[reach.lo.y]), length(&[reach.hi.y])).into());
    }
    let written = write(Path::new(out), &(drawing.write)(&cut), answer)?;
    let curves: Vec<&Curve> = cut.parts.iter().flat_map(|p| &p.curves).collect();
    let circles = curves.iter().filter(|c| matches!(c, Curve::Circle { .. })).count();
    let lines = format!("{}, {} of them round", counted(curves.len(), "outline"), many(circles));
    let [lo, hi] = cut.bounds();
    let sides = [hi[0] - lo[0], hi[1] - lo[1]].map(|v| v as f32);
    answer.line(format!("{out}: {}, {lines}, {}, {}; in mm, cut at {}{}", counted(cut.parts.len(), "part"), size(&sides), bytes(written), length(&[at]), without(&besides)));
    facts(answer, &sides, written, "mm", cut.parts.len(), besides);
    answer.fact("outlines", curves.len());
    answer.fact("round", circles);
    answer.fact("cut", lengths(&[at]));
    Ok(End::Good)
}

/// What there is to say of every file.
fn facts(answer: &Answer, size: &[f32], bytes: usize, unit: &str, parts: usize, without: Vec<String>) {
    answer.fact("size", lengths(size));
    answer.fact("bytes", bytes);
    answer.fact("unit", unit);
    answer.fact("parts", parts);
    if !without.is_empty() {
        answer.fact("without", without.into_iter().collect::<Json>());
    }
}

fn tell_unsound(answer: &Answer, model: &Model) {
    for line in unsound(model) {
        answer.line(format!("  {line}"));
        answer.item("notes", line);
    }
}

/// Where the file lies that belongs to `out`: the model says how it is called.
fn beside(out: &str, model: &Model, ending: &str) -> PathBuf {
    Path::new(out).with_file_name(format!("{}.{ending}", model.name))
}

/// Which things are not one solid each: those that stand in themselves, of which
/// others add up too much volume, and those that are open and have none.
fn unsound(model: &Model) -> Vec<String> {
    let all = model.overlaps();
    let line = |(name, o): &(&str, Overlap)| {
        let how = if o.solids > 0 { format!("{} solids stand in each other", many(o.solids)) } else { "goes through itself".into() };
        format!("{name}: {how}, {} too much volume", percent(o.more / o.filled))
    };
    let more = all.len().saturating_sub(SAID);
    let open: Vec<String> = model.open().into_iter().map(String::from).collect();
    let open = (!open.is_empty()).then(|| format!("not closed: {}", few(&open)));
    all.iter().take(SAID).map(line).chain((more > 0).then(|| format!("and {} more", many(more)))).chain(open).collect()
}

/// How large is it then?
fn write(path: &Path, made: &[u8], answer: &Answer) -> Result<usize, String> {
    std::fs::write(path, made).map_err(|e| format!("{}: {e}", path.display()))?;
    answer.file(path);
    Ok(made.len())
}

/// `1 part`, `2,400 parts`
fn counted(n: usize, of: &str) -> String {
    format!("{} {of}{}", many(n), if n == 1 { "" } else { "s" })
}

fn without(besides: &[String]) -> String {
    if besides.is_empty() { String::new() } else { format!(", without {}", besides.join(", ")) }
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
        // What moves would be where nobody has filmed it.
        assert_eq!((moment(&film, all(), Some(99.0)), moment(&film, vec![1], Some(-3.0))), (Some((2, 3.0)), Some((1, 0.0))));
    }

    #[test]
    fn what_is_not_one_solid_is_told_the_worst_first() {
        let told = |text: &str| {
            let film = Film::compile(&format!("void\n{text}\nshot 1s")).unwrap();
            let mut there = film.stage(0, Cache::default()).unwrap();
            unsound(&Model::new("it", &there.things(0.0).unwrap().all(MOST).0, 0.0))
        };
        // The second gear is the first once more, and a nut is a thread in a block.
        assert_eq!(told("mug\ngear at 20\ngear at 40\nnut at 60"), ["gear: 8 solids stand in each other, 7.7% too much volume", "nut: 2 solids stand in each other, 7.6% too much volume", "mug: 2 solids stand in each other, 0.31% too much volume"]);
        assert_eq!(told("spring"), ["spring: goes through itself, 1% too much volume"]);
        let many: String = (0..7).map(|k| format!("gear r {} at {}\n", k + 3, 30 * k)).collect();
        assert_eq!(told(&many)[5..], ["and 2 more"]);
        assert_eq!(told("ball 3\npen at 20\npen at 30\nlemon half at 40"), ["not closed: pen, lemon"]);
    }

    /// What is put together of several solids, each in the next, is one in a file.
    #[test]
    fn what_is_saved_is_one_solid_as_far_as_that_can_be_done() {
        let film = Film::compile("void\nmug\ngear at 20\nnut at 60\nbolt at 80\nlemon half at 100\nshot 1s").unwrap();
        let mut there = film.stage(0, Cache::default()).unwrap();
        let things = there.things(0.0).unwrap().all(MOST).0;
        let [before, after] = [Model::new("it", &things, 0.0), Model::new("it", &things, 0.0).joined()];
        assert_eq!(unsound(&after), ["not closed: lemon"]);
        assert_eq!(after.placed().map(|(p, _)| &p.name).collect::<Vec<_>>(), before.placed().map(|(p, _)| &p.name).collect::<Vec<_>>());
        // What was one already is not touched, nor is what has no inside.
        let same = |name: &str| before.placed().zip(after.placed()).any(|((p, a), (_, b))| p.name == name && a == b);
        assert_eq!(["bolt", "gear", "mug", "nut"].map(same), [true, false, false, false]);
    }

    /// Readers look for the one that the other names, and that has no spaces.
    #[test]
    fn a_model_finds_what_lies_beside_it() {
        let out = "a/my mug.v2.obj";
        let Ok(Kind::Model(format)) = kind(out) else { panic!("it is a format") };
        let model = Model::new("my mug.v2", &[], 0.0);
        let path = beside(out, &model, format.beside.unwrap().0);
        assert_eq!(path, Path::new("a/my_mug_v2.mtl"));
        assert!(String::from_utf8((format.write)(&model)).unwrap().contains("\nmtllib my_mug_v2.mtl\n"));
    }

    #[test]
    fn the_ending_of_the_name_chooses_the_format() {
        assert!(matches!(kind("a/b.GLB"), Ok(Kind::Model(f)) if f.ending == "glb"));
        assert!(matches!(kind("b.dxf"), Ok(Kind::Drawing(d)) if d.ending == "dxf"));
        assert!(matches!(kind("c.step"), Ok(Kind::Exact)));
        for wrong in ["mug", "mug.blend", "mug.png"] {
            assert!(kind(wrong).err().is_some_and(|e| [".glb .gltf", ".step", ".svg .dxf .pdf", "em look"].iter().all(|w| e.contains(w))), "{wrong}");
        }
    }
}
