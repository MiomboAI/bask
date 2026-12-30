//! `em look --plain`: the shapes of a film at a glance, without its light, as its camera sees them or from their sides.

use crate::args::Args;
use crate::bench::go_near;
use crate::page::Page;
use crate::phrase::{short, size};
use crate::sheet::{moments, told, ABREAST, ALONE};
use crate::source::Source;
use em_base::{Aabb, V3};
use em_lang::Cache;
use em_paint::{Painter, Side, Sides, Style, View};
use em_scene::Scene;

/// Options that ask for such a picture.
const OWN: [&str; 7] = ["plain", "views", "from", "cut", "wire", "names", "clear"];
/// What has to do with light, of which there is none.
const LIT: [&str; 4] = ["spp", "raw", "quick", "exact"];
/// Two rows of two, so that what is above in one is above in the next.
const FOUR: [Side; 4] = [Side::Top, Side::Corner, Side::Front, Side::Right];

pub fn is_asked(args: &Args) -> bool {
    OWN.iter().any(|o| args.on(o))
}

pub fn look(args: &Args) -> Result<(), String> {
    let own = OWN.iter().find(|o| args.on(o)).expect("it is asked for");
    if let Some(o) = LIT.iter().find(|o| args.on(o)) {
        return Err(format!("--{o} says how the light is worked out, and --{own} does without"));
    }
    let sides = match args.get("from") {
        Some(_) if args.on("views") => return Err("--views shows four sides, --from one: which of the two?".into()),
        Some(side) => vec![Side::named(side).expect("it was read")],
        None if args.on("views") => FOUR.into(),
        None => vec![],
    };
    let source = Source::open(args)?;
    let (page, shows) = page(&source, args, &sides)?;
    let out = args.get("o").expect("has a default");
    let told = told(page.size(), &shows);
    std::fs::File::create(out).and_then(|file| page.write(file)).map_err(|e| format!("{out}: {e}"))?;
    let names: Vec<_> = sides.iter().map(|s| s.name()).collect();
    let from = if sides.is_empty() { String::new() } else { format!(" from {}", names.join(", ")) };
    say!("{out} {told} of the {}{from}: shapes only, not its light", if args.on("shot") { "shot" } else { "film" });
    Ok(())
}

/// Every moment asked for, from these `sides` or as the camera has it, and what is told of each.
fn page(source: &Source, args: &Args, sides: &[Side]) -> Result<(Page, Vec<String>), String> {
    let film = &source.film;
    let asked = moments(film, source.shots(args)?, args.list("at"));
    let count = asked.iter().map(|m| m.1.len()).sum::<usize>();
    let cols = (count as f32).sqrt().ceil() as usize;
    let default = if count == 1 { ALONE } else { ABREAST / cols };
    // Things have no shape in common that their pictures could have.
    let (w, h) = args.size(if sides.is_empty() { (default, default * film.h / film.w) } else { (default, default) });
    let part = args.list("zoom").unwrap_or_default();
    let mut page = Page { moments: vec![], w, h, cols };
    if sides.len() > 1 {
        (page.w, page.h) = (w / 2, h / 2);
    }
    let mut shows = vec![];
    let mut cache = Cache::default();
    let wires = args.on("wire");
    // The triangles of a film are to be seen, and not those of something as coarse as it looks.
    let least = if wires { 0.0 } else { f32::INFINITY };
    let style = |middle: V3| Style { cut: args.plane("cut").map(|(axis, at)| (axis, at.unwrap_or(axis.dot(middle)))), wires, clear: args.on("clear") };
    for (s, times) in asked {
        let from = if args.on("shot") { 0.0 } else { film.before(s) };
        for t in times {
            let t = ((t * film.fps) as usize).min(film.frames(s) - 1) as f32 / film.fps;
            let mut shown = format!("shot {} at {} s", s + 1, short(from + t));
            let painters = if sides.is_empty() {
                let view = |scene: &Scene| {
                    let mut camera = scene.camera.clone();
                    go_near(&mut camera, &part);
                    View::of(&camera)
                };
                let sees = |scene: &Scene| {
                    let view = view(scene);
                    move |b: &Aabb| view.leeway(b, w, h).min(least)
                };
                let shapes = film.shapes(s, t, &mut cache, sees).map_err(|e| source.report(e))?;
                // What the camera has in focus is what one wants to look into.
                let (view, style) = (view(&shapes.scene), style(shapes.subject()));
                let mut painter = Painter::new(&shapes.scene, view, &style, w, h);
                if args.on("names") {
                    painter.name(&shapes.things(), &shapes.scene, view, &style);
                }
                vec![painter]
            } else {
                let of = |scene: &Scene| Sides::new(sides, scene, &part, page.w, page.h);
                let sees = |scene: &Scene| {
                    let sides = of(scene);
                    move |b: &Aabb| sides.leeway(b).min(least)
                };
                let shapes = film.bare(s, t, &mut cache, sees).map_err(|e| source.report(e))?;
                let of = of(&shapes.scene);
                if of.all.is_empty() {
                    return Err(format!("shot {} has nothing in it but a place; --plain shows that", s + 1));
                }
                shown = format!("{shown} ({})", size(&of.all.size().to_array()));
                let names = if args.on("names") { shapes.things() } else { vec![] };
                of.painters(&shapes.scene, &style(of.all.center()), &names)
            };
            page.moments.push(painters);
            shows.push(shown);
        }
    }
    Ok((page, shows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Args {
        Args::parse(line.split(' ').map(String::from)).unwrap()
    }

    /// The bytes of a page, row by row, how large it is and what is told of it.
    fn painted(film: &str, line: &str, sides: &[Side]) -> (Vec<u8>, (usize, usize), Vec<String>) {
        let (page, shows) = page(&Source::of(film), &args(line), sides).unwrap();
        let (size, mut all) = (page.size(), vec![]);
        page.paint(|row| Ok(all.extend_from_slice(row))).unwrap();
        assert_eq!(all.len(), size.0 * size.1 * 3);
        (all, size, shows)
    }

    #[test]
    fn a_page_has_a_picture_of_every_moment() {
        let film = "void\nbox 10\nshot 4s still from 0,20,60 to 0,5,0\nshot 2s on box\n";
        let both = painted(film, "look film.em --plain --size 64x36", &[]);
        assert_eq!(told(both.1, &both.2), "128x36 shows row by row shot 1 at 2 s, shot 2 at 5 s");
        assert!(both == painted(film, "look film.em --plain --size 64x36", &[]), "it is the same every time");
        // Three of them leave a place empty.
        let (three, size, _) = painted(film, "look film.em --plain --size 64x36 --shot 1 --at 0,1,2", &[]);
        assert_eq!(size, (128, 72));
        let empty = |x: usize, y: usize| three[(y * 128 + x) * 3..][..3] == [0; 3];
        for y in 0..36 {
            assert!((0..128).all(|x| !empty(x, y)) && (0..64).all(|x| !empty(x, 36 + y)) && (64..128).all(|x| empty(x, 36 + y)), "row {y}");
        }
        // Nothing moves in the shot, so all three show the same.
        assert!((0..36).all(|y| three[y * 128 * 3..][..64 * 3] == three[(36 + y) * 128 * 3..][..64 * 3]));
    }

    #[test]
    fn four_sides_stand_as_in_a_drawing() {
        // Wide, flat and red, with something blue on it at the right and in front.
        let film = "void\nbox 12,2,6 red\nbox 2 blue at 5,2 on box\nshot 1s\n";
        let (all, (w, h), shows) = painted(film, "look film.em --views --size 200", &FOUR);
        assert_eq!((w, h, shows.join("")), (200, 200, "shot 1 at 0.5 s (12x4.01x6cm)".into()));
        let middle = |is: fn(&[u8]) -> bool, left: usize, top: usize| {
            let there: Vec<(usize, usize)> = (0..100 * 100).map(|k| (left + k % 100, top + k / 100)).filter(|(x, y)| is(&all[(y * w + x) * 3..][..3])).collect();
            assert!(there.len() > 20, "{} at {left} {top}", there.len());
            (there.iter().map(|p| p.0).sum::<usize>() / there.len() - left, there.iter().map(|p| p.1).sum::<usize>() / there.len() - top)
        };
        let (red, blue): (fn(&[u8]) -> bool, fn(&[u8]) -> bool) = (|c| c[0].saturating_sub(c[2]) > 40, |c| c[2].saturating_sub(c[0]) > 40);
        let of = |left: usize, top: usize| (middle(red, left, top), middle(blue, left, top));
        let (from_top, front, right) = (of(0, 0), of(0, 100), of(100, 100));
        assert!(from_top.1 .0 > from_top.0 .0 + 20 && from_top.1 .1 > from_top.0 .1 + 5, "right of the middle, and in front is below: {from_top:?}");
        assert!(front.1 .0 > front.0 .0 + 20 && front.1 .1 < front.0 .1, "right of the middle, and above: {front:?}");
        assert!(right.1 .0 < right.0 .0 && right.1 .1 < right.0 .1, "what is in front is at the left: {right:?}");
    }

    #[test]
    fn what_is_about_light_is_refused() {
        for o in ["--spp 4", "--raw", "--quick", "--exact 1"] {
            let e = look(&args(&format!("look film.em --views {o}"))).unwrap_err();
            assert!(e.starts_with(o.split(' ').next().unwrap()) && e.contains("--views does without"), "{e}");
        }
        assert!(look(&args("look film.em --views --from top")).unwrap_err().contains("which of the two?"));
    }
}
